//! The engine: cylinders, valves, blower, throttle, exhaust network, crank, and all sound sources.
//! Everything is driven by one time step; each output channel is the free-field pressure a source makes at 1 m (Pa).
use crate::body::{Body, BODY};
use crate::gas::*;
use crate::json::Json;
use crate::mech::*;
use crate::noise::{Rng, Turb};
use crate::starter::{Starter, FORCES};
use std::f64::consts::{PI, TAU};

const CYCLE: f64 = 4.0 * PI;

/// Gas constant volume heat rising with temperature: cv = cv0 + cv1 (T - 300).
#[derive(Clone, Copy)]
pub struct CylGas {
    pub cv0: f64,
    pub cv1: f64,
}
impl CylGas {
    #[inline]
    pub fn u(&self, t: f64) -> f64 {
        self.cv0 * t + 0.5 * self.cv1 * (t - 300.0) * (t - 300.0)
    }
    /// Temperature from specific internal energy.
    #[inline]
    pub fn t(&self, u: f64) -> f64 {
        if self.cv1 == 0.0 {
            return u / self.cv0;
        }
        let d = u - self.cv0 * 300.0;
        300.0 + (-self.cv0 + (self.cv0 * self.cv0 + 2.0 * self.cv1 * d).max(1e3).sqrt()) / self.cv1
    }
}

/// Volume with uniform gas (junction, plenum, blower pocket).
#[derive(Clone, Copy, Debug)]
pub struct Vol {
    pub v: f64,
    pub m: f64,
    pub e: f64,
    pub air: f64,
    pub fuel: f64,
}
impl Vol {
    fn new(v: f64, p: f64, t: f64, cv: f64, air: f64, fuel: f64) -> Vol {
        let m = p * v / (R * t);
        Vol { v, m, e: m * cv * t, air: m * air, fuel: m * fuel }
    }
    #[inline]
    fn res(&self, cv: f64) -> Res {
        let t = self.e / (self.m * cv);
        Res { p: self.m * R * t / self.v, t, air: self.air / self.m, fuel: self.fuel / self.m }
    }
    /// Add the outward flux `s * f` of a pipe end over dt.
    #[inline]
    fn add(&mut self, f: &Flux, s: f64, dt: f64) {
        self.m += s * f.m * dt;
        self.e += s * f.e * dt;
        self.air = (self.air + s * f.air * dt).max(0.0);
        self.fuel = (self.fuel + s * f.fuel * dt).max(0.0);
    }
    /// Volume change with second-order work; returns the work done by the gas.
    #[inline]
    fn resize(&mut self, v1: f64, k: f64) -> f64 {
        let e1 = self.e * (1.0 - 0.5 * k * (v1 - self.v) / self.v) / (1.0 + 0.5 * k * (v1 - self.v) / v1);
        let w = self.e - e1;
        self.e = e1;
        self.v = v1;
        w
    }
}

pub struct Cyl {
    pub off: f64, // crank angle at which it fires
    pub m: f64,
    pub e: f64,
    pub air: f64,
    pub fuel: f64,
    pub v: f64,
    pub p: f64,
    pub t: f64,
    vc: f64,
    phi: f64,
    // combustion of this cycle
    burn_fuel: f64,
    burn_at: f64,
    burn_len: f64,
    burnt: f64,
    burning: bool,
    /// compressing, spark still to come
    armed: bool,
    rough: Turb,
    h: f64,
    /// builder's tolerances: mixture, burn speed
    tol_mix: f64,
    tol_burn: f64,
    lash: [f64; 2],
    pub misfires: u32,
    pub cycles: u32,
    pub residual: f64,
    pub p_max: f64,
    p_max_run: f64,
    // piston in its bore
    y: f64,
    yv: f64,
    lift: [f64; 2],
    impact: [Impact; 2],
    /// hard touches of valves and piston skirt
    tick: [Tick; 3],
    noise: [Turb; 2],
    pub work: f64,
    pub imep: f64,
}

#[derive(Clone, Copy, Debug)]
enum End {
    Valve(usize, usize),
    Node(usize),
    Open(usize),
    Throttle,
    Plenum,
}

struct Valve {
    open: f64,
    close: f64,
    d: f64,
    port: f64,
    cd: f64,
    mass: f64,
    table: Vec<f64>,
}
impl Valve {
    /// Valve-side cam lift at a fraction 0..1 of the duration, without lash.
    #[inline]
    fn at(&self, x: f64) -> f64 {
        let y = x * 1024.0;
        let i = (y as usize).min(1023);
        self.table[i] + (self.table[i + 1] - self.table[i]) * (y - i as f64)
    }
}

struct Blower {
    ratio: f64,
    vmax: f64,
    port: f64,
    leak: f64,
    phi: f64,
    pocket: Vec<Vol>,
    teeth: f64,
    belt_teeth: f64,
    torque: f64,
}

pub struct Outlet {
    pub name: String,
    pub area: f64,
    pub net: usize, // 0 intake, 1 exhaust
    pub open: Open,
    q0: f64,
    jet: Turb,
    /// hiss of the sharp edge
    lip: Turb,
}

/// What the driver and the test bench do at one moment.
#[derive(Clone, Copy, Debug)]
pub struct Ctl {
    pub throttle: f64,
    pub spark: bool,
    pub fuel: bool,
    pub starter: bool,
    /// held by a dynamometer at this speed (rpm)
    pub dyno: Option<f64>,
    /// extra brake torque on a free engine, Nm
    pub brake: f64,
    /// overall gear ratio engine : wheel, 0 = neutral
    pub gear: f64,
}
impl Default for Ctl {
    fn default() -> Self {
        Ctl { throttle: 0.0, spark: true, fuel: true, starter: false, dyno: None, brake: 0.0, gear: 0.0 }
    }
}

pub struct Vehicle {
    pub mass: f64,
    pub radius: f64,
    pub drag: f64, // 0.5 rho cd A
    pub roll: f64,
    pub speed: f64,
    pub clutch: f64, // capacity, Nm
}

/// Everything that sounds because forces shake it. Nothing here acts back on the engine.
pub struct Structure {
    banks: Vec<Bank>,
    pub body: Body,
    /// starter motor with its gear and the bell housing; what of it goes into floor and firewall
    case: Bank,
    tunnel: Bank,
    /// small hard parts (`mech.hard`)
    small: Option<Bank>,
}
impl Structure {
    /// `f`: per cylinder gas force and slap, two valves per cylinder, timing 2, blower, starter 2, torque, heave, gas on the pipe,
    /// the starter's own forces.
    /// Writes the channels from `combustion` on (spark and belt are left alone).
    #[inline]
    pub fn step(&mut self, f: &[f64], ch: &mut [f64]) {
        let mut i = 0;
        for (b, bank) in self.banks.iter_mut().enumerate() {
            for k in 0..bank.part.len() {
                if f[i] != 0.0 {
                    bank.push(k, f[i]);
                }
                i += 1;
            }
            ch[b] = bank.step();
        }
        let o = self.body.step(f[i], f[i + 1], f[i + 2]);
        ch[8..11].copy_from_slice(&o);
        for (k, &x) in f[i + 3..i + 3 + FORCES].iter().enumerate() {
            if x != 0.0 {
                self.case.push(k, x);
                self.tunnel.push(k, x);
            }
        }
        ch[11] = self.case.step();
        ch[12] = self.tunnel.step();
        if let Some(b) = &mut self.small {
            for (k, &x) in f[i + 3 + FORCES..].iter().enumerate() { if x != 0.0 { b.push(k, x); } }
            ch[2] += b.step();
        }
    }
}

