import sys, json, difflib, time
W, DL = sys.argv[1], sys.argv[2]
sys.path.insert(0, DL)
import torch, check
from transformers import AutoModelForSeq2SeqLM, AutoTokenizer
torch.set_num_threads(8)
d = json.load(open(W + "/d.json"))
clean, err = d["clean"], d["err"]
norm = lambda s: s.strip().rstrip(".").strip()
ck = check.make_checker(None, "mps")
neo = lambda s: check.correct_line(ck, s)[0]

def guard(src, out):
    a, b = src.replace(" ", ""), out.replace(" ", "")
    ch = sum(max(i2 - i1, j2 - j1) for t, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes() if t != "equal")
    return out if ch <= 3 and abs(len(a) - len(b)) <= 2 else src

for name in ("kecco", "keccoL"):
    tok = AutoTokenizer.from_pretrained(DL + "/" + name)
    model = AutoModelForSeq2SeqLM.from_pretrained(DL + "/" + name, dtype=torch.float32).eval()
    torch.backends.quantized.engine = "qnnpack"
    model = torch.ao.quantization.quantize_dynamic(model, {torch.nn.Linear}, dtype=torch.qint8)
    cache = {}
    def kc(s):
        if s not in cache:
            with torch.no_grad():
                out = model.generate(torch.tensor([tok.encode("문법 교정: " + s)]), max_length=128, num_beams=4, early_stopping=True)
            cache[s] = tok.decode(out[0], skip_special_tokens=True)
        return cache[s]
    modes = {
        "guard": lambda s: guard(s, kc(s)),
        "neo->guard": lambda s: (lambda n: guard(n, kc(n)))(neo(s)),
    }
    for mode, f in modes.items():
        fp = [o for s in clean for o in [f(s)] if norm(o) != norm(s)]
        seen = {}
        for bad, gold, kind in err:
            o = f(bad)
            a = seen.setdefault(kind, [0, 0, 0])
            a[0 if norm(o) == norm(gold) else 1 if norm(o) == norm(bad) else 2] += 1
        print(name + "-int8", mode, "clean changed", len(fp), "err exact/missed/other", seen, flush=True)
    # 두 모델이 각각 따로 표시했을 때 (제안 방식)
    flagged_clean = sum(1 for s in clean if norm(neo(s)) != norm(s) or norm(guard(s, kc(s))) != norm(s))
    either = {}
    for bad, gold, kind in err:
        a = either.setdefault(kind, [0, 0]); a[1] += 1
        a[0] += norm(gold) in (norm(neo(bad)), norm(guard(bad, kc(bad))))
    print(name + "-int8", "neo|kecco union: clean flagged", flagged_clean, "err [correct suggestion exists, n]", either, flush=True)
