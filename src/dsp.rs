//! Small signal tools: decimation, FFT, order analysis, WAV files.
use std::f64::consts::{PI, TAU};
use std::io::{Read, Write};

/// Polyphase low-pass and decimation by `m` for several channels.
pub struct Decimator {
    m: usize,
    h: Vec<f32>,
    buf: Vec<Vec<f32>>,
    pos: usize,
    phase: usize,
}
impl Decimator {
    pub fn new(m: usize, ch: usize) -> Self {
        let taps = 40 * m + 1;
        let fc = 0.45 / m as f64; // 21.6 kHz at 48 kHz out
        let mid = (taps - 1) as f64 / 2.0;
        let mut h: Vec<f64> = (0..taps)
            .map(|i| {
                let x = i as f64 - mid;
                let s = if x == 0.0 { 2.0 * fc } else { (TAU * fc * x).sin() / (PI * x) };
                let w = i as f64 / (taps - 1) as f64;
                s * (0.42 - 0.5 * (TAU * w).cos() + 0.08 * (2.0 * TAU * w).cos())
            })
            .collect();
        let g: f64 = h.iter().sum();
        h.iter_mut().for_each(|x| *x /= g);
        Decimator { m, h: h.iter().map(|&x| x as f32).collect(), buf: vec![vec![0.0; 2 * taps]; ch], pos: 0, phase: 0 }
    }
    /// Feed one sample per channel; every m-th call yields one output sample per channel.
    #[inline]
    pub fn push(&mut self, x: &[f64], out: &mut [f32]) -> bool {
        let n = self.h.len();
        for (b, &v) in self.buf.iter_mut().zip(x) {
            b[self.pos] = v as f32;
            b[self.pos + n] = v as f32;
        }
        self.pos = (self.pos + 1) % n;
        self.phase += 1;
        if self.phase < self.m {
            return false;
        }
        self.phase = 0;
        for (b, o) in self.buf.iter().zip(out.iter_mut()) {
            let w = &b[self.pos..self.pos + n];
            let mut s = [0.0f32; 8];
            for (a, c) in w.chunks_exact(8).zip(self.h.chunks_exact(8)) {
                for k in 0..8 {
                    s[k] += a[k] * c[k];
                }
            }
            let r = n / 8 * 8;
            let mut t: f32 = s.iter().sum();
            for k in r..n {
                t += w[k] * self.h[k];
            }
            *o = t;
        }
        true
    }
}

pub fn write_wav(path: &std::path::Path, ch: &[&[f32]], rate: u32, gain: f32) -> std::io::Result<()> {
    let n = ch[0].len();
    let c = ch.len();
    let bytes = (n * c * 2) as u32;
    let mut o = Vec::with_capacity(44 + bytes as usize);
    o.extend(b"RIFF");
    o.extend((36 + bytes).to_le_bytes());
    o.extend(b"WAVEfmt ");
    o.extend(16u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend((c as u16).to_le_bytes());
    o.extend(rate.to_le_bytes());
    o.extend((rate * c as u32 * 2).to_le_bytes());
    o.extend((c as u16 * 2).to_le_bytes());
    o.extend(16u16.to_le_bytes());
    o.extend(b"data");
    o.extend(bytes.to_le_bytes());
    let mut r = 0x1234_5678u32;
    let mut tri = || {
        let mut d = 0.0f32;
        for _ in 0..2 {
            r ^= r << 13;
            r ^= r >> 17;
            r ^= r << 5;
            d += (r >> 8) as f32 / 16_777_216.0;
        }
        d - 1.0
    };
    for i in 0..n {
        for x in ch {
            o.extend((((x[i] * gain * 32767.0) + tri()).round().clamp(-32768.0, 32767.0) as i16).to_le_bytes());
        }
    }
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::File::create(path)?.write_all(&o)
}

/// 16-bit PCM or 32-bit float WAV, first channel, -> samples in -1..1 and rate.
pub fn read_wav(path: &std::path::Path) -> Result<(Vec<f32>, u32), String> {
    let mut b = vec![];
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut b)).map_err(|e| format!("{}: {e}", path.display()))?;
    let u16at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let u32at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    if b.len() < 44 || &b[0..4] != b"RIFF" {
        return Err("not a WAV file".into());
    }
    let (mut i, mut fmt) = (12, (1u16, 1usize, 48000u32, 16u16));
    while i + 8 <= b.len() {
        let n = u32at(i + 4) as usize;
        if &b[i..i + 4] == b"fmt " {
            fmt = (u16at(i + 8), u16at(i + 10) as usize, u32at(i + 12), u16at(i + 22));
        } else if &b[i..i + 4] == b"data" {
            let end = (i + 8 + n).min(b.len());
            let d = &b[i + 8..end];
            let v = match fmt.3 {
                16 => d.chunks_exact(2 * fmt.1).map(|s| i16::from_le_bytes([s[0], s[1]]) as f32 / 32768.0).collect(),
                32 => d.chunks_exact(4 * fmt.1).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]])).collect(),
                k => return Err(format!("{k}-bit WAV not supported")),
            };
            return Ok((v, fmt.2));
        }
        i += 8 + n + (n & 1);
    }
    Err("no data in WAV".into())
}