pub struct Engine {
    pub fs: f64,
    dt: f64,
    pub intake: Net,
    pub exhaust: Net,
    ends_i: Vec<[End; 2]>,
    ends_e: Vec<[End; 2]>,
    fx_i: Vec<[Flux; 2]>,
    fx_e: Vec<[Flux; 2]>,
    pub nodes: Vec<Vol>,
    node_names: Vec<String>,
    pub upper: Vol,
    pub plenum: Vol,
    pub cyl: Vec<Cyl>,
    pub gas: CylGas,
    valves: [Valve; 2],
    blower: Option<Blower>,
    pub outlets: Vec<Outlet>,
    // geometry
    bore: f64,
    crank_r: f64,
    rod: f64,
    piston_a: f64,
    pub vd: f64,
    m_rec: f64,
    clearance: f64,
    // crank
    pub theta: f64,
    pub revs: f64,
    pub omega: f64,
    inertia: f64,
    fmep: [f64; 3],
    pub torque: f64,
    pub brake_torque: f64,
    dyno_i: f64,
    pub car: Vehicle,
    // controls
    throttle_a: f64,
    idle_a: f64,
    pub idle_rpm: f64,
    pub idle_trim: f64,
    pub governor: f64,
    limiter: f64,
    cut: bool,
    advance: [f64; 4],
    burn_deg: f64,
    afr: f64,
    ccv: f64,
    /// scatter of how much of a diluted charge burns
    partial: f64,
    k_spark: f64,
    scatter: Vec<Scatter>,
    /// how much less exhaust gas a thin charge tolerates before it misses, per bar below 0.4
    lean: f64,
    film: f64,
    pub adiabatic: bool,
    blowby: f64,
    amb: Res,
    noz: Nozzle,
    rng: Rng,
    // starter
    pub starter: Starter,
    starter_on: f64,
    /// its forces, mean over the output step
    starter_f: [f64; FORCES],
    /// how much more each cylinder leaks while it is cranked: tired valves and rings show at 200 rpm
    leak: Vec<f64>,
    // sound
    /// metal parts; taken out by the live view, which calculates them on another thread from `forces`
    pub structure: Option<Structure>,
    pub forces: Vec<f64>,
    ticks: usize,
    tick_rng: Rng,
    /// what shakes the block, mean over the output step: torque, heave
    shake: [f64; 2],
    odd_mass: Vec<f64>,
    bends: Vec<usize>, // exhaust pipes that end in the open
    chain: Turb,
    turb: Vec<(usize, usize, usize, Turb)>, // net, pipe, cell
    thr_noise: Turb,
    k_valve_noise: f64,
    k_pipe_noise: f64,
    k_thr_noise: f64,
    k_jet: f64,
    k_lip: f64,
    spark_ring: f64,
    spark_v: f64,
    pub ch: Vec<f64>,
    pub ch_names: Vec<String>,
    tick: u64,
    share: f64, // 1 / inner steps per output step
    pub max_cfl: f64,
    // accounting for the balance test
    pub sum: Balance,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Balance {
    pub m_in: f64,
    pub e_in: f64,
    pub work: f64,
    pub heat: f64,
    pub fuel_e: f64,
    pub m_out: f64,
}

pub const SCALARS: [&str; 22] = [
    "rpm", "theta", "revs", "upper_p", "upper_t", "map", "plenum_t", "torque", "load", "power", "speed", "idle_trim", "starter", "cut",
    "blower_angle", "blower_torque", "film", "afterfire", "intake_flow", "exhaust_flow", "pipe_wall", "misfires",
];
pub const CYL: [&str; 14] = ["phi", "p", "t", "v", "lift_in", "lift_ex", "burnt", "residual", "imep", "p_max", "slap", "fuel", "cycles", "misfires"];
pub const MECH: [&str; 7] = ["combustion", "slap", "valves", "timing", "blower_gear", "starter", "spark"];

/// Normalised valve lift over 0..1 of its duration, fuller than a parabola, with soft ramps.
fn lobe(x: f64, n: f64) -> f64 {
    let y = (2.0 * x - 1.0).abs();
    if y >= 1.0 { 0.0 } else { (1.0 - y.powf(n)).powi(2) }
}
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// 0 -> 1 -> 0 window over an angle span with ramps.
fn window(x: f64, a: f64, b: f64, ramp: f64) -> f64 {
    smooth((x - a) / ramp) * smooth((b - x) / ramp)
}

/// Bends and joints: what lies above their first cross mode leaves as a short dense run of echoes instead of one front.
struct Scatter {
    on: bool,
    low: [f64; 2],
    ring: Vec<f64>,
    at: usize,
    taps: Vec<(usize, f64)>,
}
impl Scatter {
    /// `secs`: time in which the echoes die away; 0 = a smooth straight pipe.
    fn new(secs: f64, seed: u64, dt: f64) -> Scatter {
        let mut r = Rng::new(seed);
        let n = ((5.0 * secs / dt) as usize).max(1);
        const TAPS: usize = 220;
        let mut taps: Vec<(usize, f64)> = (0..TAPS)
            .map(|i| {
                let t = (i as f64 + r.uni()) / TAPS as f64 * 5.0 * secs;
                ((t / dt) as usize % n, if secs > 0.0 { (-t / secs).exp() * r.gauss() } else { 0.0 })
            })
            .collect();
        let e = taps.iter().map(|t| t.1 * t.1).sum::<f64>().sqrt().max(1e-9);
        taps.iter_mut().for_each(|t| t.1 *= 0.8 / e);
        Scatter { on: secs > 0.0, low: [0.0; 2], ring: vec![0.0; n], at: 0, taps }
    }
    #[inline]
    fn step(&mut self, x: f64, f: f64, dt: f64) -> f64 {
        let k = 1.0 - (-TAU * f * dt).exp();
        self.low[0] += k * (x - self.low[0]);
        self.low[1] += k * (self.low[0] - self.low[1]);
        let n = self.ring.len();
        self.at = (self.at + 1) % n;
        self.ring[self.at] = x - self.low[1];
        self.low[1] + self.taps.iter().map(|&(d, g)| g * self.ring[(self.at + n - d) % n]).sum::<f64>()
    }
}

impl Engine {
    pub fn new(c: &Json, fs: f64, dx: f64, seed: u64) -> Result<Engine, String> {
        let dt = 1.0 / fs;
        let mut rng = Rng::new(seed);
        let n = c.f("cylinders") as usize;
        let (bore, stroke, rod, cr) = (c.f("bore"), c.f("stroke"), c.f("rod"), c.f("compression"));
        let piston_a = PI / 4.0 * bore * bore;
        let vd1 = piston_a * stroke;
        let vc = vd1 / (cr - 1.0);
        let g_i = c.f_or("gamma_intake", 1.39);
        let g_e = c.f_or("gamma_exhaust", 1.33);
        let gas = CylGas { cv0: c.f_or("cv0", 712.0), cv1: c.f_or("cv1", 0.19) };
        let t_in = c.f_or("air_temp", T0);
        let afr = c.f("afr");
        let order = c.nums("firing_order");
        if order.len() != n {
            return Err("firing_order must name every cylinder".into());
        }
        let angles = c.at("firing_angles").map(|v| v.arr().iter().filter_map(|x| x.num()).collect::<Vec<_>>());
        let mut off = vec![0.0; n];
        for (k, &q) in order.iter().enumerate() {
            off[q as usize - 1] = match &angles { Some(a) => a[k].to_radians(), None => k as f64 * CYCLE / n as f64 };
        }
        let tol = c.f_or("tolerance", 0.03);
        let lash = c.f_or("cam.lash", 0.0004);
        let cyl: Vec<Cyl> = (0..n)
            .map(|i| {
                let phi = (CYCLE - off[i]).rem_euclid(CYCLE);
                let v = vc + piston_a * crank_x(phi, stroke / 2.0, rod);
                let m = P0 * v / (R * 400.0);
                Cyl {
                    off: off[i], m, e: m * gas.u(400.0), air: m, fuel: 0.0, v, p: P0, t: 400.0, vc: vc * (1.0 + 0.3 * tol * rng.gauss()), phi,
                    burn_fuel: 0.0, burn_at: 0.0, burn_len: 1.0, burnt: 0.0, burning: false, armed: false, rough: Turb::new(rng.next()), h: 100.0,
                    tol_mix: 1.0 + tol * rng.gauss(), tol_burn: 1.0 + tol * rng.gauss(), lash: [lash * (1.0 + 0.25 * rng.gauss()).max(0.3), lash * (1.0 + 0.25 * rng.gauss()).max(0.3)],
                    misfires: 0, cycles: 0, residual: 0.0, p_max: 0.0, p_max_run: 0.0, y: 0.0, yv: 0.0, lift: [0.0; 2], impact: [Impact::default(); 2], tick: [Tick::default(); 3],
                    noise: [Turb::new(rng.next()), Turb::new(rng.next())], work: 0.0, imep: 0.0,
                }
            })
            .collect();
        let valve = |k: &str, mass: f64| Valve {
            open: c.f(&format!("cam.{k}_open")).to_radians(),
            close: c.f(&format!("cam.{k}_close")).to_radians(),
            d: c.f(&format!("valve.{k}_d")),
            port: PI / 4.0 * c.f(&format!("valve.{k}_port")).powi(2),
            cd: c.f_or("valve.cd", 0.7),
            mass,
            table: (0..=1024).map(|i| c.f(&format!("cam.{k}_lift")) * lobe(i as f64 / 1024.0, c.f_or("cam.shape", 2.4))).collect(),
        };
        let valves = [valve("in", 0.20), valve("ex", 0.18)];

        // intake: pipe 0 = mouth .. throttle, then one runner per cylinder
        let mut spec_i = vec![PipeSpec { len: c.f("intake.mouth_len"), d: vec![(0.0, c.f("intake.mouth_d")), (1.0, c.f("intake.throat_d"))], t_wall: t_in + 5.0, t_gas: t_in, liner: None }];
        let mut ends_i = vec![[End::Open(0), End::Throttle]];
        let run = c.nums("intake.runner_len");
        let t_run = c.f_or("intake.runner_wall", 340.0);
        for i in 0..n {
            spec_i.push(PipeSpec { len: run[i % run.len()], d: vec![(0.0, c.f("intake.runner_d")), (1.0, c.f("valve.in_port"))], t_wall: t_run, t_gas: 320.0, liner: None });
            ends_i.push([End::Plenum, End::Valve(i, 0)]);
        }
        let intake = Net::new(g_i, dx, &spec_i, c.f_or("friction", 0.006));
        let fuel0 = 1.0 / (afr + 1.0);
        let amb = Res { p: P0, t: t_in, air: 1.0, fuel: 0.0 };
        let mut outlets = vec![Outlet { name: "intake".into(), area: intake.end_area(0, false), net: 0, open: Open { t: t_in, ..Default::default() }, q0: 0.0, jet: Turb::new(rng.next()), lip: Turb::new(910) }];

        // exhaust network
        let mut node_names: Vec<String> = vec![];
        let mut nodes = vec![];
        if let Some(Json::Obj(m)) = c.at("exhaust.nodes") {
            for (k, v) in m {
                node_names.push(k.clone());
                nodes.push(Vol::new(v.num().ok_or("node volume must be a number (m3)")?, P0, 500.0, R / (g_e - 1.0), 0.0, 0.0));
            }
        }
        let mut spec_e = vec![];
        let mut ends_e = vec![];
        for p in c.at("exhaust.pipes").ok_or("exhaust.pipes missing")?.arr() {
            let mut end = |key: &str| -> Result<End, String> {
                let t = p.s(key);
                if let Some(q) = t.strip_prefix("cyl:") {
                    return Ok(End::Valve(q.parse::<usize>().map_err(|e| e.to_string())? - 1, 1));
                }
                if let Some(q) = t.strip_prefix("open:") {
                    outlets.push(Outlet { name: q.into(), area: 0.0, net: 1, open: Open { t: 500.0, ..Default::default() }, q0: 0.0, jet: Turb::new(rng.next()), lip: Turb::new(911 + outlets.len() as u64) });
                    return Ok(End::Open(outlets.len() - 1));
                }
                node_names.iter().position(|x| x == t).map(End::Node).ok_or(format!("exhaust pipe end `{t}`: no such node"))
            };
            let e = [end("from")?, end("to")?];
            let d = match p.at("d") {
                Some(Json::Num(x)) => vec![(0.0, *x), (1.0, *x)],
                Some(Json::Arr(a)) if a.iter().all(|q| q.num().is_some()) => {
                    let m = (a.len() - 1).max(1) as f64;
                    a.iter().enumerate().map(|(i, q)| (i as f64 / m, q.num().unwrap())).collect()
                }
                Some(Json::Arr(a)) => a.iter().map(|q| (q.arr()[0].num().unwrap(), q.arr()[1].num().unwrap())).collect(),
                _ => return Err("exhaust pipe without `d`".into()),
            };
            let liner = p.at("liner").map(|l| { let q: Vec<f64> = l.arr().iter().filter_map(|x| x.num()).collect(); (q[0], q[1], q[2], q[3]) });
            let tw = p.f_or("wall", 600.0);
            spec_e.push(PipeSpec { len: p.f("len"), d, t_wall: tw, t_gas: tw, liner });
            ends_e.push(e);
        }
        let mut exhaust = Net::new(g_e, dx, &spec_e, c.f_or("exhaust.friction", 0.008));
        exhaust.react = c.f_or("exhaust.afterfire", 1.0) > 0.0;
        exhaust.wall_loss = c.f_or("exhaust.wall_loss", 1.5);
        exhaust.flame_speed = c.f_or("exhaust.flame_speed", 60.0);
        exhaust.auto = c.f_or("exhaust.self_ignition", 1.0);
        exhaust.hot_spots = c.f_or("exhaust.hot_spots", 6.0);
        exhaust.mix_time = c.f_or("exhaust.mix_time", 6e-4);
        for (k, e) in ends_e.iter().enumerate() {
            for (s, q) in e.iter().enumerate() {
                if let End::Open(o) = q {
                    outlets[*o].area = exhaust.end_area(k, s == 1);
                }
            }
        }

        let cv_i = intake.cv;
        let blower = match c.at("intake.blower") {
            Some(b @ Json::Obj(_)) => {
                let lobes = b.f("pockets") as usize;
                let vmax = b.f("litres_per_rev") * 1e-3 / lobes as f64;
                Some(Blower {
                    ratio: b.f("ratio"), vmax, port: b.f("port_area"), leak: b.f("leak_area"), phi: 0.0,
                    pocket: (0..lobes).map(|_| Vol::new(vmax * 0.5, P0, t_in, cv_i, 1.0 - fuel0, fuel0)).collect(),
                    teeth: b.f("gear_teeth"), belt_teeth: b.f("belt_teeth"), torque: 0.0,
                })
            }
            _ => None,
        };
        // modal structure
        let ms = c.f_or("mech.seed", 5.0) as u64;
        let mut mr = Rng::new(ms);
        let mut modes = ModeSet::plate(16, 480.0, 4200.0, (0.02, 0.05), 110.0, 0.22, &mut mr);
        modes.extend(ModeSet::plate(28, 260.0, 9500.0, (0.025, 0.07), 45.0, 0.08, &mut mr));
        let set = ModeSet { modes };
        let inputs = [n, n, 2 * n, 2, 1, 2];
        let banks = inputs.iter().map(|&k| Bank::new(&set, k, dt, &mut mr)).collect();

        // the starter's own metal (own random numbers: the engine's parts stay as they are)
        let mut sr = Rng::new(ms + 1000);
        let gain = c.f_or("starter.loudness", 1.0);
        // gear and motor housing; bell housing
        let mut case = ModeSet::plate(12, 550.0, 2400.0, (0.015, 0.04), 2.5, 0.020 * gain, &mut sr);
        case.extend(ModeSet::plate(18, 1900.0, 7500.0, (0.02, 0.05), 0.9, 0.010 * gain, &mut sr));
        case.extend(ModeSet::plate(10, 230.0, 1100.0, (0.03, 0.06), 9.0, 0.06 * gain, &mut sr));
        let case = Bank::new(&ModeSet { modes: case }, FORCES, dt, &mut sr);
        // floor, tunnel and firewall, shaken through engine and gearbox mounts
        let share = c.f_or("starter.body_share", 1.0);
        let tunnel = ModeSet { modes: ModeSet::plate(40, 90.0, 2600.0, (0.04, 0.09), 14.0, 0.06 * share, &mut sr) };
        let tunnel = Bank::new(&tunnel, FORCES, dt, &mut sr);

        let hard = c.f_or("mech.hard", 0.0);
        let mut hr = Rng::new(ms + 2000);
        let small = (hard > 0.0).then(|| Bank::new(&crate::mech::small_parts(hard, 18e3f64.min(0.42 / dt), &mut hr), 3 * n, dt, &mut hr));
        let ticks = if small.is_some() { 3 * n } else { 0 };

        let mut turb = vec![];
        for (net, k, cnt) in (0..spec_i.len()).map(|k| (0, k, intake.pipes[k].n)).chain((0..spec_e.len()).map(|k| (1, k, exhaust.pipes[k].n))) {
            // bends and joints: one turbulent station every 0.35 m
            let m = ((cnt as f64 * dx / 0.35).ceil() as usize).max(1);
            for q in 0..m {
                turb.push((net, k, (cnt * (2 * q + 1)) / (2 * m), Turb::new(rng.next())));
            }
        }
        let mut ch_names: Vec<String> = vec![];
        for o in &outlets {
            ch_names.push(o.name.clone());
            ch_names.push(format!("{}_jet", o.name));
        }
        ch_names.extend(MECH.iter().map(|s| s.to_string()));
        ch_names.push("belt".into());
        ch_names.extend(BODY.iter().map(|s| s.to_string()));
        ch_names.extend(["starter_case".to_string(), "starter_body".to_string()]);
        let bends = (0..ends_e.len()).filter(|&k| matches!(ends_e[k][1], End::Open(_))).collect();
        // pistons are never equally heavy
        let odd_mass = (0..n).map(|_| 0.3 * c.f_or("tolerance", 0.05) * mr.gauss()).collect();
        let nc = ch_names.len();
        let n_out = outlets.len();
        let (up, pl) = (c.f("intake.upper_volume"), c.f("intake.plenum_volume"));
        let fx = |k: usize| vec![[Flux::default(); 2]; k];
        let mut e = Engine {
            fs, dt, fx_i: fx(ends_i.len()), fx_e: fx(ends_e.len()), intake, exhaust, ends_i, ends_e, nodes, node_names,
            upper: Vol::new(up, P0, t_in, cv_i, 1.0 - fuel0, fuel0), plenum: Vol::new(pl, P0, 320.0, cv_i, 1.0 - fuel0, fuel0),
            cyl, gas, valves, blower, outlets, bore, crank_r: stroke / 2.0, rod, piston_a, vd: vd1 * n as f64,
            m_rec: c.f_or("piston_mass", 1.0), clearance: c.f_or("mech.piston_clearance", 8e-5),
            theta: 0.0, revs: 0.0, omega: 0.0, inertia: c.f("inertia"),
            fmep: { let f = c.nums("fmep"); [f[0], f[1], f[2]] },
            torque: 0.0, brake_torque: 0.0, dyno_i: 0.0,
            car: Vehicle { mass: c.f_or("car.mass", 1600.0), radius: c.f_or("car.wheel_radius", 0.36), drag: c.f_or("car.drag", 0.55), roll: c.f_or("car.roll", 0.018), speed: 0.0, clutch: c.f_or("car.clutch", 900.0) },
            throttle_a: PI / 4.0 * c.f("intake.throat_d").powi(2) * c.f_or("intake.throttle_cd", 0.8), idle_a: c.f("intake.idle_area"),
            idle_rpm: c.f("idle_rpm"), idle_trim: 1.0, governor: c.f_or("idle_governor", 0.15), limiter: c.f("limiter_rpm"), cut: false,
            advance: { let a = c.nums("spark.advance"); [a[0], a[1], a[2], a[3]] },
            burn_deg: c.f("spark.burn_deg"), afr, ccv: c.f_or("spark.variation", 1.0), partial: c.f_or("spark.partial", 0.0), k_spark: c.f_or("noise.spark", 0.4),
            scatter: (0..n_out).map(|k| Scatter::new(c.f_or("exhaust.scatter", 0.0), ms + 300 + k as u64, dt)).collect(), lean: c.f_or("spark.thin_misfire", 0.4), film: 0.0,
            adiabatic: c.f_or("adiabatic", 0.0) > 0.0, blowby: c.f_or("blowby_area", 0.6e-6), amb, noz: Nozzle::new(1.33), rng,
            starter: Starter::new(c, seed + 80), starter_on: 0.0, starter_f: [0.0; FORCES],
            leak: c.at("starter.leak").map(|v| v.arr().iter().filter_map(|x| x.num()).collect()).unwrap_or_default(),
            structure: Some(Structure { banks, body: Body::new(c, dt), case, tunnel, small }), forces: vec![0.0; 4 * n + 8 + FORCES + ticks], ticks, tick_rng: hr, shake: [0.0; 2], odd_mass, bends, chain: Turb::new(seed + 77), turb, thr_noise: Turb::new(seed + 78),
            k_valve_noise: c.f_or("noise.valve_jet", 0.05), k_pipe_noise: c.f_or("noise.pipe", 0.05), k_thr_noise: c.f_or("noise.throttle", 0.05), k_jet: c.f_or("noise.exit_jet", 2e-5), k_lip: c.f_or("noise.lip", 0.0),
            spark_ring: 0.0, spark_v: 0.0, ch: vec![0.0; nc], ch_names, tick: 0, share: 1.0, max_cfl: 0.0, sum: Balance::default(),
        };
        for y in &mut e.cyl {
            y.v = y.vc + piston_a * crank_x(y.phi, e.crank_r, e.rod);
            y.m = P0 * y.v / (R * y.t);
            y.e = y.m * e.gas.u(y.t);
            y.air = y.m;
        }
        Ok(e)
    }

