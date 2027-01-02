
import sys, runpy
sys.path.insert(0, sys.argv[1]); sys.path.insert(0, sys.argv[2])
from data import CLEAN, ERR
from data2 import CLEAN2; CLEAN = CLEAN2
from kiwipiepy import Kiwi
import check, difflib, time
k = Kiwi()
def flt(s):
    # 명사+명사 사이에 공백만 넣는 제안은 버린다
    out = k.space(s)
    toks = k.tokenize(s)
    sm = difflib.SequenceMatcher(None, s, out, autojunk=False)
    r = []
    for tag,i1,i2,j1,j2 in sm.get_opcodes():
        if tag == "insert" and out[j1:j2] == " ":
            l = [t for t in toks if t.end == i1]; n = [t for t in toks if t.start == i1]
            if l and n and l[-1].tag.startswith("NN") and n[0].tag.startswith("NN"): continue
            if not l and not n: continue  # 사전 합성어 내부
        r.append(out[j1:j2])
    return "".join(r)
ck = check.make_checker(None, sys.argv[3])
neo = lambda s: check.correct_line(ck, s)[0]
neo("준비 운동")
for name, f in [("kiwi", k.space), ("kiwi-filter", flt), ("neo", neo)]:
    t = time.time()
    fp = [o for s in CLEAN for o in [f(s)] if o != s]
    ex = {}
    for b, g, kd in ERR:
        o = f(b)
        a = ex.setdefault(kd, [0, 0, 0]); a[0 if o == g else 1 if o == b else 2] += 1
    n = len(CLEAN) + len(ERR)
    print(name, "clean", len(CLEAN), "fp", len(fp), "exact/missed/other", ex, "avg_ms", round((time.time()-t)*1000/n, 1))
    if name != "kiwi": print("  ", fp)