/// In-place radix-2 FFT.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut b = n >> 1;
        while j & b != 0 {
            j ^= b;
            b >>= 1;
        }
        j ^= b;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut l = 2;
    while l <= n {
        let a = -TAU / l as f64;
        let turn: Vec<(f64, f64)> = (0..l / 2).map(|k| (a * k as f64).sin_cos()).collect();
        for (re, im) in re.chunks_exact_mut(l).zip(im.chunks_exact_mut(l)) {
            let ((r0, r1), (i0, i1)) = (re.split_at_mut(l / 2), im.split_at_mut(l / 2));
            for ((((r0, r1), i0), i1), (s, c)) in r0.iter_mut().zip(r1).zip(i0).zip(i1).zip(&turn) {
                let (tr, ti) = (*r1 * c - *i1 * s, *r1 * s + *i1 * c);
                (*r1, *i1) = (*r0 - tr, *i0 - ti);
                *r0 += tr;
                *i0 += ti;
            }
        }
        l <<= 1;
    }
}

/// Averaged power spectrum (Hann, half overlap); bin k = k * rate / n.
pub fn spectrum(x: &[f32], n: usize) -> Vec<f64> {
    let mut p = vec![0.0; n / 2];
    let mut c = 0.0;
    let mut i = 0;
    while i + n <= x.len() {
        let mut re: Vec<f64> = (0..n).map(|k| x[i + k] as f64 * (0.5 - 0.5 * (TAU * k as f64 / n as f64).cos())).collect();
        let mut im = vec![0.0; n];
        fft(&mut re, &mut im);
        for k in 0..n / 2 {
            p[k] += (re[k] * re[k] + im[k] * im[k]) * 8.0 / 3.0 / (n as f64 * n as f64) * 2.0;
        }
        c += 1.0;
        i += n / 2;
    }
    p.iter_mut().for_each(|v| *v /= f64::max(c, 1.0));
    p
}

/// Third-octave levels (dB re 1) from 25 Hz to 20 kHz.
pub fn thirds(x: &[f32], rate: f64) -> Vec<(f64, f64)> {
    let n = 16384;
    let p = spectrum(x, n);
    (-16..14)
        .map(|i| {
            let f = 1000.0 * 2f64.powf(i as f64 / 3.0);
            let (a, b) = (f / 2f64.powf(1.0 / 6.0), f * 2f64.powf(1.0 / 6.0));
            let s: f64 = p.iter().enumerate().filter(|(k, _)| { let q = *k as f64 * rate / n as f64; q >= a && q < b }).map(|(_, v)| v).sum();
            (f, 10.0 * (s + 1e-20).log10())
        })
        .collect()
}

pub fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|&v| v as f64 * v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
}
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |a, &b| a.max(b.abs()))
}
