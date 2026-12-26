//! The running engine in the program: two threads and a socket (the browser version uses `wasm.rs` instead).
use crate::json::Json;
use crate::live::{Metal, Motor, Wish};
use std::io::Write;
use std::sync::mpsc::sync_channel;
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct Hand {
    wish: Wish,
    seen: Instant,
    closed: bool,
}
pub struct Live {
    hand: Mutex<Hand>,
    /// the engine that runs
    pub eng: Mutex<Json>,
    /// new engine data waiting
    pub next: Mutex<Option<Json>>,
}
impl Live {
    pub fn new(eng: Json) -> Live {
        Live { hand: Mutex::new(Hand { wish: Wish::default(), seen: Instant::now(), closed: false }), eng: Mutex::new(eng), next: Mutex::new(None) }
    }
    pub fn control(&self, j: &Json) {
        let mut h = self.hand.lock().unwrap();
        h.seen = Instant::now();
        h.wish.take(j);
    }
    pub fn close(&self) {
        self.hand.lock().unwrap().closed = true;
    }

    fn motor(&self, mut send: impl FnMut(crate::live::Part) -> bool) {
        let mut m = Motor::default();
        *self.next.lock().unwrap() = Some(self.eng.lock().unwrap().clone());
        loop {
            let mut next = self.next.lock().unwrap().take();
            if next.is_none() && m.broken() {
                next = m.eng.clone();
            }
            if let Some(j) = next {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| m.change(j)));
                let part = made.unwrap_or_else(|e| crate::live::Part::Failed(e.downcast_ref::<String>().cloned().unwrap_or("these numbers do not make an engine".into())));
                if let Some(j) = &m.eng { *self.eng.lock().unwrap() = j.clone(); }
                if !send(part) { return; }
            }
            let (w, quiet) = {
                let h = self.hand.lock().unwrap();
                let quiet = h.seen.elapsed().as_secs_f64();
                if h.closed || quiet > 20.0 { return; }
                (h.wish.clone(), quiet)
            };
            let clock = Instant::now();
            match m.block(&w, quiet) {
                None => std::thread::sleep(Duration::from_millis(1)),
                Some(part) => {
                    if w.speed == 1.0 { m.cost += 0.02 * (clock.elapsed().as_secs_f64() / 0.01 - m.cost); }
                    if !send(part) { return; }
                }
            }
        }
    }
}

/// Runs until the page goes away.
pub fn stream(s: &mut dyn Write, live: &Live) -> std::io::Result<()> {
    std::thread::scope(|sc| {
        let (tx, rx) = sync_channel(8);
        let t = sc.spawn(move || live.motor(|p| tx.send(p).is_ok()));
        let mut metal = Metal::default();
        let mut r = Ok(());
        for part in rx {
            r = s.write_all(&metal.pack(part)).and_then(|_| s.flush());
            if r.is_err() { break; }
        }
        live.close();
        let _ = t.join();
        r
    })
}
