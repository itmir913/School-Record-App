import sys, json, time
W, gguf = sys.argv[1], sys.argv[2]
from llama_cpp import Llama
d = json.load(open(W + "/d.json"))
SYS = "너는 한국어 맞춤법 검사기다. 입력 문장의 맞춤법, 띄어쓰기, 오타만 고친다. 문장 하나만 출력한다."
for layers, label in ((0, "cpu4"),):
    llm = Llama(model_path=gguf, n_ctx=2048, n_gpu_layers=layers, n_threads=4, n_threads_batch=4, offload_kqv=False, op_offload=False, verbose=False)
    ts = []
    for s in d["clean"][:10]:
        t = time.time()
        llm.create_chat_completion(messages=[{"role": "user", "content": SYS + "\n\n" + s}], temperature=0, max_tokens=80)
        ts.append(time.time() - t)
    ts.sort()
    print(label, "median_s", round(ts[5], 2), "max_s", round(ts[-1], 2))
import resource
print("peak_rss_mb", round(resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / 1e6))
