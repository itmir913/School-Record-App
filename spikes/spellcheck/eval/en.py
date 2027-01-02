"""한국어 모델(neospike, kecco)이 영어·혼합 문장을 바꾸는지 본다."""
import re, subprocess, sys
spike, scratch = sys.argv[1], sys.argv[2]
sys.path.insert(0, scratch + "/dl")
import check

src = open(spike + "/english/src/main.rs").read()
clean = re.findall(r'^    "(.*)",$', src.split("const CLEAN")[1].split("const ERR")[0], re.M)
err = re.findall(r'^    \("(.*?)", "', src, re.M)
sents = clean + err
open(scratch + "/work/en-in.txt", "w").write("".join(s + "\n" for s in sents))
subprocess.run([spike + "/target/release/spellcheck-spike", "run", spike + "/local/kecco", spike + "/local/kecco-q8.gguf",
                scratch + "/work/en-in.txt", scratch + "/work/en-out.txt"], check=True, capture_output=True)
kecco = open(scratch + "/work/en-out.txt").read().splitlines()
ck = check.make_checker(None, "mps")
neo = [check.correct_line(ck, s)[0] for s in sents]
for name, out in (("neospike", neo), ("kecco", kecco)):
    ch = [(s, o) for s, o in zip(sents, out) if s.rstrip(".") != o.rstrip(".")]
    print(name, "clean changed", sum(s in clean for s, _ in ch), "/", len(clean), "| err changed", sum(s not in clean for s, _ in ch), "/", len(err))
    for s, o in ch[:4]:
        print("   ", s, "=>", o[:90])
