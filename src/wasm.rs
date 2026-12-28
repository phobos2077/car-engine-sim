//! The running engine for the browser, without any glue library: the page copies text into `buffer`, calls, and reads the
//! answer from the same buffer. Used by web/engine-worker.js.
use crate::json::Json;
use crate::listen::{Listener, Place};
use crate::live::{responses_for, Metal, Motor, Part, Wish};

#[derive(Default)]
struct All {
    buf: Vec<u8>,
    motor: Motor,
    metal: Metal,
    wish: Wish,
}
fn all() -> &'static mut All {
    static mut ALL: Option<All> = None;
    // a worker has one thread, and no export calls another
    unsafe { (*std::ptr::addr_of_mut!(ALL)).get_or_insert_with(All::default) }
}
fn text(a: &All, n: usize) -> Option<Json> {
    Json::parse(std::str::from_utf8(a.buf.get(..n)?).ok()?).ok()
}
fn answer(a: &mut All, b: Vec<u8>) -> usize {
    a.buf = b;
    a.buf.len()
}

/// Room for `n` bytes; the address of the buffer.
#[no_mangle]
pub extern "C" fn buffer(n: usize) -> *mut u8 {
    let a = all();
    if a.buf.len() < n { a.buf.resize(n, 0); }
    a.buf.as_mut_ptr()
}
/// Engine data (JSON) in the buffer; answers with messages as the program streams them.
#[no_mangle]
pub extern "C" fn change(n: usize) -> usize {
    let a = all();
    let part = match text(a, n) { Some(j) => a.motor.change(j), None => Part::Failed("engine data expected".into()) };
    let b = a.metal.pack(part);
    answer(a, b)
}
#[no_mangle]
pub extern "C" fn control(n: usize) {
    let a = all();
    if let Some(j) = text(a, n) { a.wish.take(&j); }
}
/// One short piece, 0 = nothing due. `cost` = computing time against life, for the display.
#[no_mangle]
pub extern "C" fn block(quiet: f64, cost: f64) -> usize {
    let a = all();
    a.motor.cost = cost;
    if a.motor.broken() {
        let j = a.motor.eng.clone().unwrap();
        let part = a.motor.change(j);
        let b = a.metal.pack(part);
        return answer(a, b);
    }
    match a.motor.block(&a.wish, quiet) {
        None => 0,
        Some(p) => { let b = a.metal.pack(p); answer(a, b) }
    }
}
/// A question for `places::answer` in the buffer; answers with 1 and its bytes, or 0 and a message.
#[no_mangle]
pub extern "C" fn place(n: usize) -> usize {
    let a = all();
    let r = text(a, n).ok_or_else(|| "question expected".to_string()).and_then(|j| crate::places::answer(&j));
    let b = match r { Ok(b) => [vec![1, 0, 0, 0], b].concat(), Err(e) => [vec![0, 0, 0, 0], e.into_bytes()].concat() };
    answer(a, b)
}
/// A question for `voice::answer`, answered like `place`.
#[no_mangle]
pub extern "C" fn voice(n: usize) -> usize {
    let a = all();
    let r = text(a, n).ok_or_else(|| "question expected".to_string()).and_then(|j| crate::voice::answer(&j));
    let b = match r { Ok(b) => [vec![1, 0, 0, 0], b].concat(), Err(e) => [vec![0, 0, 0, 0], e.into_bytes()].concat() };
    answer(a, b)
}
/// Buffer: {"engine": .., "pos": [x, y, z], "ground": g, "place": ".."}; 0 = failed.
#[no_mangle]
pub extern "C" fn responses(n: usize) -> usize {
    let a = all();
    let Some(j) = text(a, n) else { return 0 };
    let (Some(eng), Ok(pos)) = (j.at("engine"), <[f64; 3]>::try_from(j.nums("pos"))) else { return 0 };
    let mut l = Listener { pos, ground: j.f_or("ground", 0.85), place: Place::parse(j.s("place")) };
    if l.place == Place::Cabin { l = Listener::driver(); }
    match responses_for(eng, l) { Ok(b) => answer(a, b), Err(_) => 0 }
}
