//! Random numbers and turbulence noise whose bandwidth follows the flow (Strouhal number).

#[derive(Clone)]
pub struct Rng(u64);
impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03)
    }
    #[inline]
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0..1
    #[inline]
    pub fn uni(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform with unit variance.
    #[inline]
    pub fn white(&mut self) -> f64 {
        (self.uni() - 0.5) * 3.464_101_6
    }
    pub fn gauss(&mut self) -> f64 {
        let u = self.uni().max(1e-12);
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * self.uni()).cos()
    }
}

/// Unit-variance noise: flat below the frequency given at each call, 6 dB / octave above it (12 above eight times
/// the frequency), thinned below a tenth of it: the usual haystack of jet and wall turbulence.
#[derive(Clone)]
pub struct Turb {
    rng: Rng,
    a: f64,
    b: f64,
    c: f64,
    ka: f64,
    kb: f64,
    kn: f64,
    left: u32,
}
impl Turb {
    pub fn new(seed: u64) -> Self {
        Turb { rng: Rng::new(seed), a: 0.0, b: 0.0, c: 0.0, ka: 0.1, kb: 0.8, kn: 1.0, left: 0 }
    }
    #[inline]
    pub fn get(&mut self, f: f64, dt: f64) -> f64 {
        if self.left == 0 {
            self.left = 16;
            let w = std::f64::consts::TAU * f.max(20.0) * dt;
            self.ka = 1.0 - (-w).exp();
            self.kb = 1.0 - (-8.0 * w).exp();
            // variance of white noise after two one-pole low passes p, q
            let (p, q) = (1.0 - self.ka, 1.0 - self.kb);
            let var = (self.ka * self.kb).powi(2) * (1.0 + p * q) / ((1.0 - p * p) * (1.0 - q * q) * (1.0 - p * q));
            self.kn = 1.0 / var.sqrt();
        }
        self.left -= 1;
        let x = self.rng.white() * self.kn;
        self.a += self.ka * (x - self.a);
        self.b += self.kb * (self.a - self.b);
        self.c += 0.1 * self.ka * (self.b - self.c);
        self.b - self.c
    }
}
