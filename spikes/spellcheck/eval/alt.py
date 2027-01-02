import sys, json, time, glob, io, os
W, DL, which = sys.argv[1], sys.argv[2], sys.argv[3]
d = json.load(open(W + "/d.json"))
clean, err = d["clean"], d["err"]
norm = lambda s: s.strip().rstrip(".").strip()
size_mb = None

if which == "hunspell":
    from spylls.hunspell import Dictionary
    aff = glob.glob(DL + "/hun/**/ko.aff", recursive=True) or glob.glob(DL + "/hun/**/*.aff", recursive=True)
    dic = Dictionary.from_files(aff[0][:-4])
    import re
    def flags(s):
        return [w for w in re.findall(r"[가-힣ㄱ-ㅎ]+", s) if not dic.lookup(w)]
    fp = [f for f in map(flags, clean) if f]
    seen = {}
    for bad, gold, kind in err:
        a = seen.setdefault(kind, [0, 0]); a[0] += 1; a[1] += bool(flags(bad))
    print("hunspell clean", len(clean), "flagged", len(fp), fp[:12], "err [n, flagged]", seen)
    sys.exit()

if which == "patterns":
    pairs = []
    for line in open(DL + "/check_patterns.tsv", encoding="utf-8-sig"):
        p = line.rstrip("\n").split("\t")
        if len(p) >= 2: pairs.append(p)
    print("columns sample", pairs[:8], len(pairs))
    sys.exit()

import torch
torch.set_num_threads(8)
quant = which.endswith("-int8")
name = which.replace("-int8", "")
from transformers import AutoModelForSeq2SeqLM, PreTrainedTokenizerFast, AutoTokenizer, T5Tokenizer
path = DL + "/" + name
if name in ("circ", "soyo"):
    tok = PreTrainedTokenizerFast.from_pretrained(path)
elif name == "et5":
    tok = T5Tokenizer.from_pretrained(path)
else:
    tok = AutoTokenizer.from_pretrained(path)
model = AutoModelForSeq2SeqLM.from_pretrained(path, dtype=torch.float32).eval()
if quant:
    torch.backends.quantized.engine = "qnnpack"
    model = torch.ao.quantization.quantize_dynamic(model, {torch.nn.Linear}, dtype=torch.qint8)
    b = io.BytesIO(); torch.save(model.state_dict(), b); size_mb = round(b.tell() / 1e6)

@torch.no_grad()
def fix(s):
    prefix = {"et5": "맞춤법을 고쳐주세요: ", "kecco": "문법 교정: ", "keccoL": "문법 교정: "}.get(name, "")
    ids = tok.encode(prefix + s, add_special_tokens=name in ("et5", "kecco", "keccoL"))
    if name in ("circ", "soyo"):
        ids = [tok.bos_token_id] + ids + [tok.eos_token_id]
    kw = dict(max_length=128, num_beams=4, early_stopping=True)
    if name in ("circ", "soyo"):
        kw.update(eos_token_id=1, repetition_penalty=2.0)
    out = model.generate(torch.tensor([ids]), **kw)
    return tok.decode(out[0], skip_special_tokens=True)

t = time.time()
fp = [(s, o) for s in clean for o in [fix(s)] if norm(o) != norm(s)]
seen, wrong = {}, []
for bad, gold, kind in err:
    o = fix(bad)
    a = seen.setdefault(kind, [0, 0, 0])
    i = 0 if norm(o) == norm(gold) else 1 if norm(o) == norm(bad) else 2
    a[i] += 1
    if i == 2: wrong.append(o)
print(which, "size_mb", size_mb, "clean", len(clean), "changed", len(fp), "err exact/missed/other", seen,
      "avg_s", round((time.time() - t) / (len(clean) + len(err)), 2))
print("  fp:", [o for _, o in fp[:6]])
print("  wrong:", wrong[:6])