    pub fn rpm(&self) -> f64 {
        self.omega * 60.0 / TAU
    }
    pub fn set_rpm(&mut self, r: f64) {
        self.omega = r * TAU / 60.0;
    }
    /// Manifold pressure, Pa.
    pub fn map(&self) -> f64 {
        self.plenum.res(self.intake.cv).p
    }
    pub fn upper_p(&self) -> f64 {
        self.upper.res(self.intake.cv).p
    }
    pub fn node(&self, name: &str) -> Option<f64> {
        self.node_names.iter().position(|x| x == name).map(|i| self.nodes[i].res(self.exhaust.cv).p)
    }

    /// Advance one output step (1 / fs), in smaller ones if the gas moves too fast for the grid.
    pub fn step(&mut self, ctl: &Ctl) {
        let s = self.intake.primitives().max(self.exhaust.primitives());
        if self.tick % 1024 == 0 {
            self.intake.viscosity();
            self.exhaust.viscosity();
        }
        let cfl = s * self.dt;
        self.max_cfl = self.max_cfl.max(cfl);
        let k = (cfl / 0.85).ceil().clamp(1.0, 8.0) as usize;
        let h = self.dt / k as f64;
        self.share = 1.0 / k as f64;
        for i in 0..k {
            if i > 0 {
                self.intake.primitives();
                self.exhaust.primitives();
            }
            self.micro(h, ctl);
        }
        self.sound(ctl);
        self.tick += 1;
    }

