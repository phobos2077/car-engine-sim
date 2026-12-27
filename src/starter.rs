//! The starter: solenoid, series motor, reduction gear, one-way clutch and a small pinion on the flywheel's ring gear.
//! It turns the crank through its teeth, and the forces of those teeth, of the rotor and of the plunger are what housing,
//! bell housing and body make audible. Nothing here moves unless the key has been at START.
//!
//! Motor, pinion and ring are followed along the line where the teeth touch (m, m/s): motor and pinion have a mass there,
//! the one-way clutch is a spring that only pushes, the teeth are a stiff spring with play, their stiffness changing from
//! one to two pairs in contact, their faces not quite where they should be. So the whine, the load of every compression,
//! the rattle when the engine runs ahead and the rise when it catches all follow from the motion.
use crate::json::Json;
use crate::mech::Impact;
use crate::noise::{Rng, Turb};
use std::f64::consts::{PI, TAU};

/// Load on the teeth of an ordinary compression stroke, N.
const FULL: f64 = 500.0;
/// Forces that sound: at the teeth of the ring, at the reduction gear, at the rotor (and clutch), knocks of the plunger (N).
pub const FORCES: usize = 4;

pub struct Starter {
    r_ring: f64,
    r_pin: f64,
    pitch: f64,
    reduction: f64,
    drive_teeth: f64,
    bars: f64,
    /// at the crank: stall torque, speed (rpm) at which the current has halved, friction of motor and gear
    stall: f64,
    knee: f64,
    drag: f64,
    /// masses at the line of contact, kg
    motor: f64,
    pinion: f64,
    backlash: f64,
    error: f64,
    unbalance: f64,
    ring_err: Vec<f64>,
    pin_err: Vec<f64>,
    /// s since the solenoid got power, and since it lost it
    t: f64,
    off: f64,
    key: bool,
    pub engaged: bool,
    active: bool,
    xm: f64,
    vm: f64,
    xp: f64,
    vp: f64,
    /// how far the one-way clutch has slipped
    slip: f64,
    e_last: f64,
    /// force that the teeth carry, smoothed (N)
    load: f64,
    x_last: f64,
    plunger: Impact,
    noise: Turb,
    step: u32,
}

#[derive(Clone, Copy, Default)]
pub struct Out {
    /// on the crank, Nm
    pub torque: f64,
    pub force: [f64; FORCES],
}

impl Starter {
    pub fn new(c: &Json, seed: u64) -> Starter {
        let f = |k: &str, d: f64| c.f_or(&format!("starter.{k}"), d);
        let ring_teeth = f("ring_teeth", 168.0).max(20.0).round() as usize;
        let pinion_teeth = f("pinion_teeth", 9.0).max(5.0).round() as usize;
        let r_ring = f("ring_radius", 0.18);
        let r_pin = r_ring * pinion_teeth as f64 / ring_teeth as f64;
        let reduction = f("reduction", 3.5).max(1.0);
        let stall = f("torque", 420.0);
        let free = f("free_rpm", 480.0);
        let knee = f("knee_rpm", 0.48 * free);
        let drag = stall / (1.0 + free / knee).powi(2);
        let error = f("tooth_error", 18e-6);
        let mut r = Rng::new(f("seed", 17.0) as u64);
        // an engine stops at one of four places, and there the ring gets hit by the pinion again and again: worn teeth
        let ring_err = (0..ring_teeth).map(|i| {
            let near = (i * 4) % ring_teeth;
            let worn = if near < 24 || near > ring_teeth - 24 { 2.2 } else { 1.0 };
            0.25 * error * worn * r.gauss()
        }).collect();
        let pin_err = (0..pinion_teeth).map(|_| 0.3 * error * r.gauss()).collect();
        Starter {
            r_ring, r_pin, pitch: TAU * r_ring / ring_teeth as f64, reduction,
            drive_teeth: f("drive_teeth", 11.0), bars: f("commutator_bars", 29.0), stall, knee, drag,
            motor: f("armature_inertia", 2.5e-4) * reduction * reduction / (r_pin * r_pin), pinion: f("pinion_mass", 1.0),
            backlash: f("backlash", 2.5e-4), error, unbalance: f("unbalance", 5e-5), ring_err, pin_err,
            t: 0.0, off: 0.0, key: false, engaged: false, active: false, xm: 0.0, vm: 0.0, xp: 0.0, vp: 0.0, slip: 0.0, e_last: 0.0, load: 0.0, x_last: 0.0,
            plunger: Impact::default(), noise: Turb::new(seed), step: 0,
        }
    }

