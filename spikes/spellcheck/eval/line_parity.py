"""디코더까지의 최종 교정문이 파이썬 correct_line과 같은지 본다.

python -I line_parity.py <spikes/spellcheck> <작업 폴더>
"""
import json, os, pathlib, subprocess, sys, time

# 원본 디코더와 같은 설정으로 비교한다
os.environ.update(NEO_LOCAL_MIN="200", NEO_LOCAL_RIGHT="32")

spike, work = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
sys.path.insert(0, str(spike / "local"))
import check

d = json.load(open(spike / "local/d.json"))
clean, err = d["clean"], d["err"]
sents = clean + [e[0] for e in err]
long = " ".join(e[0].rstrip(".") + " 그리고" for e in err[:8])          # 200바이트를 넘는 한 문장 (국소 채점)
longer = " ".join(e[0] for e in err)                                     # 512바이트 자르기
sents += [long, longer, "  그렇게 하는거 안 됀다고 했다.  ", "", "먹어 보다 3.5점을 받았다... 정말 좋았다!"]
(work / "line-in.txt").write_text("".join(s + "\n" for s in sents))

started = time.time()
run = subprocess.run([spike / "target/release/spellcheck-spike", "check", spike / "local/neospike-ko-gec-f16.safetensors",
                      spike / "local/check_patterns.tsv", work / "line-in.txt", work / "line-out.txt"],
                     check=True, capture_output=True, text=True)
rust_s = time.time() - started
got = (work / "line-out.txt").read_text().split("\n")[:-1]
ck = check.make_checker(None, "cpu")
started = time.time()
want = [check.correct_line(ck, s)[0] for s in sents]
print(run.stdout.strip())
bad = [(s, w, g) for s, w, g in zip(sents, want, got, strict=True) if w != g]
for s, w, g in bad[:12]:
    print("DIFF\n  in  ", s[:120], "\n  py  ", w[:120], "\n  rust", g[:120])
print(f"lines {len(sents)} different {len(bad)} | rust_s {rust_s:.1f} python_s {time.time() - started:.1f}")
