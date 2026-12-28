"""Writes voices/*.json with untuned vowels: throat and mouth of an adult man from magnetic resonance pictures (Story 2005: mean
diameters and two modes, 44 sections from the glottis to the lips). `cargo run --release --example tune_voice` then fits the vowels."""
import json, os, sys
MEAN = "0.636 0.561 0.561 0.550 0.598 0.895 1.187 1.417 1.380 1.273 1.340 1.399 1.433 1.506 1.493 1.473 1.499 1.529 1.567 1.601 1.591 1.547 1.570 1.546 1.532 1.496 1.429 1.425 1.496 1.608 1.668 1.757 1.842 1.983 2.073 2.123 2.194 2.175 2.009 1.785 1.675 1.539 1.405 1.312"
# signs follow from the smooth course (the source's print lost them); the sign of a whole mode is free
ONE = "0.018 0.001 -0.013 -0.025 -0.036 -0.048 -0.062 -0.076 -0.093 -0.111 -0.130 -0.149 -0.167 -0.183 -0.196 -0.204 -0.207 -0.203 -0.193 -0.175 -0.151 -0.119 -0.082 -0.041 0.004 0.051 0.097 0.141 0.181 0.214 0.240 0.257 0.264 0.260 0.246 0.224 0.194 0.159 0.122 0.087 0.057 0.038 0.034 0.048"
TWO = "0.013 -0.007 -0.029 -0.059 -0.088 -0.108 -0.120 -0.123 -0.118 -0.107 -0.092 -0.075 -0.056 -0.035 -0.014 0.008 0.032 0.057 0.084 0.111 0.138 0.164 0.188 0.206 0.218 0.221 0.214 0.195 0.164 0.121 0.070 0.013 -0.046 -0.100 -0.143 -0.167 -0.165 -0.132 -0.066 0.031 0.148 0.264 0.346 0.338"
nums = lambda s: [float(x) for x in s.split()]
# airways after Weibel (1963), from the glottis down: length (m), diameter (m), number side by side
LUNG = [[.120, .0180, 1], [.0476, .0122, 2], [.0190, .0083, 4], [.0076, .0056, 8], [.0127, .0045, 16], [.0107, .0035, 32], [.0090, .0028, 64], [.0076, .0023, 128], [.0064, .00186, 256],
        [.0054, .00154, 512], [.0046, .00130, 1024], [.0039, .00109, 2048], [.0033, .00095, 4096], [.0027, .00082, 8192], [.0023, .00074, 16384]]
SIDES = [{"what": "left piriform fossa", "at": 0.022, "length": 0.017, "area": 0.7e-4}, {"what": "right piriform fossa", "at": 0.022, "length": 0.0185, "area": 0.7e-4}]
# consonants: place, opening (cm2), length and slant of the narrowing after Story 2005 (table I, 44 sections from the glottis to the lips)
at = lambda i: round((i - .5) / 44, 3)
LIPS, TIP, BACK = dict(at=at(44), range=.09, much=1.1), dict(at=at(39), range=.136, skew=1.1, much=1.3), dict(at=at(30), range=.2, skew=1.5, much=1.2, tau=.016, follow=.09)
HISS, HUSH, LIP = dict(at=at(38.5), area=.07, range=.18, skew=.7, hits=.965, tone=9000, edge=9500, lips=1.0, tau=.02), dict(at=at(33), area=.1, range=.25, skew=.5, hits=.95, tone=5000, low=4500, edge=6600, lips=1.6, room=.6, tau=.02), dict(at=at(43), area=.09, range=.09, hits=1.0)
CONSONANTS = {
    "M": dict(LIPS, nose=1, secs=.11), "N": dict(TIP, nose=1, secs=.105),
    "P": dict(LIPS, gap=1.2, secs=.13, early=.0, hiss=.01), "B": dict(LIPS, secs=.1, hiss=.01, swell=.35), "T": dict(TIP, lips=1.0, gap=1.2, secs=.13, early=.0, hiss=.02), "D": dict(TIP, lips=1.0, secs=.1, hiss=.02, swell=.45),
    "K": dict(BACK, gap=1.3, secs=.13, early=-.015, hiss=.025, hits=.78, tone=3000), "G": dict(BACK, secs=.115, hiss=.015, hits=.78, tone=3000, swell=.6),
    "S": dict(HISS, gap=2.0, secs=.15, early=.03, hiss=.0075), "Z": dict(HISS, area=.09, gap=.12, secs=.12, hiss=.025, swell=.25), "SH": dict(HUSH, gap=2.0, secs=.155, early=.03, hiss=.0115), "ZH": dict(HUSH, area=.12, gap=.12, secs=.12, hiss=.055, low=3500, swell=.25),
    "F": dict(LIP, gap=2.0, secs=.14, early=.03, hiss=.007), "V": dict(LIP, area=.06, secs=.085, hiss=.008), "X": dict(BACK, much=1.0, area=.13, gap=2.0, secs=.14, early=.03, hiss=.006, hits=.75, tone=500),
    "H": dict(at=.3, area=9, range=.05, gap=1.0, secs=.1, hiss=0), "L": dict(at=at(40), area=.1, range=.11, secs=.1, hiss=0),
    # the tip of the tongue beats against the palate
    "R": dict(at=at(38), range=.1, much=1.3, beat=22, secs=.09, tau=.005, hiss=.002)}