    /// Walls warm up `speed` times faster than in life (used before a steady recording).
    pub fn warm(&mut self, dt: f64, speed: f64) {
        self.exhaust.walls(dt, speed);
    }

    fn micro(&mut self, dt: f64, ctl: &Ctl) {
        let (cv_i, cv_e) = (self.intake.cv, self.exhaust.cv);
        let (cp_i, cp_e) = (self.intake.cp, self.exhaust.cp);
        let plen = self.plenum.res(cv_i);
        let upper = self.upper.res(cv_i);
        // carburettor: fuel follows the air that enters; a wall film gives fuel back when the manifold empties
        // the choke: a richer mixture while the starter turns, or a slow crank waits long for its first firing
        let choke = if self.starter_on > 0.0 { 1.6 } else { 1.0 };
        let fuel = if ctl.fuel { choke / (self.afr + 1.0) } else { 0.0 };
        let u = ctl.throttle.clamp(0.0, 1.0);
        // idle mixture screws, plus the dashpot that catches falling revs
        let sag = if ctl.dyno.is_none() { 3.0 * (0.88 - self.rpm() / self.idle_rpm).clamp(0.0, 0.4) } else { 0.0 };
        let thr = (self.idle_a * self.idle_trim * (1.0 + sag) + self.throttle_a * (1.0 - (u * PI / 2.0).cos())).min(self.throttle_a);

        // ---- boundary fluxes
        let mut dm_cyl = [(0.0f64, 0.0f64, 0.0f64, 0.0f64); 16]; // mass, enthalpy flow, air, fuel into the cylinder
        let mut thr_jet = 0.0;
        let mut jets = [[(0.0f64, 0.0f64); 2]; 16];
        for net in 0..2 {
            let cnt = if net == 0 { self.ends_i.len() } else { self.ends_e.len() };
            for k in 0..cnt {
                for side in 0..2 {
                    let right = side == 1;
                    let s = if right { 1.0 } else { -1.0 };
                    let end = if net == 0 { self.ends_i[k][side] } else { self.ends_e[k][side] };
                    let nref = if net == 0 { &self.intake } else { &self.exhaust };
                    let f = match end {
                        End::Valve(c, v) => {
                            let y = &self.cyl[c];
                            let vv = &self.valves[v];
                            let l = y.lift[v];
                            let a = if l > 0.0 { (PI * vv.d * l * vv.cd).min(vv.port * 0.9) } else { 0.0 };
                            let r = Res { p: y.p, t: y.t, air: y.air / y.m, fuel: y.fuel / y.m };
                            let (f, jet) = nref.bc_orifice(k, right, a, r);
                            let out = s * f.m; // into the cylinder
                            if out != 0.0 {
                                let cp = if net == 0 { cp_i } else { cp_e };
                                let tt = f.e / (f.m * cp);
                                let h = self.gas.u(tt) + R * tt;
                                let q = &mut dm_cyl[c];
                                q.0 += out;
                                q.1 += out * h;
                                q.2 += s * f.air;
                                q.3 += s * f.fuel;
                                if out < 0.0 {
                                    jets[c][v] = (jet, a);
                                }
                            }
                            f
                        }
                        End::Node(j) => nref.bc_junction(k, right, self.nodes[j].res(cv_e)),
                        End::Plenum => nref.bc_junction(k, right, plen),
                        End::Throttle => {
                            let (f, jet) = nref.bc_orifice(k, right, thr, upper);
                            thr_jet = jet;
                            f
                        }
                        End::Open(o) => {
                            let mut op = self.outlets[o].open;
                            let f = nref.bc_open(k, right, &mut op, dt, self.amb);
                            self.sum.m_in -= s * f.m * dt;
                            self.sum.e_in -= s * f.e * dt;
                            self.outlets[o].open = op;
                            f
                        }
                    };
                    if net == 0 { self.fx_i[k][side] = f } else { self.fx_e[k][side] = f }
                }
            }
        }

        // ---- turbulence: random forces on the gas, scaled with the dynamic pressure of the flow that makes them
        for c in 0..self.cyl.len() {
            for v in 0..2 {
                let (jet, a) = jets[c][v];
                if jet > 20.0 && self.k_valve_noise > 0.0 {
                    let (net, k, right) = if v == 0 { (&mut self.intake, c + 1, true) } else {
                        let k = self.ends_e.iter().position(|e| matches!(e[0], End::Valve(q, 1) if q == c)).unwrap();
                        (&mut self.exhaust, k, false)
                    };
                    let i = net.end_cell(k, right);
                    let area = net.end_area(k, right);
                    let rho = net.cell(k, if right { net.pipes[k].n - 1 } else { 0 }).0;
                    let d = (a * 4.0 / PI).sqrt().max(0.004);
                    let x = self.cyl[c].noise[v].get(0.2 * jet / d, dt);
                    let q = self.k_valve_noise * 0.5 * rho * jet * jet * (a / area) * x;
                    let w = if right { -1.0 } else { 1.0 };
                    net.kick.push(((i as f64 + 2.0 * w) as usize, q));
                }
            }
        }
        if thr_jet > 5.0 && self.k_thr_noise > 0.0 {
            // the jet behind the throttle plate shakes the air on both sides; its level follows U^2 of the part-open gap
            let i = self.intake.end_cell(0, true);
            let gap = 0.004 + 0.05 * u;
            let x = self.thr_noise.get(0.2 * thr_jet / gap, dt);
            let q = self.k_thr_noise * 0.5 * RHO0 * thr_jet * thr_jet * thr / self.intake.end_area(0, true) * x;
            self.intake.kick.push((i - 2, q));
        }
        if self.k_pipe_noise > 0.0 {
            for (net, k, i, t) in &mut self.turb {
                let nt = if *net == 0 { &mut self.intake } else { &mut self.exhaust };
                let (r, u, _) = nt.cell(*k, *i);
                let au = u.abs();
                if au > 5.0 {
                    let d = (nt.end_area(*k, true) * 4.0 / PI).sqrt();
                    let x = t.get(0.5 * au / d, dt);
                    let j = nt.pipes[*k].s + *i;
                    nt.kick.push((j, self.k_pipe_noise * 0.5 * r * u * u * x));
                }
            }
        }

        // ---- gas in the pipes, volumes
        self.intake.step(dt, &self.fx_i);
        self.exhaust.step(dt, &self.fx_e);
        for k in 0..self.ends_e.len() {
            for side in 0..2 {
                if let End::Node(j) = self.ends_e[k][side] {
                    self.nodes[j].add(&self.fx_e[k][side], if side == 1 { 1.0 } else { -1.0 }, dt);
                }
            }
        }
        let mut film_in = 0.0;
        for k in 0..self.ends_i.len() {
            for side in 0..2 {
                let s = if side == 1 { 1.0 } else { -1.0 };
                match self.ends_i[k][side] {
                    End::Plenum => self.plenum.add(&self.fx_i[k][side], s, dt),
                    End::Throttle => {
                        let f = &self.fx_i[k][side];
                        self.upper.add(f, s, dt);
                        if f.m > 0.0 {
                            // the venturi replaces part of the air by fuel (vapour), a part of it wets the walls
                            let df = f.m * fuel * dt;
                            self.upper.fuel += df * 0.96;
                            self.upper.air -= df;
                            film_in = df * 0.04;
                        }
                    }
                    _ => {}
                }
            }
        }
        // film: evaporates faster at low manifold pressure
        self.film += film_in;
        let ev = self.film * dt / (0.45 * (plen.p / P0).max(0.2));
        self.film -= ev;
        self.plenum.fuel += ev;

        // ---- blower or plain joint between throttle body and plenum
        let w0 = self.omega;
        let mut t_blow = 0.0;
        if let Some(b) = &mut self.blower {
            let n = b.pocket.len();
            b.phi = (b.phi + b.ratio * w0 * dt).rem_euclid(TAU);
            let mut work = 0.0;
            for i in 0..n {
                let x = (b.phi + i as f64 * TAU / n as f64).rem_euclid(TAU) / TAU;
                // pocket life over one rotor turn: fills, travels sealed along the case, opens to the plenum, is squeezed out
                let v = b.vmax * (0.03 + 0.97 * if x < 0.42 { smooth(x / 0.42) } else if x < 0.60 { 1.0 } else { 1.0 - smooth((x - 0.60) / 0.40) });
                let a_in = b.port * window(x, 0.0, 0.46, 0.10) + b.leak;
                let a_out = b.port * window(x, 0.56, 1.0, 0.10) + b.leak;
                let pk = b.pocket[i].res(cv_i);
                for (vol, r, a) in [(&mut self.upper, upper, a_in), (&mut self.plenum, plen, a_out)] {
                    let m = self.intake.noz.flow(a, r.p, r.t, pk.p, pk.t) * dt; // into the pocket
                    let s = if m > 0.0 { r } else { pk };
                    let q = &mut b.pocket[i];
                    q.m += m;
                    q.e += m * cp_i * s.t;
                    q.air += m * s.air;
                    q.fuel += m * s.fuel;
                    vol.m -= m;
                    vol.e -= m * cp_i * s.t;
                    vol.air -= m * s.air;
                    vol.fuel -= m * s.fuel;
                }
                work += b.pocket[i].resize(v, R / cv_i);
            }
            self.sum.work += work;
            t_blow = if w0 > 1.0 { work / (w0 * dt) } else { 0.0 };
            b.torque += 0.05 * (t_blow / b.ratio - b.torque);
        } else {
            let (a, b) = (upper, plen);
            let m = self.intake.noz.flow(self.throttle_a, a.p, a.t, b.p, b.t) * dt;
            let s = if m > 0.0 { a } else { b };
            for (v, k) in [(&mut self.upper, -1.0), (&mut self.plenum, 1.0)] {
                v.m += k * m;
                v.e += k * m * cp_i * s.t;
                v.air += k * m * s.air;
                v.fuel += k * m * s.fuel;
            }
        }

        // ---- cylinders
        let dth = self.omega * dt;
        self.theta = (self.theta + dth).rem_euclid(CYCLE);
        self.revs += dth / TAU;
        let rpm = self.rpm();
        let sp = 2.0 * 2.0 * self.crank_r * rpm / 60.0;
        let mut tq = 0.0;
        let mut late = vec![]; // still burning as the exhaust valve opens
        let slow = self.tick % 8 == 0;
        let nc = self.cyl.len() as f64;
        for i in 0..self.cyl.len() {
            let d = dm_cyl[i];
            let y = &mut self.cyl[i];
            y.m += d.0 * dt;
            y.e += d.1 * dt;
            y.air = (y.air + d.2 * dt).max(0.0);
            y.fuel = (y.fuel + d.3 * dt).max(0.0);
            // blow-by past the rings
            let leak = if self.starter_on > 0.0 { self.leak.get(i).copied().unwrap_or(1.0) } else { 1.0 };
            let mb = self.noz.flow(self.blowby * leak, y.p, y.t, P0, 350.0) * dt;
            if mb > 0.0 {
                let k = mb / y.m;
                self.sum.m_out += mb;
                self.sum.e_in -= mb * (self.gas.u(y.t) + R * y.t);
                y.e -= mb * (self.gas.u(y.t) + R * y.t);
                y.m -= mb;
                y.air *= 1.0 - k;
                y.fuel *= 1.0 - k;
            }
            let old = y.phi;
            let phi = (self.theta - y.off).rem_euclid(CYCLE);
            y.phi = phi;

            // ---- ignition and burning
            let adv = {
                let a = &self.advance; // idle, full, rpm for full, vacuum
                let vac = a[3] * (1.0 - (plen.p / P0 - 0.35) / 0.45).clamp(0.0, 1.0);
                let boost = (plen.p / P0 - 1.0).max(0.0) * 12.0;
                a[0] + (a[1] - a[0]) * ((rpm - 1100.0) / (a[2] - 1100.0)).clamp(0.0, 1.0) + vac * ((rpm - 1150.0) / 500.0).clamp(0.0, 1.0) - boost
            };
            let at = CYCLE - adv.to_radians();
            if phi < PI {
                y.armed = false;
            } else if old < 3.0 * PI && phi >= 3.0 * PI {
                y.armed = true;
            }
            if y.armed && phi >= at && dth > 0.0 {
                y.armed = false;
                y.cycles += 1;
                let y_air = y.air / y.m;
                y.residual = (1.0 - y_air - y.fuel / y.m).clamp(0.0, 1.0);
                let lam = y.fuel * y.tol_mix * AFR / y.air.max(1e-9);
                let res = y.residual;
                let fires = ctl.spark && !self.cut
                    && (self.ccv == 0.0 || res < 0.46 - self.lean * (0.40 - plen.p / P0).max(0.0) + 0.05 * self.rng.gauss())
                    && lam > 0.55 && lam < 2.0;
                if !self.cut && ctl.spark {
                    // breakdown at plug and in tired cables: a microsecond pulse
                    self.spark_v += 1.0;
                }
                if fires {
                    let v = self.ccv;
                    let slow_res = 1.0 + 2.6 * res * res + 1.0 * res;
                    let rich = 1.0 + 1.6 * (lam - 1.1) * (lam - 1.1);
                    let vary = (1.0 + v * (0.055 + 0.40 * res * res.sqrt()) * self.rng.gauss()).clamp(0.55, 2.4);
                    y.burn_len = (self.burn_deg * (rpm.max(300.0) / 3000.0).powf(0.18) * slow_res * rich * y.tol_burn * vary).to_radians().min(3.2);
                    y.burn_at = at - CYCLE;
                    // a diluted charge is stirred unevenly: the flame goes out before it has crossed the chamber
                    let part = if self.partial > 0.0 { (1.0 - self.partial * (res / 0.2).min(1.6).powi(2) * self.rng.gauss().abs()).max(0.12) } else { 1.0 };
                    y.burn_fuel = (y.fuel * y.tol_mix).min(y.air / AFR) * (0.97 + 0.02 * v * self.rng.gauss()).min(1.0) * part;
                    y.burnt = 0.0;
                    y.burning = true;
                } else {
                    y.misfires += 1;
                }
            }
            if y.burning {
                let a = if phi > PI * 3.0 { phi - CYCLE } else { phi };
                let x = ((a - y.burn_at) / y.burn_len).max(0.0);
                let f = 1.0 - (-5.0 * x * x * x).exp();
                let mut df = (f - y.burnt).max(0.0);
                y.burnt = f;
                // the flame front is wrinkled: the burn rate fluctuates
                df *= 1.0 + 0.35 * self.ccv.min(1.0) * y.rough.get(1500.0 + rpm * 0.6, dt);
                let m = (y.burn_fuel * df).min(y.fuel).min(y.air / AFR).max(0.0);
                y.fuel -= m;
                y.air -= m * AFR;
                y.e += m * LHV;
                self.sum.fuel_e += m * LHV;
                if x > 1.15 || a > 2.4 {
                    y.burning = false;
                }
            }

            // ---- wall heat (Woschni)
            if !self.adiabatic {
                if slow {
                    let w = 2.28 * sp + if y.burning || phi < PI { 0.0035 * (y.t - 500.0).max(0.0) } else { 0.0 } + 1.0;
                    y.h = 3.26 * self.bore.powf(-0.2) * (y.p * 1e-3).powf(0.8) * y.t.powf(-0.55) * w.powf(0.8);
                }
                let area = 2.3 * self.piston_a + 4.0 * (y.v - y.vc) / self.bore;
                let q = y.h * area * (y.t - 460.0) * dt;
                y.e -= q;
                self.sum.heat += q;
            }

            // ---- piston: volume change with second-order work
            let v1 = y.vc + self.piston_a * crank_x(phi, self.crank_r, self.rod);
            let t = self.gas.t(y.e / y.m);
            // k = p V / E: for a gas with variable heat capacity from the state itself
            let k = R * t / (y.e / y.m);
            let e1 = y.e * (1.0 - 0.5 * k * (v1 - y.v) / y.v) / (1.0 + 0.5 * k * (v1 - y.v) / v1);
            // trapezoid correction of k over the step is below 1e-6 at these steps
            let w = y.e - e1;
            y.e = e1;
            let wp = P0 * (v1 - y.v);
            y.v = v1;
            y.t = self.gas.t(y.e / y.m).max(150.0);
            y.p = y.m * R * y.t / y.v;
            self.sum.work += w;
            y.work += w;
            y.p_max_run = y.p_max_run.max(y.p);
            if phi < old && dth > 0.0 {
                y.imep = y.work / (self.vd / nc);
                y.work = 0.0;
            }
            if old < PI && phi >= PI {
                y.p_max = y.p_max_run;
                y.p_max_run = 0.0;
            }
            tq += if self.omega.abs() > 0.5 { (w - wp) / dth } else { (y.p - P0) * self.piston_a * crank_dx(phi, self.crank_r, self.rod) };

            // ---- valves
            for v in 0..2 {
                let vv = &self.valves[v];
                let x = (phi - vv.open) / (vv.close - vv.open);
                let l = if (0.0..1.0).contains(&x) { vv.at(x) - y.lash[v] } else { -y.lash[v] };
                let l0 = y.lift[v];
                if v == 1 && l0 <= 0.0 && l > 0.0 && y.burning && y.burnt < 0.90 {
                    late.push(i);
                }
                if l0 > 0.0 && l <= 0.0 && dth > 0.0 {
                    // lands on its seat with the speed of the cam's closing ramp
                    let sp = (l0 - l) / dt;
                    y.impact[v].hit(vv.mass * sp * 1.4, 9e-5);
                    if self.ticks > 0 { y.tick[v].hit(vv.mass * sp * 1.4, &mut self.tick_rng); }
                } else if l0 <= 0.0 && l > 0.0 && l0 > -1.0 && dth > 0.0 {
                    // lash taken up: rocker meets stem
                    let sp = (l - l0) / dt;
                    y.impact[v].hit(0.35 * vv.mass * sp.min(3.0), 1.2e-4);
                    if self.ticks > 0 { y.tick[v].hit(0.35 * vv.mass * sp.min(3.0), &mut self.tick_rng); }
                }
                y.lift[v] = l;
            }
            // reaction on the block: gas and piston inertia through the crank, and the inertia forces that do not cancel
            {
                let acc = self.omega * self.omega * self.crank_r * (phi.cos() + self.crank_r / self.rod * (2.0 * phi).cos());
                self.shake[0] -= self.share * ((y.p - P0) * self.piston_a - self.m_rec * acc) * crank_dx(phi, self.crank_r, self.rod);
                self.shake[1] += self.share * self.m_rec * (1.0 + self.odd_mass[i]) * acc * std::f64::consts::FRAC_1_SQRT_2;
            }
            // slap: the piston crosses its clearance when the side force turns
            if self.clearance > 0.0 {
                let sb = self.crank_r / self.rod * phi.sin();
                let tan = sb / (1.0 - sb * sb).sqrt();
                let acc = self.omega * self.omega * self.crank_r * (phi.cos() + self.crank_r / self.rod * (2.0 * phi).cos());
                let side = tan * ((y.p - P0) * self.piston_a - self.m_rec * acc);
                let over = y.y.abs() - 0.5 * self.clearance;
                let wall = if over > 0.0 { -y.y.signum() * 3.0e7 * over - 8.0e3 * y.yv } else { -150.0 * y.yv };
                y.yv += (side + wall) / self.m_rec * dt;
                y.y += y.yv * dt;
                // the skirt meets the wall through oil: a small part of the blow is hard
                if self.ticks > 0 && over <= 0.0 && y.y.abs() > 0.5 * self.clearance { y.tick[2].hit(0.02 * self.m_rec * y.yv.abs(), &mut self.tick_rng); }
                self.forces[self.cyl.len() + i] += 0.6 * wall * self.share;
            }
        }
        for c in late {
            if let Some(k) = self.ends_e.iter().position(|e| matches!(e[0], End::Valve(q, 1) if q == c)) {
                self.exhaust.ignite(k, false);
            }
        }
        // ---- crank
        let n1 = rpm / 1000.0;
        let fr = (self.fmep[0] + self.fmep[1] * n1 + self.fmep[2] * n1 * n1) * 1e5 * self.vd / CYCLE;
        let fr = fr * (self.omega / 2.0).tanh();
        let j = self.inertia;
        let mut t_net = tq + t_blow - fr;
        self.torque = tq + t_blow - fr;
        let mut load = ctl.brake * (self.omega / 5.0).tanh();
        if let Some(target) = ctl.dyno {
            let e = self.omega - target * TAU / 60.0;
            self.dyno_i = (self.dyno_i + e * j * 90.0 * dt).clamp(-3000.0, 3000.0);
            load = e * j * 25.0 + self.dyno_i;
        } else if ctl.gear != 0.0 {
            // car on its wheels through a slipping clutch
            let ww = self.car.speed / self.car.radius * ctl.gear;
            let slip = self.omega - ww;
            let cap = self.car.clutch * ((rpm - 700.0) / 1500.0).clamp(0.0, 1.0);
            let tc = (slip * 60.0).clamp(-self.car.clutch, cap.max(5.0));
            load += tc;
            let f = tc * ctl.gear * 0.88 / self.car.radius - self.car.roll * self.car.mass * 9.81 * (self.car.speed * 4.0).tanh() - self.car.drag * self.car.speed * self.car.speed;
            self.car.speed = (self.car.speed + f / self.car.mass * dt).max(0.0);
        } else {
            let f = self.car.roll * self.car.mass * 9.81 * (self.car.speed * 4.0).tanh() + self.car.drag * self.car.speed * self.car.speed;
            self.car.speed = (self.car.speed - f / self.car.mass * dt).max(0.0);
        }
        let s = self.starter.step(dt, ctl.starter, self.revs, self.omega);
        t_net += s.torque;
        for (a, &b) in self.starter_f.iter_mut().zip(&s.force) {
            *a += self.share * b;
        }
        if ctl.starter {
            self.starter_on = 1.0;
        } else {
            self.starter_on = (self.starter_on - dt / 0.12).max(0.0);
        }
        self.brake_torque = load;
        self.omega = (self.omega + (t_net - load) / j * dt).max(0.0);
        if self.omega * 60.0 / TAU > self.limiter {
            self.cut = true;
        } else if self.omega * 60.0 / TAU < self.limiter - 180.0 {
            self.cut = false;
        }
        // idle screw / governor: slow, so that hunting stays
        if self.governor > 0.0 && ctl.dyno.is_none() && u < 0.01 && ctl.spark && rpm > 400.0 && rpm < 1.5 * self.idle_rpm {
            // (not while it still coasts down: it would close the air and sag below idle)
            let e = (self.idle_rpm - rpm) / self.idle_rpm;
            self.idle_trim = (self.idle_trim + e.clamp(-0.3, 0.3) * self.governor * dt).clamp(0.3, 3.0);
        }
    }

