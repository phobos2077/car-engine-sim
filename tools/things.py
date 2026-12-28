"""Writes things/<name>.bin: vibration modes of a drum, a clay pot and a grenade, from shape, wall and material (modes.py).

python tools/things.py   (numpy, scipy; half a minute). Read by src/blow.rs. All f32:
modes, contact rings, points per ring, drawn rings, drawn modes, mass, Ix, Iy, Iz, volume, centre height, 0;
contact rings (r, y); drawn rings (r, y); per mode: Hz, damping, n, turned, radiation (in step with acceleration, with velocity),
then (outward, up, around) per contact ring; per drawn mode (the lowest): outward movement per drawn ring."""
import sys, numpy as np
from pathlib import Path
sys.path.insert(0, str(Path(__file__).parent)); import modes as m
OUT = Path(__file__).resolve().parents[1] / "things"; SHOWN = 160; keep = {}
def expand(md, P, ids, nth, closed, size, rng, split=.004, V=0):
    nrm, dl = m.normals(P); th = np.arange(96) * 2 * np.pi / 96
    X = np.concatenate([np.stack([P[:, 0] * np.cos(a), P[:, 1], P[:, 0] * np.sin(a)], 1) for a in th]); dS = np.tile(dl * P[:, 0] * 2 * np.pi / 96, 96)
    draw = np.unique(np.linspace(0, len(P) - 1, 26).astype(int)); F, W, Q, N = [], [], [], []
    for f, n, U in md:
        wn = U[:, 0] * nrm[:, 0] + U[:, 1] * nrm[:, 1]
        for o in range(1 if n == 0 else 2):
            F.append(f * (1 + split * rng.normal())); W.append((wn[None] * np.cos(n * th - o * np.pi / 2)[:, None]).ravel()); N.append((n, o)); Q.append(np.r_[U[ids, :3].ravel(), wn[draw]])
    F, W, Q = np.array(F), np.array(W), np.array(Q)
    if V: F, Q, W = m.air(F, Q, W, dS, V)
    keep.update(N=np.array(N), P=P, ids=ids, draw=draw, nth=nth, Q=Q); return F, Q, X[:3], m.radiate(F, W, X, dS, closed, size)
def save(name, F, Z, Q, pts, G, mass, I, com, vol):
    name = {"barrel": "drum"}.get(name, name); k = keep; Z = Z + m.loss(F, G); i = np.argsort(F); s = min(SHOWN, len(F)); nr = len(k["ids"]); P = k["P"] - [0, com[1]]
    head = [len(F), nr, k["nth"], len(k["draw"]), s, mass, *I, vol, com[1], 0]
    rows = np.c_[F, Z, k["N"], G[:, 0].real, -G[:, 0].imag, k["Q"][:, :3 * nr]][i]
    np.concatenate([head, P[k["ids"]].ravel(), P[k["draw"]].ravel(), rows.ravel(), k["Q"][i[:s], 3 * nr:].ravel()]).astype("<f4").tofile(OUT / f"{name}.bin"); print(name, len(F), "modes,", (OUT / f"{name}.bin").stat().st_size // 1000, "kB")
m.expand, m.save = expand, save
if __name__ == "__main__":
    for f in (m.barrel, m.pot, m.grenade): m.rng.bit_generator.state = np.random.default_rng(4).bit_generator.state; f()
