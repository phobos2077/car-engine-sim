"""Calculated vowels against reference recordings: pitch, formants (LPC), share of the bands.
python tools/voice_compare.py man out/refs out/man   (refs: <who>_<vowel>_*.wav; the other folder: A.wav .. from `--example voice_set`)"""
import glob, sys
import numpy as np
import soundfile as sf
from scipy.linalg import solve_toeplitz
from scipy.signal import lfilter, resample_poly

FS = 48000
def load(p):
    x, r = sf.read(p)
    x = x if x.ndim == 1 else x[:, 0]
    g = np.gcd(FS, r)
    x = resample_poly(x, FS // g, r // g)
    return x - x.mean()
def pitch(x):
    """every 10 ms: pitch and how alike two neighbouring periods are"""
    n, out = int(.04 * FS), []
    for i in range(0, len(x) - 2 * n, 480):
        a = x[i:i + 2 * n] - x[i:i + 2 * n].mean()
        c = np.fft.irfft(np.fft.rfft(a, 4 * n) * np.conj(np.fft.rfft(a[:n], 4 * n)))[:n]
        e = np.concatenate([[0], np.cumsum(a ** 2)])
        c = c / np.sqrt((a[:n] ** 2).sum() * (e[n:2 * n] - e[:n]) + 1e-12)
        lo, hi = FS // 500, min(FS // 60, n - 2)
        k = lo + int(np.argmax(c[lo:hi] > .93 * c[lo:hi].max()))
        while k < hi and c[k + 1] > c[k]: k += 1
        out.append((FS / k, c[k]))
    return np.array(out)
def pieces(p):
    """middles of the voiced stretches of at least 50 ms"""
    x = load(p); f = pitch(x); e = np.array([np.sqrt(np.mean(x[i * 480:i * 480 + 960] ** 2)) for i in range(len(f))]); s, out = None, []
    for i, on in enumerate(list((f[:, 1] > .7) & (e > .2 * e.max())) + [False]):
        if on and s is None: s = i
        if not on and s is not None:
            k = (i - s) // 5
            if i - s >= 5: out.append((x[(s + k) * 480:(i - k + 2) * 480], f[s + k:i - k, 0]))
            s = None
    return out
def formants(x, top):
    r = 2 * top; y = resample_poly(np.pad(x, 1500), r, FS); y = lfilter([1, -np.exp(-2 * np.pi * 50 / r)], 1, y); n = int(.06 * r); w = np.exp(-12 * (np.arange(n) / n - .5) ** 2) - np.exp(-3); T = []
    for i in range(0, len(y) - n, n // 2):
        a = y[i:i + n] * w; c = np.correlate(a, a, "full")[n - 1:n + 12]; c[0] *= 1 + 1e-9
        z = np.roots(np.concatenate([[1], -solve_toeplitz(c[:12], c[1:13])])); z = z[z.imag > 0]
        f, b = np.angle(z) * r / 2 / np.pi, -np.log(np.abs(z)) * r / np.pi
        T.append((sorted(f[(f > 150) & (b < 420) & (f < top - 100)]) + [np.nan] * 4)[:4])
    return np.nanmedian(np.array(T), 0)
def bands(x):
    n = 8192; x = np.pad(x, (0, max(0, 9000 - len(x)))); P = sum(np.abs(np.fft.rfft(x[i:i + n] * np.hanning(n))) ** 2 for i in range(0, len(x) - n, n // 2)); f = np.arange(len(P)) * FS / n
    return [10 * np.log10(P[(f >= a) & (f < b)].sum() / P[f > 50].sum() + 1e-12) for a, b in ((50, 500), (500, 1000), (1000, 2000), (2000, 3000), (3000, 4000), (4000, 6000), (6000, 9000))]
who, refs, sim = sys.argv[1:4]
print("          pitch | formants (Hz)           | dB: <0.5  0.5-1  1-2  2-3  3-4  4-6  6-9 kHz")
for v in "AOUEI":
    for name, files in (("reference", glob.glob(f"{refs}/{who}_{v}_*.wav")), ("simulated", [f"{sim}/{v}.wav"])):
        P = sum([pieces(p) for p in sorted(files)], [])
        if not P: print(v, name, "nothing voiced"); continue
        F = np.nanmedian([formants(x, 5000 if who == "man" else 5500) for x, _ in P], 0)
        B = np.average([bands(x) for x, _ in P], 0, [len(x) for x, _ in P])
        print(v, name[:3], f"{np.median(np.concatenate([f for _, f in P])):7.0f}  |", " ".join(f"{x:5.0f}" for x in F), " |        ", "  ".join(f"{x:4.0f}" for x in B))