    fn sound(&mut self, ctl: &Ctl) {
        let dt = self.dt;
        let k4 = RHO0 / (4.0 * PI);
        let mut c = 0;
        for (o, sc) in self.outlets.iter_mut().zip(&mut self.scatter) {
            // monopole: rate of change of the volume flow that displaces the outside air
            let q = o.open.q;
            self.ch[c] = k4 * (q - o.q0) / dt;
            if o.net == 1 && sc.on {
                let cs = (1.33 * R * o.open.t.max(300.0)).sqrt();
                self.ch[c] = sc.step(self.ch[c], 0.35 * cs / (o.area * 4.0 / PI).sqrt(), dt);
            }
            o.q0 = q;
            // mixing noise of the jet: acoustic power K 1/2 rho U^3 A M^3, spectrum around St = 0.2
            let u = o.open.u;
            let d = (o.area * 4.0 / PI).sqrt();
            let m = (u.abs() / C0).min(1.6);
            let rho = P0 / (R * o.open.t.max(250.0));
            let w = self.k_jet * 0.5 * rho * u.abs().powi(3) * o.area * m * m * m;
            // the flow tears off the edge of the pipe, as thick as its wall: small whirls, high tones, only while a pulse comes out. In fast
            // flow the layer along the wall is thicker than the edge and hides it (70 m/s: chosen)
            let lip = if self.k_lip > 0.0 && o.net == 1 && u > 3.0 { (w / self.k_jet.max(1e-12) * self.k_lip * RHO0 * C0 / (4.0 * PI)).sqrt() / (1.0 + (u / 70.0).powi(2)) * o.lip.get(0.2 * u / 0.0035, dt) } else { 0.0 };
            self.ch[c + 1] = lip + if u.abs() > 3.0 { (w * RHO0 * C0 / (4.0 * PI)).sqrt() * o.jet.get(0.6 * u.abs() / d, dt) } else { 0.0 };
            c += 2;
        }
        // forces on the structure
        let rpm = self.rpm();
        let n = self.cyl.len();
        let m = 4 * n;
        self.forces[m..].fill(0.0);
        for i in 0..n {
            let y = &mut self.cyl[i];
            let f = (y.p - P0) * self.piston_a;
            let (a, b) = (y.impact[0].step(dt), y.impact[1].step(dt));
            self.forces[i] = 0.25 * f;
            self.forces[2 * n + 2 * i] = 0.7 * a;
            self.forces[2 * n + 2 * i + 1] = 0.7 * b;
        }
        // timing chain: polygon effect of the crank sprocket, loaded by cam torque and speed
        let th = self.revs * TAU;
        let drv = 40.0 + 90.0 * (rpm / 3000.0).powi(2);
        let wob = 1.0 + 0.5 * self.chain.get(60.0 + rpm * 0.05, dt);
        self.forces[m] = drv * wob * ((21.0 * th).sin() + 0.4 * (42.0 * th).sin());
        self.forces[m + 1] = 0.35 * drv * (1.0 + 0.7 * wob) * (38.0 * th).sin();
        let belt;
        if let Some(b) = &self.blower {
            let r = self.revs * TAU * b.ratio;
            let load = b.torque.abs() / 0.07;
            let te = (b.teeth * r).sin() * (1.0 + 0.35 * r.sin()) + 0.35 * (2.0 * b.teeth * r).sin();
            self.forces[m + 2] = (5.0 * (rpm / 1000.0) + 0.15 * load) * te;
            // toothed belt: air squeezed out of every tooth gap
            let v = rpm / 60.0 * b.belt_teeth * 0.0127;
            let x = b.belt_teeth * self.revs * TAU;
            belt = 0.30 * (v / 60.0).powi(2) * (x.sin() + 0.5 * (2.0 * x).sin()) * (1.0 + 0.3 * (self.revs * TAU).sin());
        } else {
            belt = 0.0;
        }
        // starter: its teeth also shake the block; housing, bell housing and body are their own parts
        let [teeth, gear, rotor, knock] = self.starter_f;
        self.starter_f = [0.0; FORCES];
        self.forces[m + 3] = teeth;
        self.forces[m + 4] = gear + knock;
        self.forces[m + 8..m + 8 + FORCES].copy_from_slice(&[teeth, gear, rotor, knock]);
        if self.ticks > 0 { for (i, y) in self.cyl.iter_mut().enumerate() { for k in 0..3 { self.forces[m + 8 + FORCES + 3 * i + k] = y.tick[k].step(dt); } } }
        let _ = ctl;
        // spark: decaying ring of the discharge path
        self.spark_ring += self.spark_v * 0.6;
        self.spark_v = 0.0;
        self.ch[c + 6] = self.spark_ring * self.k_spark * self.rng.white();
        self.spark_ring *= (-dt / 4e-5).exp();
        self.ch[c + 7] = belt;
        // gas turning a corner pushes on the pipe
        let gas: f64 = self.bends.iter().map(|&k| {
            let (rho, u, p) = self.exhaust.cell(k, 4);
            self.exhaust.end_area(k, false) * (p - P0 + rho * u * u) * std::f64::consts::SQRT_2
        }).sum();
        self.forces[m + 5..m + 8].copy_from_slice(&[self.shake[0], self.shake[1], gas]);
        self.shake = [0.0; 2];
        if let Some(s) = &mut self.structure {
            s.step(&self.forces, &mut self.ch[c..]);
        }
        if self.structure.is_some() {
            self.forces[n..2 * n].fill(0.0);
        }
    }

