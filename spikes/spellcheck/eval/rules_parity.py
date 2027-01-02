"""거르기 규칙과 자모 변형이 파이썬과 같은지 본다.

python -I rules_parity.py <spikes/spellcheck> <작업 폴더>
"""
import json, pathlib, subprocess, sys

spike, work = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
sys.path.insert(0, str(spike / "local"))
import check

d = json.load(open(spike / "local/d.json"))
sents = d["clean"] + [x for e in d["err"] for x in e[:2]]
sents += ["먹을 게요 없어 갈 걸 그랬어 할게 개좋다 웃기네 멋지네 한미는 남북정상회담을 하였다.", "갈게요. 할걸", "미중러의 북미가"]
(work / "rules-in.txt").write_text("".join(s + "\n" for s in sents))
subprocess.run([spike / "target/release/spellcheck-spike", "rules", spike / "local/check_patterns.tsv",
                work / "rules-in.txt", work / "rules-out.jsonl"], check=True)
got = [json.loads(l) for l in (work / "rules-out.jsonl").read_text().splitlines()]

gen = check.CandGen()
bad = total = 0
for s, g in zip(sents, got, strict=True):
    rows = []
    for t, label in gen(s):
        i1, i2, rep = check.span(s, t)
        e = (i1, i2, rep, 0.0, label)
        region = (len(s) // 2, len(s) // 2 + 1)
        a, b = check._wordspan(s, i1)
        split = check._kind(e) == "띄우기"
        rows.append([i1, i2, rep,
                     check._prune_r14(s, e, 0, None), check._prune_r14(s, e, 1, region),
                     split and check._prune_r5(s, i1, a), split and check._prune_r6(s, i1, a, b),
                     split and check._hit_abbr2(s, i1), split and check._hit_eomi(s, i1),
                     check.apply(s, [e])])
    want = {"rows": rows, "variants": "".join(v for ch in s if check.is_syl(ch) for v in check._variants(ch))}
    total += len(rows)
    if want != g:
        bad += 1
        print("DIFF", s, next((x for x in zip(want["rows"], g["rows"]) if x[0] != x[1]), "variants"))
print(f"sentences {len(sents)} edits {total} different {bad}")
