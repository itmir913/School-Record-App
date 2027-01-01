import json, sys, time, resource
sys.path.insert(0, sys.argv[2])
from data import CLEAN, ERR

which = sys.argv[1]
t0 = time.time()
flags = None
if which.startswith("kiwi"):
    from kiwipiepy import Kiwi
    if which == "kiwi-space":
        k = Kiwi()
        fix = lambda s: k.space(s)
    elif which == "kiwi-space-reset":
        k = Kiwi()
        fix = lambda s: k.space(s, reset_whitespace=True)
    else:  # 오타 탐지: typo_cost > 0 인 형태소를 표시
        k = Kiwi(typos="basic_with_continual")
        def fix(s):
            hit = [f"{s[t.start:t.end]}->{t.form}" for t in k.tokenize(s) if t.typo_cost > 0]
            return s + (" ## " + ", ".join(hit) if hit else "")
    fix("준비 운동")
else:
    sys.path.insert(0, sys.argv[3])
    import torch, check
    ck = check.make_checker(None, sys.argv[4])
    fix = lambda s: check.correct_line(ck, s)[0]
    fix("준비 운동")
load = time.time() - t0

times = []
def run(s):
    t = time.time()
    out = fix(s)
    times.append((time.time() - t) * 1000)
    return out

fp = [(s, o) for s in CLEAN for o in [run(s)] if o != s]
res = {}
for bad, gold, kind in ERR:
    o = run(bad)
    r = res.setdefault(kind, {"n": 0, "exact": 0, "missed": 0, "other": []})
    r["n"] += 1
    if o == gold:
        r["exact"] += 1
    elif o == bad:
        r["missed"] += 1
    else:
        r["other"].append((bad, o))
times.sort()
print(json.dumps({"which": which, "load_s": round(load, 1), "clean_n": len(CLEAN), "fp_n": len(fp), "fp": fp,
    "err": res, "median_ms": round(times[len(times)//2], 1), "max_ms": round(times[-1], 1),
    "peak_rss_mb": round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1e6)}, ensure_ascii=False, indent=1))