    /// `step` for an engine without its metal parts: keeps the forces that shake them.
    pub fn step_forces(&mut self, ctl: &Ctl, out: &mut Vec<f64>) {
        self.step(ctl);
        out.extend_from_slice(&self.forces);
        let n = self.cyl.len();
        self.forces[n..2 * n].fill(0.0);
    }

    /// Position of the first channel that `Structure::step` writes.
    pub fn first_metal(&self) -> usize {
        2 * self.outlets.len()
    }

    /// The state for the live view: values in the order of SCALARS, then per cylinder CYL, per exhaust joint (Pa, K), then
    /// pressure (Pa over the outside), temperature, speed and flame of every pipe cell, intake first.
    pub fn snapshot(&self, out: &mut Vec<f32>) {
        let (cv_i, cv_e) = (self.intake.cv, self.exhaust.cv);
        let (up, pl) = (self.upper.res(cv_i), self.plenum.res(cv_i));
        let rpm = self.rpm();
        let phi = self.blower.as_ref().map_or(0.0, |b| b.phi);
        let v = [
            rpm, self.theta, self.revs, up.p, up.t, pl.p, pl.t, self.torque, self.brake_torque, self.torque * self.omega,
            self.car.speed, self.idle_trim, self.starter_on, f64::from(self.cut), phi, self.blower.as_ref().map_or(0.0, |b| b.torque),
            self.film, self.exhaust.burnt, self.outlets[0].open.q, self.outlets.iter().skip(1).map(|o| o.open.q).sum(),
            self.exhaust.pipes.iter().map(|p| p.t_wall).fold(0.0, f64::max), self.cyl.iter().map(|c| c.misfires).sum::<u32>() as f64,
        ];
        out.extend(v.iter().map(|&x| x as f32));
        for y in &self.cyl {
            let v = [y.phi, y.p, y.t, y.v, y.lift[0], y.lift[1], if y.burning { y.burnt.max(1e-3) } else { 0.0 }, y.residual, y.imep, y.p_max, y.y, y.fuel, y.cycles as f64, y.misfires as f64];
            out.extend(v.iter().map(|&x| x as f32));
        }
        for q in &self.nodes {
            let r = q.res(cv_e);
            out.extend([(r.p - P0) as f32, r.t as f32]);
        }
        self.intake.show(out);
        self.exhaust.show(out);
    }
    pub fn node_names(&self) -> &[String] {
        &self.node_names
    }

