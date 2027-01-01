//! 후보 생성 (원본 check.py의 CandGen, Apache-2.0, 저작권 Daniel-Heo).
//! 위치는 모두 파이썬처럼 글자 단위다.

use anyhow::{Context, Result};
use std::collections::HashMap;

// 원본의 PAT_DROP / PAT_REPL: 패턴표 줄 번호(머리글 = 1)
const DROP: [usize; 8] = [1760, 2336, 2446, 5040, 151, 4218, 189, 5018];
const REPLACE: [(usize, &str, &str); 4] =
    [(288, "어플리케이션", "애플리케이션"), (700, "껄", "걸"), (2434, "껄 ", "걸 "), (3801, "십시요", "십시오")];
const PUNCT: &str = ".,?!\"'()[]…·:;~";
const AUX_VOWELS: [u32; 7] = [0, 1, 4, 6, 9, 10, 14];
const AUX_HEADS: &[&str] = &[
    "주", "줘", "준", "줄", "줍", "줬", "보", "봐", "본", "볼", "봅", "봤", "버리", "버려", "버린", "버릴", "버렸",
    "내", "낸", "낼", "냅", "냈", "가", "간", "갈", "갑", "갔", "오", "온", "올", "옵", "왔", "와", "놓", "놔", "놨",
    "두", "둔", "둘", "둡", "뒀", "대", "댄", "댈", "댔", "있", "계", "드리", "드려", "드린", "드릴", "드렸",
    "나가", "나간", "나갈", "나갑", "나갔", "나와", "나온", "나올", "나옵", "나왔",
];

fn is_syllable(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// '-아/-어' + 보조 용언: 붙여도 띄어도 맞으므로 후보를 만들지 않는다
fn aux_boundary(left: char, right: &[char]) -> bool {
    if !is_syllable(left) {
        return false;
    }
    let code = left as u32 - '가' as u32;
    code % 28 == 0
        && AUX_VOWELS.contains(&(code / 28 % 21))
        && AUX_HEADS.iter().any(|head| head.chars().enumerate().all(|(i, c)| right.get(i) == Some(&c)))
}

/// 어절에서 끝 구두점을 뺀 범위
fn words(s: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut a = 0;
    while a < s.len() {
        if s[a].is_whitespace() {
            a += 1;
            continue;
        }
        let end = (a..s.len()).find(|&i| s[i].is_whitespace()).unwrap_or(s.len());
        let mut b = end;
        while b > a && PUNCT.contains(s[b - 1]) {
            b -= 1;
        }
        if b > a {
            out.push((a, b));
        }
        a = end;
    }
    out
}

/// 후보 문장, 표시, 패턴의 log2 P(A|B). 넣은 순서를 지킨다.
#[derive(Default)]
pub struct Candidates {
    pub items: Vec<(String, String, Option<f64>)>,
    index: HashMap<String, usize>,
}

impl Candidates {
    fn add(&mut self, text: String, label: impl FnOnce() -> String) -> usize {
        if let Some(&i) = self.index.get(&text) {
            return i;
        }
        self.index.insert(text.clone(), self.items.len());
        self.items.push((text, label(), None));
        self.items.len() - 1
    }
}

pub struct CandidateGenerator {
    /// 원본 줄 번호 → (틀린, 바른): 되돌림 표를 만든다
    pub rows: HashMap<usize, (String, String)>,
    patterns: Vec<(String, String, f64)>,
}

impl CandidateGenerator {
    pub fn load(path: &std::path::Path) -> Result<Self> {
        let table = std::fs::read_to_string(path)?;
        let symbols = |s: &str| -> String {
            s.chars().filter(|&c| is_syllable(c) || c.is_ascii_alphanumeric()).collect()
        };
        let mut patterns = Vec::new();
        let mut rows = HashMap::new();
        for (row, line) in table.trim_start_matches('\u{feff}').lines().enumerate().skip(1).map(|(i, l)| (i + 1, l)) {
            if DROP.contains(&row) {
                continue;
            }
            let cells: Vec<&str> = line.split('\t').collect();
            let [a, b, _, lp, _] = cells[..] else { anyhow::bail!("패턴표 {row}번째 줄의 칸 수가 다르다") };
            let (a, b) = REPLACE.iter().find(|r| r.0 == row).map_or((a, b), |r| (r.1, r.2));
            rows.insert(row, (a.to_owned(), b.to_owned()));
            if symbols(a) != symbols(b) {
                let lp = lp.trim().parse().with_context(|| format!("패턴표 {row}번째 줄의 값"))?;
                patterns.push((a.to_owned(), b.to_owned(), lp));
            }
        }
        Ok(Self { rows, patterns })
    }

    pub fn generate(&self, s: &str) -> Vec<(String, String, Option<f64>)> {
        let mut out = Candidates::default();
        spacing(s, &mut out);
        for (a, b, lp) in &self.patterns {
            let mut from = 0;
            while let Some(found) = s[from..].find(a.as_str()) {
                let k = from + found;
                let text = format!("{}{b}{}", &s[..k], &s[k + a.len()..]);
                let i = out.add(text, || format!("패턴 {a}→{b}"));
                if *lp > out.items[i].2.unwrap_or(-1e9) {
                    out.items[i].2 = Some(*lp);
                }
                let Some(c) = s[k..].chars().next() else { break };
                from = k + c.len_utf8();
            }
        }
        out.items.retain(|item| item.0 != s);
        out.items
    }
}

fn spacing(s: &str, out: &mut Candidates) {
    let c: Vec<char> = s.chars().collect();
    let text = |r: &[char]| r.iter().collect::<String>();
    for i in 1..c.len().saturating_sub(1) {
        if c[i] == ' ' && c[i - 1] != ' ' && c[i + 1] != ' ' && !aux_boundary(c[i - 1], &c[i + 1..]) {
            let joined = text(&c[..i]) + &text(&c[i + 1..]);
            out.add(joined, || format!("'{}' 붙이기", text(&c[i.saturating_sub(2)..(i + 3).min(c.len())])));
        }
    }
    for (a, b) in words(&c) {
        for i in a + 1..b {
            if is_syllable(c[i - 1]) && is_syllable(c[i]) && !aux_boundary(c[i - 1], &c[i..]) {
                let split = format!("{} {}", text(&c[..i]), text(&c[i..]));
                out.add(split, || format!("'{}' 띄우기", text(&c[i.saturating_sub(2).max(a)..(i + 2).min(b)])));
            }
        }
    }
}
