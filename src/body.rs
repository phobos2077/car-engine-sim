//! The engine in its car: it rocks on rubber mounts and pushes on the frame, the gas shakes the exhaust pipe on its brackets,
//! both make floor and sheet metal sound, and one loose shield rattles on the pipe.
use crate::json::Json;
use crate::mech::{Bank, Impact, ModeSet};
use crate::noise::Rng;
use std::f64::consts::TAU;

pub const BODY: [&str; 3] = ["shell", "floor", "rattle"];

/// Rubber: spring, damper, and a spring behind a damper that stiffens it at higher frequency.
#[derive(Clone, Copy, Default)]
struct Rubber {
    k: f64,
    c: f64,
    z: f64,
}
impl Rubber {
    fn force(&mut self, x: f64, v: f64, dt: f64) -> f64 {
        // relaxation at 60 Hz, twice the static stiffness on top
        self.z += (v - self.z * TAU * 60.0) * dt;
        self.k * x + self.c * v + 2.0 * self.k * self.z
    }
}

pub struct Body {
    dt: f64,
    on: bool,
    // engine: roll about the crank, heave
    inertia: f64,
    mass: f64,
    half: f64,
    mounts: [Rubber; 2],
    phi: [f64; 2],
    y: [f64; 2],
    mean_t: f64,
    // exhaust pipe on its brackets
    pipe_m: f64,
    pipe_w: f64,
    pipe: [f64; 2],
    mean_f: f64,
    // loose shield: distance from its seat
    loose_m: f64,
    preload: f64,
    gap: [f64; 2],
    hit: Impact,
    into: f64,
    shell: Bank,
    floor: Bank,
    tin: Bank,
    pub hits: u32,
}

impl Body {
    pub fn new(c: &Json, dt: f64) -> Body {
        let f = |k: &str, d: f64| c.f_or(&format!("body.{k}"), d);
        let mut r = Rng::new(f("seed", 11.0) as u64);
        let mut bank = |n, f0, f1, z, m, a, inputs| {
            let set = ModeSet { modes: ModeSet::plate(n, f0, f1, z, m, a, &mut r) };
            Bank::new(&set, inputs, dt, &mut r)
        };
        let k = f("mount_stiffness", 3.5e5);
        let mass = f("engine_mass", 300.0);
        let mount = Rubber { k, c: 0.12 * (k * mass).sqrt(), z: 0.0 };
        Body {
            dt, on: f("on", 1.0) > 0.0, inertia: f("engine_roll_inertia", 20.0), mass, half: f("mount_half_spacing", 0.27), mounts: [mount; 2], phi: [0.0; 2], y: [0.0; 2], mean_t: 0.0,
            pipe_m: f("pipe_mass", 9.0), pipe_w: TAU * f("pipe_hz", 55.0), pipe: [0.0; 2], mean_f: 0.0,
            loose_m: f("loose_mass", 0.35), preload: f("loose_preload", 3.0), gap: [0.0; 2], hit: Impact::default(), into: f("panel_share", 0.15),
            // hood, wings, doors, roof, boot lid / floor and firewall / the shield
            shell: bank(26, 42.0, 900.0, (0.04, 0.08), 12.0, 0.20, 3),
            floor: bank(26, 34.0, 700.0, (0.05, 0.09), 12.0, 0.25, 3),
            tin: bank(12, 350.0, 2800.0, (0.03, 0.08), 0.6, 0.015, 1),
            hits: 0,
        }
    }

    /// `torque`: reaction of the crank drive on the block, Nm; `heave`: free inertia force, N; `gas`: force of the gas on the pipe bends, N.
    /// Returns the free-field pressure at 1 m of each source in BODY.
    pub fn step(&mut self, torque: f64, heave: f64, gas: f64) -> [f64; 3] {
        if !self.on {
            return [0.0; 3];
        }
        let dt = self.dt;
        // the steady parts only set where engine and pipe rest
        let slow = dt / 0.5;
        self.mean_t += slow * (torque - self.mean_t);
        self.mean_f += slow * (gas - self.mean_f);
        let mut f = [0.0; 2];
        for (i, s) in [(0, -1.0), (1, 1.0)] {
            f[i] = self.mounts[i].force(self.y[0] + s * self.half * self.phi[0], self.y[1] + s * self.half * self.phi[1], dt);
        }
        self.phi[1] += (torque - self.mean_t - self.half * (f[1] - f[0])) / self.inertia * dt;
        self.y[1] += (heave - f[0] - f[1]) / self.mass * dt;
        self.phi[0] += self.phi[1] * dt;
        self.y[0] += self.y[1] * dt;

        let (m, w) = (self.pipe_m, self.pipe_w);
        let bracket = m * (w * w * self.pipe[0] + 0.12 * w * self.pipe[1]);
        let acc = (gas - self.mean_f - bracket) / m;
        self.pipe[1] += acc * dt;
        self.pipe[0] += self.pipe[1] * dt;

        // the shield follows the pipe until the pipe drops away faster than its spring pulls it back
        let g = &mut self.gap;
        let off = g[0] > 0.0; // pressed on its seat it cannot hit it
        g[1] += (-acc - self.preload - (TAU * 18.0f64).powi(2) * g[0]) * dt;
        g[0] += g[1] * dt;
        if g[0] <= 0.0 {
            if off && g[1] < -0.003 {
                self.hit.hit(-1.3 * g[1] * self.loose_m, 2.0e-4);
                self.hits += 1;
            }
            g[0] = 0.0;
            g[1] = (-0.3 * g[1]).max(0.0) * f64::from(off && g[1] < -0.003);
        }
        let knock = self.hit.step(dt);
        self.tin.push(0, knock);
        for b in [&mut self.shell, &mut self.floor] {
            b.push(0, self.into * f[0]);
            b.push(1, self.into * f[1]);
            b.push(2, self.into * bracket);
        }
        [self.shell.step(), self.floor.step(), self.tin.step()]
    }
    /// Names of what `view` returns.
    pub const VIEW: [&'static str; 5] = ["engine_roll", "engine_heave", "pipe_shift", "shield_gap", "knocks"];
    pub fn view(&self) -> [f64; 5] {
        [self.phi[0], self.y[0], self.pipe[0], self.gap[0], self.hits as f64]
    }
    /// Roll angle (rad) of the engine on its mounts.
    pub fn roll(&self) -> f64 {
        self.phi[0]
    }
}
