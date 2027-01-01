import sys, json, time, difflib, os
W, DL, gguf = sys.argv[1], sys.argv[2], sys.argv[3]
sys.path.insert(0, DL)
from llama_cpp import Llama
import check
d = json.load(open(W + "/d.json"))
clean, err = d["clean"], d["err"]
norm = lambda s: s.strip().strip("\"'`").strip().rstrip(".").strip() if s.count("'") < 2 else s.strip().rstrip(".").strip()

llm = Llama(model_path=gguf, n_ctx=2048, n_gpu_layers=-1, verbose=False, seed=0)
ck = check.make_checker(None, "mps")

SYS = ("너는 한국어 맞춤법 검사기다. 입력 문장의 맞춤법, 띄어쓰기, 오타만 고친다. "
       "단어를 바꾸거나 문체를 다듬지 않는다. 고칠 것이 없으면 입력을 그대로 출력한다. 문장 하나만 출력한다.")
# 예시는 평가 문장과 겹치지 않게 둔다
SHOTS = [("오늘은 날씨가 참 좋타.", "오늘은 날씨가 참 좋다."),
         ("발표 자료를 꼼꼼히 준비함.", "발표 자료를 꼼꼼히 준비함."),
         ("그렇게 하면 안 되요.", "그렇게 하면 안 돼요."),
         ("동아리 활동에 열심히참여함.", "동아리 활동에 열심히 참여함.")]

def ask(s):
    msgs = []
    for i, (a, b) in enumerate(SHOTS):
        msgs += [{"role": "user", "content": (SYS + "\n\n" if i == 0 else "") + a}, {"role": "assistant", "content": b}]
    msgs.append({"role": "user", "content": s + (" /no_think" if "Qwen" in gguf else "")})
    r = llm.create_chat_completion(messages=msgs, temperature=0.0, max_tokens=160)
    o = r["choices"][0]["message"]["content"].split("</think>")[-1].strip()
    return o.split("\n")[0].strip() if o else s

def guard(src, out):
    # 글자 변화(공백 제외)가 작은 결과만 받는다
    a, b = src.replace(" ", ""), out.replace(" ", "")
    ch = sum(max(i2 - i1, j2 - j1) for t, i1, i2, j1, j2 in difflib.SequenceMatcher(None, a, b, autojunk=False).get_opcodes() if t != "equal")
    return out if ch <= 3 and abs(len(a) - len(b)) <= 2 else src

neo = lambda s: check.correct_line(ck, s)[0]
cache = {}
def c(s):
    if s not in cache:
        cache[s] = ask(s)
    return cache[s]
ask("준비 운동")
modes = {"llm": c, "llm+guard": lambda s: guard(s, c(s)),
         "neo->llm+guard": lambda s: (lambda n: guard(n, c(n)))(neo(s))}
for name, f in modes.items():
    t = time.time()
    fp = [o for s in clean for o in [f(s)] if norm(o) != norm(s)]
    seen = {}
    for bad, gold, kind in err:
        o = f(bad)
        a = seen.setdefault(kind, [0, 0, 0])
        a[0 if norm(o) == norm(gold) else 1 if norm(o) == norm(bad) else 2] += 1
    print(os.path.basename(gguf), name, "size_mb", round(os.path.getsize(gguf) / 1e6), "clean", len(clean), "changed", len(fp),
          "err exact/missed/other", seen, "sec", round(time.time() - t, 1), flush=True)
    print("  fp:", fp[:4], flush=True)