MAN = {"title": "Man", "order": 0, "pitch": 110, "push": 600, "learnt": -0.22, "gap": 0.0, "body": 0.25, "rest_gap": 0.0025,
       "folds": {"slices": 12, "length": 0.016, "thick": 0.003, "mucosa": 0.002, "ligament": 0.002, "muscle": 0.004, "damping": [0.17, 0.17, 0.17], "contact": 5, "swing": 6e-4, "soft_edge": 2e-5, "lean": 1.3e-4, "uneven": 0.02, "chink": 1e-6},
       "airways": {"air": 0.0045, "resistance": 1.5e5, "loss": 5, "wall": {"mass": 15.4, "damping": 6000, "stiffness": 2000000}, "tubes": LUNG},
       "tract": {"loss": 8, "wall": {"mass": 15.4, "damping": 3500, "stiffness": 380000}, "sides": SIDES},
       # nose and its sinuses: fitted to the hum of M and N in the reference
       "nose": {"at": 0.085, "d": [14.0, 12.3, 14.5, 12.3, 12.1, 14.0], "length": 0.11, "loss": 5.0, "port": 0.000123, "sinuses": [{"at": 0.0765, "area": 1.15e-05, "length": 0.005, "volume": 2.24e-05, "damp": 145.0}, {"at": 0.0337, "area": 3.95e-05, "length": 0.005, "volume": 1.03e-05, "damp": 635.0}, {"at": 0.0643, "area": 4e-05, "length": 0.005, "volume": 1.94e-06, "damp": 691.0}]},
       "consonants": CONSONANTS,
       # correction of the string at held pitches, read off after 1.2 s: Hz, correction, ..
       "practised": [95, -.294, 112, -.229, 134, -.215, 159, -.213, 189, -.199, 225, -.197, 268, -.185],
       "noise": {"glottis": 0.004, "mouth": 0.0007}, "skin": 0.3, "effort": {"A": 0.88, "O": 1.05, "U": 1.25, "E": 1.0, "I": 1.3},
       # resonances (Hz) with the folds shut that give the formants of the Qwen3-TTS reference voice while it sounds
       "wanted": {"length": 0.168, "A": [705, 1290, 2500, 3500], "O": [410, 740, 2640, 3180], "U": [325, 650, 2460, 3350], "E": [432, 1740, 2500, 3500], "I": [250, 2110, 2720, 3450]}}
def smaller(o, k):
    return [[a * k, b * k, c] for a, b, c in o]
WOMAN = dict(MAN, sings=.82, practised=[145, -.275, 176, -.243, 210, -.204, 249, -.197, 297, -.178, 353, -.146, 499, -.17], title="Woman", order=1, pitch=205, push=700,
       folds=dict(MAN["folds"], length=0.0105, thick=0.0025, damping=[0.09, 0.09, 0.09], swing=3e-4, mucosa=0.0015, ligament=0.0015, muscle=0.003, soft_edge=1.5e-5, lean=1.4e-4, chink=1.5e-6),
       airways=dict(MAN["airways"], air=0.0033, resistance=1.9e5, tubes=[[round(a, 5), round(b, 6), c] for a, b, c in smaller(LUNG, 0.87)]),
       tract=dict(MAN["tract"], sides=[dict(s, at=0.018, length=round(s["length"] * 0.8, 4), area=0.45e-4) for s in SIDES]),
       consonants={**{k: {**c, "hiss": round(c.get("hiss", 0) * .7, 4)} for k, c in CONSONANTS.items()}, "V": dict(CONSONANTS["V"], hiss=.02, gap=.05), "S": dict(CONSONANTS["S"], hiss=.0035)}, nose={"at": 0.072, "d": [12.5, 12.0, 14.2, 12.0, 9.57, 9.23], "length": 0.1, "loss": 5.0, "port": 0.000148, "sinuses": [{"at": 0.0217, "area": 1.13e-05, "length": 0.005, "volume": 4e-05, "damp": 103.0}, {"at": 0.0484, "area": 2.51e-05, "length": 0.005, "volume": 2e-05, "damp": 209.0}, {"at": 0.0199, "area": 2.78e-05, "length": 0.005, "volume": 3.14e-06, "damp": 1030.0}]}, rest_gap=0.0018,
       wanted={"length": 0.143, "A": [850, 1400, 2950, 4100], "O": [430, 880, 2950, 3950], "U": [345, 740, 2850, 3950], "E": [545, 2300, 2980, 4250], "I": [300, 2700, 3400, 4300]})
def text(o, ind=0):
    if isinstance(o, dict) and ind < 4: return "{\n" + ",\n".join(" " * (ind + 2) + json.dumps(k) + ": " + text(v, ind + 2) for k, v in o.items()) + "\n" + " " * ind + "}"
    return json.dumps(o)
def warp(v, pharynx):
    """a woman's throat is shorter above all below the soft palate: her mean shape has its pharynx pressed together"""
    n = len(v); cut = 0.5; out = []
    for i in range(n):
        x = (i + 0.5) / n; c = cut * pharynx / (cut * pharynx + 1 - cut)
        y = x / c * cut if x < c else cut + (x - c) / (1 - c) * (1 - cut); s = y * n - 0.5; k = min(max(int(s), 0), n - 2); out.append(round(v[k] + (v[k + 1] - v[k]) * min(max(s - k, 0), 1), 4))
    return out
for name, j, pharynx, scale in (("man", MAN, 1, 1), ("woman", WOMAN, 0.88, 0.9)):
    p = os.path.join(os.path.dirname(__file__), "..", "voices", name + ".json")
    if os.path.exists(p) and "--again" not in sys.argv: print(name, "is there; --again starts over"); continue
    d = [round(10 * scale * x, 2) for x in warp(nums(MEAN), pharynx)]
    j = dict(j, modes={"scale": scale, "one": warp(nums(ONE), pharynx), "two": warp(nums(TWO), pharynx)}, vowels={"neutral": {"length": j["wanted"]["length"], "d": d}})
    open(p, "w", newline="\n").write(text(j) + "\n")
