"""neospike 순전파의 기준값과, 교정 한 번에 순전파가 처리하는 바이트 수.

python -I neo_ref.py <spikes/spellcheck> <작업 폴더>
"""
import pathlib, sys

spike, work = pathlib.Path(sys.argv[1]).resolve(), pathlib.Path(sys.argv[2]).resolve()
sys.path.insert(0, str(spike / "local"))
import numpy as np
import torch, check

ck = check.make_checker(None, "cpu")
model = ck.sc.model
lines = (spike / "local/in.txt").read_text().splitlines()

with torch.no_grad(), open(work / "neo-ref.bin", "wb") as out:
    for s in lines:
        ids = torch.tensor([[10] + list(s.encode())])
        out.write(model(ids)[0][0].float().numpy().astype("<f4").tobytes())

n, record = 0, []
for s in lines:
    record.append(s)
    n += len(s) + 1
    if n >= 500:
        break
shapes = []
seen, new = set(), []
def hook(m, a):
    shapes.append(tuple(a[0].shape))
    added = 0
    for row in a[0].tolist():
        while row and row[-1] == 0:
            row.pop()
        for i in range(1, len(row) + 1):
            key = tuple(row[:i])
            if key not in seen:
                seen.add(key)
                added += 1
    new.append(added)
model.register_forward_pre_hook(hook)
for s in record:
    check.correct_line(ck, s + "  ")
print(f"chars={n} calls={len(shapes)} positions={sum(b * t for b, t in shapes)} rows={sum(b for b, _ in shapes)} unique_prefix_positions={sum(new)}")
