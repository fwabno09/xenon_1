"""Where does an advance rule part company with PowerPoint's own pen positions? PowerPoint's per-character BoundLeft (measure_char_lefts.ps1) against the
positions that candidate rules give from the engine's plain and kerned advances (char_advances.rs).

usage: python -I report_char_lefts.py PP.csv ENGINE.csv [SIZE_PT [UPEM]]
Rules, each a pen position in points (the advance is rounded to a master unit, 1/8 pt, half away from zero):
  R0  the kerned advance rounded as a whole            (what the engine did until the exact-kerning change)
  R1  the PLAIN advance rounded + the kern at full precision, in font units   (PowerPoint; matches every character of a 195-character Calibri 14 pt
      paragraph to the 0.01 pt PowerPoint reports, but for the pairs holding a hyphen-minus, which Calibri does not kern)
  R3  the plain advance rounded + the kern rounded to 1/64 pt;   R4  the same to 1/100 pt
Prints, per rule, the largest and RMS deviation, the number of characters further than 0.0105 pt from PowerPoint's, and the steps where the first
rule's deviation jumps (with the character, so a pair class that differs shows).
"""
import csv
import math
import sys

pp = [(r["cp"], float(r["left"])) for r in csv.DictReader(open(sys.argv[1], encoding="ascii"))]
eng = [(r["cp"], int(r["unkerned"]), int(r["kerned"]), int(r["run"])) for r in csv.DictReader(open(sys.argv[2], encoding="ascii"))]
size = float(sys.argv[3]) if len(sys.argv) > 3 else 14.0
upem = float(sys.argv[4]) if len(sys.argv) > 4 else 2048.0
assert len(pp) == len(eng), (len(pp), len(eng))


def rnd(x):
    return math.floor(x + 0.5) if x >= 0 else -math.floor(-x + 0.5)


def advance(rule, un, ke):
    plain = rnd(un * size / upem * 8) / 8
    kern = (ke - un) * size / upem
    if rule == "R0":
        return rnd(ke * size / upem * 8) / 8
    if rule == "R1":
        return plain + kern
    if rule == "R3":
        return plain + rnd(kern * 64) / 64
    if rule == "R4":
        return plain + rnd(kern * 100) / 100
    raise ValueError(rule)


x0 = pp[0][1]
for rule in ("R0", "R1", "R3", "R4"):
    pos = [0.0]
    for _cp, un, ke, _run in eng:
        pos.append(pos[-1] + advance(rule, un, ke))
    devs = [(pp[i][1] - x0) - pos[i] for i in range(len(pp))]
    bad = sum(1 for d in devs if abs(d) > 0.0105)
    print(f"{rule}: max |dev| {max(abs(d) for d in devs):.4f} pt, rms {math.sqrt(sum(d * d for d in devs) / len(devs)):.4f}, "
          f"characters off by more than 0.0105 pt: {bad}/{len(devs)}, final {devs[-1]:+.4f}")
    if rule == "R1":
        prev = 0.0
        for i, d in enumerate(devs):
            if abs(d - prev) > 0.011:
                before = pp[i - 1][0] if i else "----"
                print(f"    step {d - prev:+.3f} pt at character {i + 1} U+{pp[i][0]} (after U+{before}), plain {eng[i][1]} kerned {eng[i][2]}")
            prev = d