    /// How far the faces of the teeth that now meet are from where they should be (m).
    fn faces(&self, x_ring: f64) -> f64 {
        // what the teeth give way under load is most of what disturbs their rolling: little when they carry nothing
        let bent = 0.1 + (self.load / FULL).min(2.5).powi(2);
        let s = x_ring / self.pitch;
        let at = |v: &[f64], s: f64| {
            let i = s.floor();
            let w = s - i;
            let n = v.len() as i64;
            let a = v[(i as i64).rem_euclid(n) as usize];
            let b = v[(i as i64 + 1).rem_euclid(n) as usize];
            a + (b - a) * w * w * (3.0 - 2.0 * w)
        };
        let shape = 0.6 * (TAU * s).sin() + 0.28 * (2.0 * TAU * s + 1.1).sin() + 0.14 * (3.0 * TAU * s + 2.3).sin();
        // the pinion's teeth come round again after nine of the ring's
        self.error * shape * bent + at(&self.ring_err, s) + at(&self.pin_err, s)
    }

    /// `key`: the solenoid has power. `revs`, `omega`: of the crank.
    pub fn step(&mut self, dt: f64, key: bool, revs: f64, omega: f64) -> Out {
        let mut out = Out::default();
        if key && !self.key {
            (self.t, self.active, self.engaged) = (0.0, true, false);
            (self.xm, self.vm, self.xp, self.vp, self.slip) = (0.0, 0.0, 0.0, 0.0, 0.0);
        }
        if !key && self.key {
            self.off = 0.0;
        }
        self.key = key;
        if !self.active {
            return out;
        }
        let x_ring = revs * TAU * self.r_ring;
        // the crank's angle was counted from anew: motor and pinion move along
        if (x_ring - self.x_last).abs() > self.pitch {
            self.xm += x_ring - self.x_last;
            self.xp += x_ring - self.x_last;
        }
        self.x_last = x_ring;
        let v_ring = omega * self.r_ring;
        self.step = self.step.wrapping_add(1);
        let crossed = |t: f64, at: f64| t < at && t + dt >= at;
        if key {
            // the plunger slams into its stop and bounces once; the pinion's teeth meet the ring's
            if crossed(self.t, 0.004) { self.plunger.hit(5.0, 2.5e-4); }
            if crossed(self.t, 0.016) { self.plunger.hit(1.6, 2.5e-4); }
            if crossed(self.t, 0.036) {
                self.plunger.hit(1.4, 1.6e-4);
                self.engaged = true;
                self.e_last = self.faces(x_ring);
                self.xp = x_ring + self.e_last - 0.5 * self.backlash;
                self.xm = self.xp;
                self.vp = 0.0;
                self.slip = 0.0;
            }
            self.t += dt;
        } else {
            if crossed(self.off, 0.015) { self.plunger.hit(0.7, 4.0e-4); }
            if crossed(self.off, 0.060) && self.engaged {
                self.engaged = false;
                self.plunger.hit(0.25, 2.5e-4);
            }
            self.off += dt;
        }
        // the plunger also closes the motor's contact, a moment after it has pushed the pinion in
        let power = key && self.t > 0.085;
        let n = self.vm / self.r_ring * 60.0 / TAU;
        let current = if power { 1.0 / (1.0 + n.max(0.0) / self.knee) } else { 0.0 };
        // ---- one-way clutch: pushes the pinion, lets it run ahead
        let mut clutch = 0.0;
        let u = self.xm - self.xp - self.slip;
        let mut running_ahead = 0.0;
        if self.engaged {
            if u < 0.0 {
                self.slip = self.xm - self.xp;
                running_ahead = (self.vp - self.vm).max(0.0);
                clutch = -4.0 * running_ahead.min(3.0);
            } else {
                // (a starter drive cushions: a spring, not a solid shaft)
                clutch = (3.0e6 * u + 3000.0 * (self.vm - self.vp)).max(0.0);
            }
        }
        self.load += (clutch.max(0.0) - self.load) * TAU * 60.0 * dt;
        // ---- teeth of pinion and ring
        let mut teeth = 0.0;
        if self.engaged {
            let e = self.faces(x_ring);
            let ev = (e - self.e_last) / dt;
            self.e_last = e;
            let s = x_ring / self.pitch;
            // one pair of teeth carries, or two
            let k = 3.5e7 * (1.1 + 0.35 * (4.0 * ((TAU * s).sin() - 0.5)).tanh());
            let d = self.xp - x_ring - e;
            let v = self.vp - v_ring - ev;
            teeth = if d > 0.0 {
                (k * d + 1500.0 * v).max(0.0)
            } else if d < -self.backlash {
                (k * (d + self.backlash) + 1500.0 * v).min(0.0)
            } else {
                0.0
            };
        }
        // ---- motor and pinion
        let pull = if power { self.stall * current * current / self.r_ring } else { 0.0 };
        // friction always, and a brake that stops the rotor once it has no power
        let friction = self.drag / self.r_ring * if power { 1.0 } else { 3.0 };
        let was = self.vm;
        self.vm += (pull - clutch.max(0.0) - friction * (self.vm * 20.0).clamp(-1.0, 1.0)) / self.motor * dt;
        if !power && was > 0.0 && self.vm < 0.02 {
            self.vm = 0.0;
        }
        self.xm += self.vm * dt;
        if self.engaged {
            self.vp += (clutch - teeth - 25.0 * self.vp) / self.pinion * dt;
        } else {
            // drawn back onto its sleeve: turns with the motor
            self.vp = self.vm;
        }
        self.xp += self.vp * dt;

        // ---- forces that sound
        let angle = self.xm / self.r_pin * self.reduction;
        let speed = self.vm / self.r_pin * self.reduction;
        let x = self.noise.get(3000.0, dt);
        let mut gear = 0.0;
        if self.reduction > 1.01 {
            let load = clutch.max(0.0) * 0.48 + if power { 25.0 } else { 6.0 * (speed / 1500.0).abs().min(2.0) };
            let z = self.drive_teeth * angle;
            gear = load * (0.30 * z.sin() + 0.15 * (2.0 * z + 1.0).sin() + 0.08 * (3.0 * z + 2.0).sin()) * (1.0 + 0.3 * x);
        }
        let b = self.bars * angle;
        let mut rotor = self.unbalance * speed * speed * angle.sin()
            // the magnets pull hardest under load
            + 70.0 * (self.load / FULL).min(2.5).powi(2) * f64::from(power) * (b.sin() + 0.4 * (2.0 * b).sin())
            + 9.0 * (speed / 1500.0).powi(2) * x;
        // the rollers of the clutch chatter while the engine runs ahead of the motor
        if running_ahead > 0.05 {
            let p = 5.0 * (self.xp - self.xm) / self.r_pin;
            rotor += 60.0 * (running_ahead / 2.0).min(1.5) * ((p.sin() * 4.0).tanh() + 0.6 * x);
        }
        out.torque = teeth * self.r_ring;
        out.force = [teeth, gear, rotor, self.plunger.step(dt)];
        if !key && !self.engaged && self.vm <= 0.0 && self.off > 0.2 {
            self.active = false;
        }
        out
    }

    /// Crank speed (rpm) at which the motor now turns.
    pub fn rpm(&self) -> f64 {
        self.vm / self.r_ring * 30.0 / PI
    }
}
