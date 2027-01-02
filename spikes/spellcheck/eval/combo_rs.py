"""neospike(파이썬) + kecco(Rust, 탐욕, Q8)의 조합 품질과 neospike의 CPU 시간.

python -I combo_rs.py <spikes/spellcheck> <작업 폴더>
"""
import difflib, json, pathlib, subprocess, sys, time

spike, work = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
sys.path.insert(0, str(spike / "local"))
import torch, check

d = json.load(open(spike / "local/d.json"))
clean, err = d["clean"], d["err"]
sents = clean + [e[0] for e in err]


def kecco(lines, tag):
    src, out = work / f"{tag}-in.txt", work / f"{tag}-out.txt"
    src.write_text("".join(s + "\n" for s in lines))
    subprocess.run([spike / "target/release/spellcheck-spike", "run", spike / "local/kecco",
                    spike / "local/kecco-q8.gguf", src, out], check=True, capture_output=True)
    return out.read_text().splitlines()


def guard(src, out):
    a, b = src.replace(" ", ""), out.replace(" ", "")
    ops = difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes()
    changed = sum(max(i2 - i1, j2 - j1) for t, i1, i2, j1, j2 in ops if t != "equal")
    return out if changed <= 3 and abs(len(a) - len(b)) <= 2 else src


def score(name, outs):
    norm = lambda s: s.strip().rstrip(".").strip()
    got = dict(zip(sents, outs))
    changed = sum(norm(got[s]) != norm(s) for s in clean)
    kinds = {}
    for bad, gold, kind in err:
        a = kinds.setdefault(kind, [0, 0, 0])
        a[0 if norm(got[bad]) == norm(gold) else 1 if norm(got[bad]) == norm(bad) else 2] += 1
    print(f"{name}: clean changed {changed}/{len(clean)} | exact/missed/other {kinds}", flush=True)


ck = check.make_checker(None, "cpu")


def q8(t):
    # Q8_0 흉내: 32개씩 묶어 가장 큰 값이 127이 되게 반올림
    b = t.reshape(*t.shape[:-1], -1, 32)
    scale = b.abs().amax(-1, keepdim=True).clamp_min(1e-12) / 127
    return ((b / scale).round() * scale).reshape(t.shape)


def q8_linear(layer):
    weight = q8(layer.weight.data.float())
    bias = layer.bias
    layer.forward = lambda x: torch.nn.functional.linear(q8(x.float()), weight, bias)


if "--q8" in sys.argv:
    for block in ck.sc.model.blocks:
        for layer in (block.attn.qkv, block.attn.gate, block.attn.out, block.ffn):
            if layer is block.ffn:
                w = q8(block.ffn.up.weight.data.float())
                block.ffn.up.weight.data = w.to(block.ffn.up.weight.dtype)
            else:
                q8_linear(layer)
check.correct_line(ck, "준비 운동")
neo = [check.correct_line(ck, s)[0] for s in sents]
score("neospike", neo)
score("kecco(guard)", [guard(s, o) for s, o in zip(sents, kecco(sents, "kec"))])
score("neospike->kecco(guard)", [guard(n, o) for n, o in zip(neo, kecco(neo, "combo"))])

if "--q8" in sys.argv:
    sys.exit()

# 500자: 문장별로 따로 교정하는 시간
n, record = 0, []
for s in (spike / "local/in.txt").read_text().splitlines():
    record.append(s)
    n += len(s) + 1
    if n >= 500:
        break
for threads in (torch.get_num_threads(), 2):
    torch.set_num_threads(threads)
    started = time.time()
    for s in record:
        check.correct_line(ck, s + " ")
    print(f"neospike cpu threads={threads} chars={n} total_s={time.time() - started:.2f}", flush=True)
