import sys
sys.path.insert(0, sys.argv[1]); sys.path.insert(0, sys.argv[2])
from data import CLEAN, ERR
from data2 import CLEAN2
from kiwipiepy import Kiwi
import check
k = Kiwi()
ck = check.make_checker(None, "mps")
def typo(s):
    return [f"{s[t.start:t.end]}->{t.form}" for t in k.tokenize(s, typos="basic_with_continual") if t.typo_cost > 0]
fp = [(s, h) for s in CLEAN + CLEAN2 for h in [typo(s)] if h]
print("kiwi-typo clean", len(CLEAN + CLEAN2), "fp", len(fp), fp)
seen = {}
for b, g, kd in ERR:
    neo = check.correct_line(ck, b)[0] != b
    sp = k.space(b) != b
    ty = bool(typo(b))
    a = seen.setdefault(kd, {"n": 0, "neo": 0, "typo": 0, "neo|typo": 0, "none": []})
    a["n"] += 1; a["neo"] += neo; a["typo"] += ty; a["neo|typo"] += neo or ty
    if not (neo or ty or sp): a["none"].append(b)
print(seen)
