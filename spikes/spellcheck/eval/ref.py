"""Rust 이식과 비교할 파이썬 기준 출력(탐욕 디코딩).

ref.py <d.json> <모델 폴더> <입력.txt> <기준.txt>
"""
import json, sys, torch
from transformers import AutoModelForSeq2SeqLM, AutoTokenizer

data, model_dir, inp, out = sys.argv[1:]
d = json.load(open(data))
sentences = d["clean"] + [e[0] for e in d["err"]]
open(inp, "w").write("".join(s + "\n" for s in sentences))

tok = AutoTokenizer.from_pretrained(model_dir)
model = AutoModelForSeq2SeqLM.from_pretrained(model_dir, dtype=torch.float32).eval()
with torch.no_grad(), open(out, "w") as f:
    for s in sentences:
        ids = torch.tensor([tok.encode("문법 교정: " + s)])
        o = model.generate(ids, max_length=128, num_beams=1, do_sample=False)
        f.write(tok.decode(o[0], skip_special_tokens=True) + "\n")
