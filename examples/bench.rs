//! Cost of the parts of one time step.
use engine_sim::gas::*;
fn main() {
    let sp: Vec<PipeSpec> = (0..11).map(|_| PipeSpec { len: 1.1, d: vec![(0.0, 0.045), (1.0, 0.045)], t_wall: 800.0, t_gas: 800.0, liner: None }).collect();
    let mut n = Net::new(1.33, 0.011, &sp, 0.008);
    let ends = vec![[Flux { mom: P0 * 0.00159, ..Default::default() }; 2]; 11];
    println!("{} cells", n.cells());
    let k = 100_000;
    let t = std::time::Instant::now();
    for _ in 0..k { n.primitives(); }
    println!("primitives {:.2} ns/cell", t.elapsed().as_secs_f64() * 1e9 / k as f64 / n.cells() as f64);
    for (name, f) in [("reconstruct", Net::reconstruct as fn(&mut Net, f64)), ("hllc", |n: &mut Net, _| n.hllc()), ("update", Net::update)] {
        let t = std::time::Instant::now();
        for _ in 0..k { f(&mut n, 1e-9); }
        println!("{name} {:.2} ns/cell", t.elapsed().as_secs_f64() * 1e9 / k as f64 / n.cells() as f64);
    }
    let t = std::time::Instant::now();
    for _ in 0..k { n.primitives(); n.step(1e-9, &ends); }
    println!("step {:.2} ns/cell", t.elapsed().as_secs_f64() * 1e9 / k as f64 / n.cells() as f64);
}