    /// Standing engine: cold pipes, no fuel anywhere yet.
    pub fn cool(&mut self, t: f64) {
        self.exhaust.cool(t);
        self.intake.cool(T0);
        for v in [&mut self.upper, &mut self.plenum].into_iter().chain(self.blower.iter_mut().flat_map(|b| b.pocket.iter_mut())) {
            v.air = v.m;
            v.fuel = 0.0;
        }
    }

    /// Mass and energy of all gas inside.
    pub fn totals(&self) -> (f64, f64) {
        let (mi, ei) = self.intake.totals();
        let (me, ee) = self.exhaust.totals();
        let mut m = mi + me + self.upper.m + self.plenum.m;
        let mut e = ei + ee + self.upper.e + self.plenum.e;
        for v in self.nodes.iter().chain(self.blower.iter().flat_map(|b| b.pocket.iter())) {
            m += v.m;
            e += v.e;
        }
        for y in &self.cyl {
            m += y.m;
            e += y.e;
        }
        (m, e)
    }
}

/// Piston travel from top dead centre.
pub fn crank_x(phi: f64, r: f64, l: f64) -> f64 {
    r * (1.0 - phi.cos()) + l - (l * l - (r * phi.sin()).powi(2)).sqrt()
}
pub fn crank_dx(phi: f64, r: f64, l: f64) -> f64 {
    r * phi.sin() + r * r * phi.sin() * phi.cos() / (l * l - (r * phi.sin()).powi(2)).sqrt()
}
