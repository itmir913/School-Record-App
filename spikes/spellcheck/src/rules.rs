//! 후보 거르기와 자모 후보 (원본 check.py, Apache-2.0, 저작권 Daniel-Heo).
//! 위치는 파이썬처럼 글자 단위다.

use crate::constants::*;

const PUNCT: &str = ".,?!\"'()[]…·:;~";
const EOMI_CHARS: &str = "게걸께껄";
const EOMI_NEXT_BLOCK: &[&str] = &["없", "있", "많"];
const EOMI_NEXT_OK: &[&str] = &["그랬", "그럴", "그래"];
const CHO: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
const JUNG: &str = "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ";
const JONG: &str = " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";

/// 편집: 원문 [start, end)를 text로
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Pattern,
    Split,
    Join,
}

impl Kind {
    pub fn of(label: &str) -> Self {
        if label.starts_with("패턴") {
            Self::Pattern
        } else if label.ends_with("띄우기") {
            Self::Split
        } else {
            Self::Join
        }
    }
}

fn is_syllable(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

fn text(s: &[char]) -> String {
    s.iter().collect()
}

/// a → b의 바뀐 구간
pub fn span(a: &[char], b: &[char]) -> Edit {
    let short = a.len().min(b.len());
    let head = (0..short).take_while(|&i| a[i] == b[i]).count();
    let tail = (0..short - head).take_while(|&i| a[a.len() - 1 - i] == b[b.len() - 1 - i]).count();
    Edit { start: head, end: a.len() - tail, text: text(&b[head..b.len() - tail]) }
}

pub fn apply(s: &[char], edits: &[Edit]) -> String {
    let mut sorted: Vec<&Edit> = edits.iter().collect();
    sorted.sort_by_key(|e| std::cmp::Reverse((e.start, e.end)));
    let mut out = s.to_vec();
    for e in sorted {
        let end = e.end.min(out.len());
        out.splice(e.start.min(end)..end, e.text.chars());
    }
    text(&out)
}

pub fn overlap(e: &Edit, f: &Edit) -> bool {
    let (a, b, c, d) = (e.start, e.end, f.start, f.end);
    (a == b && b == c && c == d) || (a < d && c < b) || (a == b && c < a && a < d) || (c == d && a < c && c < b)
}

/// ' '만 경계, 끝 구두점은 뺀 어절
fn word_span(s: &[char], i: usize) -> (usize, usize) {
    let a = s[..i.min(s.len())].iter().rposition(|&c| c == ' ').map_or(0, |p| p + 1);
    let mut b = (i..s.len()).find(|&j| s[j] == ' ').unwrap_or(s.len());
    while b > a && PUNCT.contains(s[b - 1]) {
        b -= 1;
    }
    (a, b)
}

/// R1~R4: 1음절 조사형 띄우기, 의존 형태소 띄우기, 긴 어절 붙이기, 2번째 pass의 먼 편집
pub fn prune_r14(s: &[char], e: &Edit, kind: Kind, pass: usize, region: Option<(usize, usize)>) -> bool {
    let i = e.start;
    match kind {
        Kind::Split => {
            let (a, b) = word_span(s, i);
            let right = &s[i.min(b)..b];
            let left = &s[a.min(i)..i];
            if b == i + 1 && R1_RIGHT.contains(right[0]) {
                return true;
            }
            if right.first().is_some_and(|&c| R2_RIGHT.contains(c)) || left.last().is_some_and(|&c| R2_LEFT.contains(c)) {
                return true;
            }
        }
        Kind::Join => {
            let a = s[..i].iter().rposition(|&c| c == ' ').map_or(0, |p| p + 1);
            let b = (i + 1..s.len()).find(|&j| s[j] == ' ').unwrap_or(s.len());
            let (left, right) = (i - a, b.saturating_sub(i + 1));
            if left >= R3_L || (left >= R3_LR.0 && right >= R3_LR.1) || (left >= R3_LR2.0 && right >= R3_LR2.1) {
                return true;
            }
        }
        Kind::Pattern => {}
    }
    let Some(region) = region else { return false };
    if pass == 0 || kind == Kind::Pattern {
        return false;
    }
    let (a, mut b) = word_span(s, if kind == Kind::Split { i } else { i.saturating_sub(1) });
    if kind == Kind::Join {
        b = b.max(word_span(s, e.end.min(s.len() - 1)).1);
    }
    !(a <= region.1 + R4_W && b + R4_W >= region.0)
}

/// R5: '개' + 서술어(개좋다) 띄우기 빼기. i는 띄우는 자리
pub fn prune_r5(s: &[char], i: usize, word_start: usize) -> bool {
    if i == 0 || s[i - 1] != '개' || (i - 1 > word_start && is_syllable(s[i - 2])) {
        return false;
    }
    let end = (i..s.len()).find(|&j| !is_syllable(s[j])).unwrap_or(s.len());
    end - i >= R5_MIN && (R5_END.contains(s[end - 1]) || s[i..end].iter().any(|&c| R5_IN.contains(c)))
}

/// R6: 어절 끝 '이네'의 '네' 앞 띄우기 빼기
pub fn prune_r6(s: &[char], i: usize, a: usize, b: usize) -> bool {
    s[i] == '네' && i + 1 == b && i >= a + 2 && R6_PREV.contains(s[i - 1])
}

/// 줄임말(한미 등) + 조사 어절 안의 띄우기
pub fn hit_abbr2(s: &[char], i: usize) -> bool {
    let (a, b) = word_span(s, i);
    let word = text(&s[a..b.max(a)]);
    let mut best: &str = "";
    for x in ABBR2 {
        if x.chars().count() > best.chars().count() && word.starts_with(x) {
            best = x;
        }
    }
    if best.is_empty() || i >= a + best.chars().count() {
        return false;
    }
    let rest = &word[best.len()..];
    let josa = |x: &str| JOSA.contains(&x);
    rest.is_empty() || josa(rest) || rest.char_indices().skip(1).any(|(k, _)| josa(&rest[..k]) && josa(&rest[k..]))
}

/// 받침 ㄹ 뒤 '게·걸·께·껄' 띄우기
pub fn hit_eomi(s: &[char], i: usize) -> bool {
    if i < 1 || !EOMI_CHARS.contains(s[i]) || !is_syllable(s[i - 1]) || (s[i - 1] as u32 - '가' as u32) % 28 != 8 {
        return false;
    }
    let b = word_span(s, i).1;
    let rest = text(&s[(i + 1).min(b)..b]);
    if !rest.is_empty() && rest != "요" {
        return false;
    }
    if b < s.len() && s[b] != ' ' {
        return true;
    }
    let Some(k) = (b..s.len()).find(|&k| s[k] != ' ') else { return true };
    let next = text(&s[k..]);
    let starts = |list: &[&str]| list.iter().any(|x| next.starts_with(x));
    if rest == "요" { !starts(EOMI_NEXT_BLOCK) } else { starts(EOMI_NEXT_OK) }
}

fn jamo(c: char) -> [u32; 3] {
    let x = c as u32 - '가' as u32;
    [x / 588, x % 588 / 28, x % 28]
}

/// 한 자리만 다른 두 음절이 허용 목록에 있는가
fn allowed(a: char, b: char) -> bool {
    let (x, y) = (jamo(a), jamo(b));
    let Some(k) = (0..3).find(|&k| x[k] != y[k]) else { return false };
    let table = [CHO, JUNG, JONG][k];
    let name = |v: u32| match table.chars().nth(v as usize) {
        Some(' ') | None => "∅".to_owned(),
        Some(c) => c.to_string(),
    };
    let (slot, from, to) = (["초", "중", "종"][k], name(x[k]), name(y[k]));
    ALLOW.iter().any(|&(s, f, t)| s == slot && f == from && t == to)
}

/// 자모 하나를 바꾼 음절 중 허용되는 것 (초성 → 중성 → 종성 순)
pub fn variants(c: char) -> Vec<char> {
    let [cho, jung, jong] = jamo(c);
    let make = |a: u32, b: u32, d: u32| char::from_u32('가' as u32 + a * 588 + b * 28 + d);
    (0..19)
        .filter(|&v| v != cho)
        .filter_map(|v| make(v, jung, jong))
        .chain((0..21).filter(|&v| v != jung).filter_map(|v| make(cho, v, jong)))
        .chain((0..28).filter(|&v| v != jong).filter_map(|v| make(cho, jung, v)))
        .filter(|&v| allowed(c, v))
        .collect()
}

/// 원문 log2 확률(바이트 × 256)로 놀라운 음절을 골라 자모 변형 후보를 만든다
pub fn jamo_edits(s: &str, context: &str, existing: &[Edit], log_probs: &[f32]) -> Vec<Edit> {
    let full: Vec<u8> = context.bytes().chain(s.bytes()).collect();
    let nll: Vec<f64> = full.iter().enumerate().map(|(k, &b)| -f64::from(log_probs[k * 256 + b as usize])).collect();
    let mut offset = context.len();
    let mut spots = Vec::new();
    for (i, c) in s.chars().enumerate() {
        let m = c.len_utf8();
        if is_syllable(c) && (i > 0 || context.is_empty()) {
            let surprise: f64 = nll[offset..offset + m].iter().sum();
            if surprise >= if i > 0 { SUB_S } else { SUB_S0 } {
                spots.push((surprise, i, offset, c));
            }
        }
        offset += m;
    }
    spots.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
    let mut out = Vec::new();
    for &(surprise, i, o, c) in spots.iter().take(SUB_M) {
        let mut buffer = [0; 4];
        let original = c.encode_utf8(&mut buffer).as_bytes();
        let mut scored: Vec<(f64, char, f64)> = variants(c)
            .into_iter()
            .map(|v| {
                let mut vb = [0; 4];
                let vb = v.encode_utf8(&mut vb).as_bytes();
                // 서로 다른 음절이므로 다른 바이트가 반드시 있다
                let d = original.iter().zip(vb).take_while(|(a, b)| a == b).count();
                let first = -f64::from(log_probs[(o + d) * 256 + vb[d] as usize]);
                (first, v, surprise - (nll[o..o + d].iter().sum::<f64>() + first))
            })
            .collect();
        scored.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.total_cmp(&b.2)));
        let fresh = scored.iter().filter(|(_, v, gain)| {
            let seen = existing.iter().any(|e| e.start == i && e.end == i + 1 && e.text == v.to_string());
            !seen && *gain >= SUB_GATE_T
        });
        out.extend(fresh.take(SUB_K).map(|&(_, v, _)| Edit { start: i, end: i + 1, text: v.to_string() }));
    }
    out
}
