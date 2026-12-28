//! The moving parts of a gun that loads itself: gas from a port in the barrel throws the bolt carrier back against its spring, it
//! hits the end, comes home, picks up a round and slams shut.
use crate::json::Json;
use crate::shot::{self, Gun, Shot, PLACES, STEP, VIEW};
use std::f64::consts::PI;

/// A blow on the metal: from when, how hard (N s), how long (s), at the rear end instead of the breech, along the gun (+ = forward).
pub struct Knock { pub t: f64, pub push: f64, pub long: f64, pub rear: bool, pub along: f64 }
#[derive(Default)]
pub struct Cycle {
    pub knocks: Vec<Knock>,
    /// gas let out at the action: Pa at 1 m, 48 kHz
    pub vent: Vec<f32>,
    /// how far back the carrier is (m), every 0.5 ms
    pub path: Vec<f64>,
    /// greatest speed backwards (m/s), and when it is home again (s)
    pub speed: f64,
    pub home: f64,
}

pub fn cycle(g: &Gun, j: &Json, s: &Shot) -> Cycle {
    let mut c = Cycle::default();
    let Some(b) = j.at("bolt") else { return c };
    let f = |n: &str, d: f64| b.f_or(n, d);
    let (mass, travel, preload, spring) = (f("mass", 0.43).max(0.05), f("travel", 0.095), f("preload", 28.0), f("spring", 330.0));
    let (port, area, key, room, vent) = (f("port", 0.33), f("port_area", 4e-6), f("key_area", 1.3e-4), f("key_room", 4e-6), f("vent", 1.4e-5));
    let gas = 4.0e5f64;      // R T of the gas after its way through the tube
    let flow = |from: f64, to: f64, a: f64| if from > to { 0.66 * a * from / gas.sqrt() * (1.0 - (to / from).powi(2)).sqrt() } else { 0.0 };
    // the holes in the carrier come free little by little
    let open = |x: f64| 2e-7 + vent * ((x - 0.004) / 0.012).clamp(0.0, 1.0);
    let spot = ((port / (g.barrel + VIEW) * PLACES as f64) as usize).min(PLACES - 1);
    let barrel = |t: f64| s.map.get((t / STEP) as usize * PLACES + spot).map_or(101_325.0, |&p| p as f64);
    let passed = |t: f64| s.edge.get((t / STEP) as usize).map_or(true, |&e| e > port);
    let late = 0.4 / 600.0;      // along the gas tube
    let (mut p, mut x, mut v) = (101_325.0, 0.0f64, 0.0f64);
    let dt = 2.5e-6;
    let (mut out, mut back, mut done) = (vec![], false, [false; 4]);
    let mut hit = |t: f64, push: f64, long: f64, rear: bool, along: f64| c.knocks.push(Knock { t, push, long, rear, along });
    let mut i = 0usize;
    loop {
        let t = i as f64 * dt;
        let q = t - late;
        let up = if q > 0.0 && passed(q) { barrel(q) } else { 101_325.0 };
        let (fill, spill) = (0.35 * flow(up, p, area), flow(p, up, 0.35 * area) + flow(p, 101_325.0, open(x)));
        p = (p + dt * 1.3 / (room + key * x) * (gas * (fill - spill) - p * key * v)).max(101_325.0);
        let push = (p - 101_325.0) * key;
        let held = preload + spring * x;
        if x > 0.0 || push > held {
            v += dt * (push - held - if v > 0.0 { 10.0 } else { -10.0 }) / mass;
            x += v * dt;
        }
        if i % 2 == 0 { out.push((t, flow(p, 101_325.0, open(x)) * 4.3 * gas)); }
        c.speed = c.speed.max(v);
        // turns the bolt out, throws the case away, cocks the hammer
        if !done[0] && x > 0.006 { done[0] = true; hit(t, 0.06 * v, 1.5e-4, false, -1.0); }
        if !done[1] && x > 0.045 { done[1] = true; hit(t, 0.03 * v, 4e-4, false, -0.5); }
        if x > travel && v > 0.0 {
            hit(t, mass * v * 1.35, 9e-4, true, -1.0);
            v *= -0.35;
            back = true;
        }
        if back && !done[2] && x < 0.075 && v < 0.0 { done[2] = true; hit(t, 0.05 * -v, 3e-4, false, 0.5); v *= 0.96; }
        if x <= 0.0 && v < 0.0 {
            // home; the loose weights in the buffer keep it there
            hit(t, mass * -v, 2.2e-4, false, 1.0);
            hit(t + 1.1e-3, mass * -v * 0.25, 4e-4, true, 1.0);
            c.home = t;
            c.path.push(0.0);
            break;
        }
        if i % 200 == 0 { c.path.push(x); }
        i += 1;
        if t > 0.25 || (t > 0.05 && x == 0.0) { break; }
    }
    c.vent = crate::steel::down(&shot::weaken(&shot::monopole(&out, out.last().map_or(0.0, |o| o.0).min(0.06))));
    c
}

/// Force at the breech, at the rear end, and along the gun, at time `t`.
pub fn force(k: &[Knock], t: f64) -> [f64; 3] {
    let mut o = [0.0; 3];
    for h in k {
        let q = (t - h.t) / h.long;
        if q > 0.0 && q < 1.0 {
            let f = h.push * PI / (2.0 * h.long) * (PI * q).sin();
            o[h.rear as usize] += f;
            o[2] += f * h.along;
        }
    }
    o
}
pub const LOOK: f64 = 200.0 * 2.5e-6;
