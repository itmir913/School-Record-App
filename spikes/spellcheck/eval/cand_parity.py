"""후보 생성이 파이썬과 같은지 본다.

python -I cand_parity.py <spikes/spellcheck> <작업 폴더>
"""
import json, pathlib, subprocess, sys

spike, work = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
sys.path.insert(0, str(spike / "local"))
import check

d = json.load(open(spike / "local/d.json"))
sents = d["clean"] + [x for e in d["err"] for x in e[:2]]
sents += ["", " ", "가", "먹어 보다  좋은 글.", "껄 그랬다 십시요 어플리케이션 😀 abc", " ".join(sents[:6])]
(work / "cand-in.txt").write_text("".join(s + "\n" for s in sents))
subprocess.run([spike / "target/release/spellcheck-spike", "cands", spike / "local/check_patterns.tsv",
                work / "cand-in.txt", work / "cand-out.jsonl"], check=True)
gen = check.CandGen()
got = [json.loads(l) for l in (work / "cand-out.jsonl").read_text().splitlines()]
bad = total = 0
for s, g in zip(sents, got, strict=True):
    want = [[t, label, gen.chan.get(t)] for t, label in gen(s)]
    # chan은 gen(s)를 부른 뒤에 채워진다
    want = [[t, label, gen.chan.get(t)] for t, label, _ in want]
    total += len(want)
    if want != g:
        bad += 1
        print("DIFF", repr(s), len(want), len(g), next((x for x in zip(want, g) if x[0] != x[1]), None))
print(f"sentences {len(sents)} candidates {total} different {bad}")
