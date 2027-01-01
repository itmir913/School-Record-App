"""check.py의 규칙 상수를 Rust 파일로 만든다 (Apache-2.0, 저작권 Daniel-Heo). 손으로 옮기다 틀리지 않게 한다.

python -I gen_constants.py <spikes/spellcheck>
"""
import pathlib, sys

spike = pathlib.Path(sys.argv[1]).resolve()
sys.path.insert(0, str(spike / "local"))
import check


def s(x):
    return '"' + x.replace("\\", "\\\\").replace('"', '\\"').replace("\t", "\\t").replace("\n", "\\n") + '"'


def strs(name, xs):
    return f"pub const {name}: &[&str] = &[{', '.join(map(s, xs))}];\n"


out = "// eval/gen_constants.py가 check.py에서 만든 파일이다. 직접 고치지 않는다.\n"
for name in ("R1_RIGHT", "R2_RIGHT", "R2_LEFT", "R5_END", "R5_IN", "R6_PREV"):
    out += f"pub const {name}: &str = {s(''.join(sorted(getattr(check, name))))};\n"
for name in ("R3_L", "R4_W", "R5_MIN", "SUB_M", "SUB_K"):
    out += f"pub const {name}: usize = {getattr(check, name)};\n"
for name in ("R3_LR", "R3_LR2"):
    out += f"pub const {name}: (usize, usize) = {tuple(getattr(check, name))};\n"
for name in ("SUB_S", "SUB_S0", "SUB_P", "SUB_GATE_T"):
    out += f"pub const {name}: f64 = {float(getattr(check, name))!r};\n"
out += strs("ABBR2", check.ABBR2) + strs("JOSA", sorted(check.JOSA))
out += "pub const ALLOW: &[(&str, &str, &str)] = &[\n"
out += "".join(f"    ({s(a)}, {s(b)}, {s(c)}),\n" for a, b, c in sorted(check.ALLOW)) + "];\n"
def pairs(name, xs):
    return f"pub const {name}: &[(&str, &str)] = &[\n" + "".join(f"    ({s(a)}, {s(b)}),\n" for a, b in xs) + "];\n"


out += f"pub const B_ROWS: &[usize] = &{list(check.B_ROWS)};\n"
out += pairs("BLOCK", check.BLOCK) + pairs("REV7", sorted(check.REV7))
out += f"pub const JAMO_TABLE: &str = {s(check.JAMO_TABLE)};\n"
out += f"pub const SPACE_PAIR: (&str, &str) = ({s(check.SPACE_PAIR[0])}, {s(check.SPACE_PAIR[1])});\n"
out += f"pub const SPACE_LABEL: &str = {s(check.SPACE_LABEL)};\n"
out += f"pub const M1B_SP: f64 = {float(check.M1B_SP)!r};\npub const M1B_AVG_L: f64 = {float(check.M1B_AVG_L)!r};\n"
out += f"pub const FEAT_PUNCT: &str = {s(''.join(sorted(check.FEAT_PUNCT)))};\n"
(spike / "src/constants.rs").write_text(out)
