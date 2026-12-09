//! 유사도 검증(#59)의 계산 엔진. DB를 모르는 순수 함수만 둔다 — 입력은 학생별 기록(활동마다 한 조각),
//! 출력은 화면에 그대로 그릴 수 있는 그룹·반복 표현이다.
//!
//! 지표 셋을 모두 계산하고, 화면의 두 슬라이더가 그중 무엇을 볼지 고른다(거르기는 프론트엔드가 한다).
//! - 포함도(overlap) = |A∩B| / min(|A|,|B|)          — 짧은 기록이 긴 기록에 얼마나 들어 있나
//! - 코사인(cosine)  = |A∩B| / √(|A|·|B|)             — 두 기록의 표현이 전체적으로 얼마나 닮았나
//!   A·B는 공백을 뺀 글자 2-gram의 중복집합이다. 정의는 `textdistance` 크레이트의 Overlap·Cosine과 같고(dev-dependency,
//!   무작위 입력 대조 테스트가 그것을 지킨다), 여기서는 기록마다 2-gram을 정렬해 한 번만 만들어 두고 쌍마다
//!   정렬 병합으로 교집합만 센다. 쌍마다 해시 표를 다시 만들면 한 학년 규모에서 감당이 안 된다.
//! - 연속 일치(run) = 두 기록에서 똑같이 이어지는 가장 긴 구간의 어절 수(진짜 최장 공통 연속 어절).
//!   어절은 앞뒤 문장부호를 떼고 비교한다.
//!
//! 그룹은 "대표 문장 중심"이다. 이웃(바닥 기준을 넘는 쌍)이 가장 많은 기록을 대표로 세우고, 대표와
//! 이어진 기록을 그룹원으로 묶은 뒤, 남은 기록으로 되풀이한다. 그룹원의 점수는 모두 대표와의 점수다.
//! 겹친 구간(강조)은 대표와 그룹원을 어절 단위로 diff(`similar`)해 같은 구간을 찾고, 대표 쪽 위치가
//! 겹치는 구간끼리 같은 번호(=같은 색)를 준다.

use similar::Algorithm;
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

// ── 바닥 기준 ─────────────────────────────────────────
// 화면 슬라이더의 가장 낮은 칸과 같다. 이보다 낮은 쌍은 아예 돌려주지 않는다.
pub const FLOOR_PCT: u32 = 40;
pub const FLOOR_RUN: u32 = 4;
/// 강조할 같은 구간의 최소 어절 수. 이보다 짧은 일치("활동에", "적극적으로")는 칠하면 잡음이다.
pub const MARK_MIN_WORDS: usize = 3;
/// 그룹원 한 명에게 칠할 같은 구간의 최대 수(`equal_runs`가 이 횟수까지만 찾는다).
pub const MAX_MARKS_PER_MEMBER: usize = 20;
/// 반복 표현: 최소 어절 수와, 그 표현을 쓴 서로 다른 학생의 최소 수(한 학생이 여러 기록에 써도 한 명이다).
pub const PHRASE_MIN_WORDS: usize = 4;
pub const PHRASE_MIN_STUDENTS: usize = 2;
/// 한 범위에서 돌려줄 반복 표현 수 상한(많이 쓴 순).
pub const MAX_PHRASES_PER_SCOPE: usize = 50;
/// 반복 표현의 변형: 글자 2-gram 코사인이 이 % 이상이면 같은 표현의 변형으로 묶는다.
pub const PHRASE_VARIANT_MIN_PCT: u32 = 85;
/// 한 shingle이 이 수보다 많은 기록에 나오면 연속 일치 후보 쌍을 만들 때 건너뛴다.
/// 상투 표현 하나가 모든 쌍을 후보로 만들어 계산이 제곱으로 불어나는 것을 막는다. 그런 표현은
/// 반복 표현 탭이 보여 주고, 진짜 복사라면 그 앞뒤 다른 shingle도 함께 겹치므로 run은 그쪽으로 잡힌다.
pub const MAX_SHINGLE_POSTINGS: usize = 200;

/// 기록 하나의 조각: 활동 단위면 조각이 하나, 영역 단위면 영역의 활동마다 하나.
#[derive(Clone, Debug)]
pub struct DocPart {
    pub activity_id: i64,
    pub activity_name: String,
    pub text: String,
}

/// 비교할 기록 하나(학생 하나). `parts`는 화면 순서(영역 단위면 활동 이름순)다.
#[derive(Clone, Debug)]
pub struct Doc {
    /// 기록의 주인. 모아 비교에서는 한 학생이 기록을 여럿 가질 수 있어, 반복 표현은 서로 다른 학생 수로 센다.
    pub student_id: i64,
    pub parts: Vec<DocPart>,
}

/// 강조 정보가 붙은 조각. `segs`를 이으면 원문 그대로다.
#[derive(Clone, Debug, PartialEq)]
pub struct MarkedPart {
    pub activity_id: i64,
    pub activity_name: String,
    pub segs: Vec<Seg>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub text: String,
    /// 강조 묶음 번호. 같은 번호는 같은 색으로 칠한다. None이면 칠하지 않는다.
    pub cluster: Option<u32>,
}

#[derive(Clone, Debug)]
pub struct GroupMember {
    pub doc: usize,
    pub overlap: u32,
    pub cosine: u32,
    pub run: u32,
    /// 대표와 같은 구간(강조된 부분)의 글자 수(공백 제외).
    pub overlap_chars: u32,
    pub parts: Vec<MarkedPart>,
}

#[derive(Clone, Debug)]
pub struct Group {
    pub rep: usize,
    pub rep_parts: Vec<MarkedPart>,
    pub members: Vec<GroupMember>,
}

#[derive(Clone, Debug)]
pub struct Phrase {
    pub text: String,
    /// (기록 번호, 그 표현을 칠한 조각들). 표현이 든 기록마다 하나.
    pub records: Vec<(usize, Vec<MarkedPart>)>,
    /// 표현을 그대로 쓰지 않고 조금 바꿔 쓴 기록: (기록 번호, 변형을 칠한 조각들, 첫 변형의 원문).
    /// `records`에 든 기록은 여기 없다.
    pub variants: Vec<(usize, Vec<MarkedPart>, String)>,
}

#[derive(Clone, Debug)]
pub struct ScopeAnalysis {
    pub groups: Vec<Group>,
    pub phrases: Vec<Phrase>,
    /// 비교한 쌍의 수(진단·안내용).
    pub pair_count: usize,
}

// ── 토큰 ─────────────────────────────────────────────

/// 어절 하나: 어느 조각의 어디(바이트)에 있고, 비교용 키는 무엇인가.
#[derive(Clone, Debug)]
struct Word {
    part: usize,
    start: usize,
    end: usize,
    key: u64,
}

pub(crate) struct Prepared {
    words: Vec<Word>,
    /// 공백을 뺀 글자 2-gram 열(중복집합으로 쓴다).
    pub(crate) bigrams: Vec<u64>,
}

fn hash_of<T: Hash + ?Sized>(v: &T) -> u64 {
    let mut h = DefaultHasher::new();
    v.hash(&mut h);
    h.finish()
}

/// 어절의 비교용 형태: 앞뒤 문장부호·기호를 떼고 소문자로. 모두 부호면 None(어절로 치지 않는다).
fn normalize_word(w: &str) -> Option<String> {
    let t = w.trim_matches(|c: char| !c.is_alphanumeric());
    if t.is_empty() {
        None
    } else {
        Some(t.to_lowercase())
    }
}

pub(crate) fn prepare(doc: &Doc) -> Prepared {
    let mut words = Vec::new();
    let mut chars: Vec<char> = Vec::new();
    for (pi, part) in doc.parts.iter().enumerate() {
        let text = part.text.as_str();
        let mut start: Option<usize> = None;
        for (i, c) in text.char_indices() {
            if c.is_whitespace() {
                if let Some(s) = start.take() {
                    push_word(&mut words, pi, text, s, i);
                }
            } else {
                chars.push(c);
                if start.is_none() {
                    start = Some(i);
                }
            }
        }
        if let Some(s) = start {
            push_word(&mut words, pi, text, s, text.len());
        }
    }
    let mut bigrams: Vec<u64> = chars.windows(2).map(|w| hash_of(&(w[0], w[1]))).collect();
    bigrams.sort_unstable();
    Prepared { words, bigrams }
}

fn push_word(words: &mut Vec<Word>, part: usize, text: &str, s: usize, e: usize) {
    if let Some(n) = normalize_word(&text[s..e]) {
        words.push(Word { part, start: s, end: e, key: hash_of(n.as_str()) });
    }
}

/// 정렬된 두 중복집합의 교집합 크기.
fn multiset_intersection(a: &[u64], b: &[u64]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

fn pct(x: f64) -> u32 {
    (x * 100.0).round().clamp(0.0, 100.0) as u32
}

/// (포함도 %, 코사인 %). 한쪽이라도 비면 (0, 0).
/// 정의는 `textdistance`의 Overlap·Cosine과 같고, 테스트(dev-dependency)가 무작위 입력으로 그 크레이트와 대조해 지킨다.
pub fn overlap_cosine(a: &[u64], b: &[u64]) -> (u32, u32) {
    if a.is_empty() || b.is_empty() {
        return (0, 0);
    }
    let ic = multiset_intersection(a, b) as f64;
    let (n1, n2) = (a.len() as f64, b.len() as f64);
    (pct(ic / n1.min(n2)), pct(ic / (n1 * n2).sqrt()))
}

/// 두 기록의 어절 키에서 가장 긴 공통 연속 구간의 길이(O(n·m) DP). 후보 쌍에만 부른다.
/// 강조(`equal_runs`)가 고르는 가장 긴 구간과 같은 정의라 점수와 화면이 어긋나지 않는다.
fn longest_common_run(a: &[u64], b: &[u64]) -> u32 {
    if a.is_empty() || b.is_empty() {
        return 0;
    }
    let mut prev = vec![0u32; b.len() + 1];
    let mut cur = vec![0u32; b.len() + 1];
    let mut best = 0;
    for x in a {
        for (j, y) in b.iter().enumerate() {
            cur[j + 1] = if x == y { prev[j] + 1 } else { 0 };
            best = best.max(cur[j + 1]);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    best
}

#[derive(Clone, Copy, Debug)]
struct PairScore {
    overlap: u32,
    cosine: u32,
    run: u32,
}

impl PairScore {
    fn passes_floor(&self) -> bool {
        self.overlap.max(self.cosine) >= FLOOR_PCT || self.run >= FLOOR_RUN
    }
    fn rank(&self) -> u32 {
        self.overlap.max(self.cosine)
    }
}

/// 범위 하나를 분석한다. 기록이 둘 미만이면 빈 결과.
pub fn analyze_scope(docs: &[Doc]) -> ScopeAnalysis {
    let prepared: Vec<Prepared> = docs.iter().map(prepare).collect();
    let keys: Vec<Vec<u64>> = prepared.iter().map(|p| p.words.iter().map(|w| w.key).collect()).collect();
    let n = docs.len();
    if n < 2 {
        return ScopeAnalysis { groups: vec![], phrases: vec![], pair_count: 0 };
    }

    // 연속 일치 후보: FLOOR_RUN어절 shingle을 공유하는 쌍만 DP로 잰다.
    let run_candidates = shingle_pairs(&keys, FLOOR_RUN as usize);

    let mut edges: HashMap<(usize, usize), PairScore> = HashMap::new();
    for i in 0..n {
        for j in (i + 1)..n {
            let (overlap, cosine) = overlap_cosine(&prepared[i].bigrams, &prepared[j].bigrams);
            let run = if run_candidates.contains(&(i, j)) {
                longest_common_run(&keys[i], &keys[j])
            } else {
                0
            };
            let s = PairScore { overlap, cosine, run };
            if s.passes_floor() {
                edges.insert((i, j), s);
            }
        }
    }
    let pair_count = n * (n - 1) / 2;

    let groups = build_groups(docs, &prepared, &keys, &edges);
    let phrases = find_phrases(docs, &prepared, &keys);
    ScopeAnalysis { groups, phrases, pair_count }
}

/// k어절 shingle을 하나라도 공유하는 기록 쌍 (i<j).
fn shingle_pairs(keys: &[Vec<u64>], k: usize) -> HashSet<(usize, usize)> {
    let mut index: HashMap<u64, Vec<usize>> = HashMap::new();
    for (d, ks) in keys.iter().enumerate() {
        let mut seen = HashSet::new();
        for w in ks.windows(k) {
            let h = hash_of(w);
            if seen.insert(h) {
                index.entry(h).or_default().push(d);
            }
        }
    }
    let mut out = HashSet::new();
    for docs in index.values() {
        if docs.len() < 2 || docs.len() > MAX_SHINGLE_POSTINGS {
            continue;
        }
        for a in 0..docs.len() {
            for b in (a + 1)..docs.len() {
                out.insert((docs[a].min(docs[b]), docs[a].max(docs[b])));
            }
        }
    }
    out
}

fn edge(edges: &HashMap<(usize, usize), PairScore>, a: usize, b: usize) -> Option<PairScore> {
    edges.get(&(a.min(b), a.max(b))).copied()
}

fn build_groups(
    docs: &[Doc],
    prepared: &[Prepared],
    keys: &[Vec<u64>],
    edges: &HashMap<(usize, usize), PairScore>,
) -> Vec<Group> {
    let n = docs.len();
    let mut adj: Vec<Vec<usize>> = vec![vec![]; n];
    for &(a, b) in edges.keys() {
        adj[a].push(b);
        adj[b].push(a);
    }
    for list in adj.iter_mut() {
        list.sort_unstable();
    }
    let mut assigned = vec![false; n];
    let mut groups = Vec::new();
    loop {
        // 아직 묶이지 않은 이웃이 가장 많은 기록(동률이면 점수 합, 그다음 앞 번호)을 대표로.
        let mut best: Option<(usize, usize, u64)> = None;
        for i in 0..n {
            if assigned[i] {
                continue;
            }
            let free: Vec<usize> = adj[i].iter().copied().filter(|&j| !assigned[j]).collect();
            if free.is_empty() {
                continue;
            }
            let sum: u64 = free.iter().map(|&j| edge(edges, i, j).map_or(0, |e| e.rank() as u64)).sum();
            let better = match best {
                None => true,
                Some((_, c, s)) => free.len() > c || (free.len() == c && sum > s),
            };
            if better {
                best = Some((i, free.len(), sum));
            }
        }
        let Some((rep, _, _)) = best else { break };
        assigned[rep] = true;
        let mut members: Vec<(usize, PairScore)> = adj[rep]
            .iter()
            .copied()
            .filter(|&j| !assigned[j])
            .map(|j| (j, edge(edges, rep, j).expect("adj에 있으면 edge도 있다")))
            .collect();
        for &(j, _) in &members {
            assigned[j] = true;
        }
        members.sort_by(|a, b| b.1.rank().cmp(&a.1.rank()).then(b.1.run.cmp(&a.1.run)).then(a.0.cmp(&b.0)));
        groups.push(mark_group(docs, prepared, keys, rep, &members));
    }
    // 그룹 순서: 가장 비슷한 그룹원이 있는 그룹부터.
    groups.sort_by(|a, b| {
        let top = |g: &Group| g.members.first().map_or(0, |m| m.overlap.max(m.cosine));
        top(b).cmp(&top(a)).then(b.members.len().cmp(&a.members.len()))
    });
    groups
}

/// 어절 구간 [a, b)
type Range = (usize, usize);

/// 대표와 그룹원 사이의 같은 구간(MARK_MIN_WORDS 이상)을 (대표 쪽, 그룹원 쪽) 어절 구간으로.
///
/// 가장 긴 공통 구간부터 차례로 고르고, 고른 어절은 양쪽에서 다시 쓰지 않는다. 순서를 따지는 diff로 하면
/// 복사한 문장의 순서를 바꿔 붙인 경우 한쪽만 잡히므로, 순서와 무관하게 찾는다.
/// 결과는 대표 쪽 위치순이다.
fn equal_runs(rep_keys: &[u64], mem_keys: &[u64]) -> Vec<(Range, Range)> {
    let (n, m) = (rep_keys.len(), mem_keys.len());
    let mut used_rep = vec![false; n];
    let mut used_mem = vec![false; m];
    let mut out: Vec<(Range, Range)> = Vec::new();
    let mut prev = vec![0usize; m + 1];
    let mut cur = vec![0usize; m + 1];
    // 한 그룹원에게서 칠할 구간 수에 상한을 둔다: 반복마다 O(n·m)이라, 상투 문장이 흩어진 긴 기록에서 끝없이 도는 것을 막는다.
    // 상한에 닿으면 남은 짧은 구간은 칠하지 않을 뿐 점수(포함도·코사인·연속)는 그대로다.
    for _ in 0..MAX_MARKS_PER_MEMBER {
        // 남은(쓰지 않은) 어절이 한쪽이라도 MARK_MIN_WORDS보다 적으면 더 찾을 구간이 없다.
        if used_rep.iter().filter(|u| !**u).count() < MARK_MIN_WORDS || used_mem.iter().filter(|u| !**u).count() < MARK_MIN_WORDS {
            break;
        }
        // (길이, 대표 쪽 끝, 그룹원 쪽 끝) — 같은 길이면 먼저 나온 것을 쓴다.
        let mut best = (0usize, 0usize, 0usize);
        prev.iter_mut().for_each(|x| *x = 0);
        for i in 0..n {
            for j in 0..m {
                cur[j + 1] = if !used_rep[i] && !used_mem[j] && rep_keys[i] == mem_keys[j] { prev[j] + 1 } else { 0 };
                if cur[j + 1] > best.0 {
                    best = (cur[j + 1], i + 1, j + 1);
                }
            }
            std::mem::swap(&mut prev, &mut cur);
        }
        let (len, ri, mj) = best;
        if len < MARK_MIN_WORDS {
            break;
        }
        used_rep[ri - len..ri].iter_mut().for_each(|u| *u = true);
        used_mem[mj - len..mj].iter_mut().for_each(|u| *u = true);
        out.push(((ri - len, ri), (mj - len, mj)));
    }
    out.sort_unstable();
    out
}

fn mark_group(
    docs: &[Doc],
    prepared: &[Prepared],
    keys: &[Vec<u64>],
    rep: usize,
    members: &[(usize, PairScore)],
) -> Group {
    let runs: Vec<Vec<(Range, Range)>> = members.iter().map(|&(m, _)| equal_runs(&keys[rep], &keys[m])).collect();

    // 대표 쪽 구간을 모두 모아 겹치거나 맞닿은 것끼리 합친다 → 묶음(색) 하나씩.
    let mut rep_ranges: Vec<Range> = runs.iter().flatten().map(|(r, _)| *r).collect();
    rep_ranges.sort_unstable();
    let mut clusters: Vec<Range> = Vec::new();
    for r in rep_ranges {
        match clusters.last_mut() {
            Some(last) if r.0 <= last.1 => last.1 = last.1.max(r.1),
            _ => clusters.push(r),
        }
    }
    let cluster_of = |r: Range| -> u32 {
        clusters
            .iter()
            .position(|c| r.0 < c.1 && c.0 < r.1)
            .expect("대표 쪽 구간은 어느 묶음에든 들어 있다") as u32
    };

    let rep_marks: Vec<(Range, u32)> = clusters.iter().enumerate().map(|(i, &c)| (c, i as u32)).collect();
    let rep_parts = render(&docs[rep], &prepared[rep].words, &rep_marks);

    let members = members
        .iter()
        .zip(runs.iter())
        .map(|(&(m, s), rs)| {
            let marks: Vec<(Range, u32)> = rs.iter().map(|&(r, mr)| (mr, cluster_of(r))).collect();
            let overlap_chars = marks
                .iter()
                .map(|&((a, b), _)| marked_chars(&docs[m], &prepared[m].words, a, b))
                .sum::<usize>() as u32;
            GroupMember {
                doc: m,
                overlap: s.overlap,
                cosine: s.cosine,
                run: s.run,
                overlap_chars,
                parts: render(&docs[m], &prepared[m].words, &marks),
            }
        })
        .collect();
    Group { rep, rep_parts, members }
}

/// 어절 구간 [a,b)가 덮는 글자 수(공백 제외). 조각을 넘는 구간도 센다.
fn marked_chars(doc: &Doc, words: &[Word], a: usize, b: usize) -> usize {
    words[a..b]
        .iter()
        .map(|w| doc.parts[w.part].text[w.start..w.end].chars().count())
        .sum()
}

/// 어절 구간 강조를 조각별 Seg로 그린다. `marks`는 겹치지 않아야 한다(정렬은 여기서 한다).
fn render(doc: &Doc, words: &[Word], marks: &[(Range, u32)]) -> Vec<MarkedPart> {
    // 조각마다 (시작 바이트, 끝 바이트, 묶음) 목록으로 바꾼다. 조각을 넘는 구간은 조각마다 나눈다.
    let mut per_part: Vec<Vec<(usize, usize, u32)>> = vec![vec![]; doc.parts.len()];
    for &((a, b), c) in marks {
        if a >= b || b > words.len() {
            continue;
        }
        let mut i = a;
        while i < b {
            let p = words[i].part;
            let start = words[i].start;
            let mut end = words[i].end;
            let mut j = i + 1;
            while j < b && words[j].part == p {
                end = words[j].end;
                j += 1;
            }
            per_part[p].push((start, end, c));
            i = j;
        }
    }
    doc.parts
        .iter()
        .zip(per_part.iter_mut())
        .map(|(part, spans)| {
            spans.sort_unstable();
            let text = part.text.as_str();
            let mut segs = Vec::new();
            let mut pos = 0;
            for &(s, e, c) in spans.iter() {
                if s < pos {
                    continue; // 겹침 방어: 앞 구간이 이미 덮었다
                }
                if s > pos {
                    segs.push(Seg { text: text[pos..s].to_string(), cluster: None });
                }
                segs.push(Seg { text: text[s..e].to_string(), cluster: Some(c) });
                pos = e;
            }
            if pos < text.len() {
                segs.push(Seg { text: text[pos..].to_string(), cluster: None });
            }
            MarkedPart {
                activity_id: part.activity_id,
                activity_name: part.activity_name.clone(),
                segs,
            }
        })
        .collect()
}

// ── 반복 표현 ──────────────────────────────────────────

fn find_phrases(docs: &[Doc], prepared: &[Prepared], keys: &[Vec<u64>]) -> Vec<Phrase> {
    let k = PHRASE_MIN_WORDS;
    // shingle → 그것을 쓴 기록 수
    let mut df: HashMap<&[u64], HashSet<usize>> = HashMap::new();
    for (d, ks) in keys.iter().enumerate() {
        for w in ks.windows(k) {
            df.entry(w).or_default().insert(d);
        }
    }
    let student_count = |ds: &HashSet<usize>| ds.iter().map(|&d| docs[d].student_id).collect::<HashSet<_>>().len();
    let frequent: HashSet<&[u64]> = df.iter().filter(|(_, s)| student_count(s) >= PHRASE_MIN_STUDENTS).map(|(w, _)| *w).collect();
    if frequent.is_empty() {
        return vec![];
    }

    // 후보: 자주 쓴 shingle 자체 + 기록마다 그런 shingle이 이어 덮는 가장 긴 구간.
    // 자주 쓴 shingle은 그것을 쓴 기록이 모두 함께 가진 데까지 앞뒤로 늘린다.
    // 늘리지 않으면 한 문장의 4어절 조각들이 서로 다른 표현처럼 따로 나온다.
    let mut candidates: HashSet<Vec<u64>> = HashSet::new();
    for w in &frequent {
        let ds = &df[w];
        let d0 = *ds.iter().min().expect("자주 쓴 shingle에는 기록이 있다");
        let h = &keys[d0];
        let p = find_all(h, w).next().expect("센 기록에는 들어 있다");
        let shared = |a: usize, b: usize| ds.iter().all(|&d| find_all(&keys[d], &h[a..b]).next().is_some());
        let (mut a, mut b) = (p, p + k);
        while b < h.len() && shared(a, b + 1) {
            b += 1;
        }
        while a > 0 && shared(a - 1, b) {
            a -= 1;
        }
        candidates.insert(h[a..b].to_vec());
    }
    for ks in keys {
        let mut covered = vec![false; ks.len()];
        for (i, w) in ks.windows(k).enumerate() {
            if frequent.contains(w) {
                covered[i..i + k].iter_mut().for_each(|c| *c = true);
            }
        }
        let mut i = 0;
        while i < ks.len() {
            if covered[i] {
                let s = i;
                while i < ks.len() && covered[i] {
                    i += 1;
                }
                candidates.insert(ks[s..i].to_vec());
            } else {
                i += 1;
            }
        }
    }

    // 후보마다 그 표현이 든 기록을 센다.
    // (표현, 그것이 든 기록들, 서로 다른 학생 수)
    let mut scored: Vec<(Vec<u64>, Vec<usize>, usize)> = candidates
        .into_iter()
        .map(|c| {
            let ds: Vec<usize> = (0..keys.len()).filter(|&d| find_all(&keys[d], &c).next().is_some()).collect();
            let people = ds.iter().map(|&d| docs[d].student_id).collect::<HashSet<_>>().len();
            (c, ds, people)
        })
        .filter(|(_, _, people)| *people >= PHRASE_MIN_STUDENTS)
        .collect();
    // 많은 학생이 쓴 순, 같으면 긴 순. 이미 고른 표현 안에 들어 있는 후보는 뺀다(긴 쪽이 같은 수 이상이므로).
    scored.sort_by(|a, b| b.2.cmp(&a.2).then(b.0.len().cmp(&a.0.len())).then(a.0.cmp(&b.0)));
    // (표현, 그것이 든 기록들, 원문의 글자 2-gram)
    let mut kept: Vec<(Vec<u64>, Vec<usize>, Vec<u64>)> = Vec::new();
    for (c, ds, _) in scored {
        // 이미 고른 표현과 4어절 이상 겹치면 같은 문장의 다른 조각이다.
        if kept.iter().any(|(kc, _, _)| c.windows(k).any(|w| find_all(kc, w).next().is_some())) {
            continue;
        }
        // 이미 고른 표현의 변형이면 따로 세우지 않는다. 그 표현의 변형 찾기(`find_variants`)가
        // 같은 기준(어절 수 ±1, 글자 2-gram 코사인)으로 이 기록들을 거둔다.
        let p0 = find_all(&keys[ds[0]], &c).next().expect("센 기록에는 들어 있다");
        let bg = char_bigrams(&span_text(&docs[ds[0]], &prepared[ds[0]].words, p0, p0 + c.len()));
        if kept.iter().any(|(kc, _, kb)| kc.len().abs_diff(c.len()) <= 1 && overlap_cosine(&bg, kb).1 >= PHRASE_VARIANT_MIN_PCT) {
            continue;
        }
        kept.push((c, ds, bg));
        if kept.len() >= MAX_PHRASES_PER_SCOPE {
            break;
        }
    }

    kept.into_iter()
        .map(|(c, ds, _)| {
            let d0 = ds[0];
            let p0 = find_all(&keys[d0], &c).next().expect("센 기록에는 들어 있다");
            let text = span_text(&docs[d0], &prepared[d0].words, p0, p0 + c.len());
            let records = ds
                .iter()
                .map(|&d| {
                    let mut marks: Vec<(Range, u32)> = Vec::new();
                    let mut last_end = 0;
                    for p in find_all(&keys[d], &c) {
                        if p >= last_end {
                            marks.push(((p, p + c.len()), 0));
                            last_end = p + c.len();
                        }
                    }
                    (d, render(&docs[d], &prepared[d].words, &marks))
                })
                .collect();
            let variants = find_variants(docs, prepared, keys, &c, &ds, &text);
            Phrase { text, records, variants }
        })
        .collect()
}

/// 글자 2-gram(문자·숫자만, 소문자)의 정렬된 해시. 변형 판정용.
fn char_bigrams(s: &str) -> Vec<u64> {
    let cs: Vec<char> = s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let mut v: Vec<u64> = cs.windows(2).map(|w| hash_of(&(w[0], w[1]))).collect();
    v.sort_unstable();
    v
}

/// 표현 `c`(원문 `text`)를 그대로 쓰지 않은 기록에서, 어절 수가 ±1 안이고 글자 2-gram 코사인이
/// `PHRASE_VARIANT_MIN_PCT` 이상인 구간을 변형으로 찾는다. 한 기록 안에서는 겹치지 않게 앞에서부터 고른다.
fn find_variants(
    docs: &[Doc],
    prepared: &[Prepared],
    keys: &[Vec<u64>],
    c: &[u64],
    exact: &[usize],
    text: &str,
) -> Vec<(usize, Vec<MarkedPart>, String)> {
    let main = char_bigrams(text);
    let mut c_sorted = c.to_vec();
    c_sorted.sort_unstable();
    let l = c.len();
    let (lo, hi) = (l.saturating_sub(1).max(PHRASE_MIN_WORDS), l + 1);
    let mut out = Vec::new();
    for (d, ks) in keys.iter().enumerate() {
        if exact.contains(&d) {
            continue;
        }
        let words = &prepared[d].words;
        let mut marks: Vec<(Range, u32)> = Vec::new();
        let mut first: Option<String> = None;
        let mut i = 0;
        while i < ks.len() {
            let mut best: Option<(u32, usize, String)> = None;
            for n in lo..=hi {
                if i + n > ks.len() {
                    break;
                }
                // 어절이 절반도 안 겹치면 글자를 볼 것도 없다(빠른 거름).
                let mut w = ks[i..i + n].to_vec();
                w.sort_unstable();
                if multiset_intersection(&w, &c_sorted) * 2 < l {
                    continue;
                }
                let t = span_text(&docs[d], words, i, i + n);
                let score = overlap_cosine(&char_bigrams(&t), &main).1;
                if score >= PHRASE_VARIANT_MIN_PCT && best.as_ref().map_or(true, |b| score > b.0) {
                    best = Some((score, n, t));
                }
            }
            match best {
                Some((_, n, t)) => {
                    first.get_or_insert(t);
                    marks.push(((i, i + n), 1));
                    i += n;
                }
                None => i += 1,
            }
        }
        if let Some(t) = first {
            out.push((d, render(&docs[d], words, &marks), t));
        }
    }
    out
}

/// `hay`에서 `needle`이 시작하는 위치들.
fn find_all<'a>(hay: &'a [u64], needle: &'a [u64]) -> impl Iterator<Item = usize> + 'a {
    let n = needle.len();
    (0..hay.len().saturating_sub(n.saturating_sub(1)))
        .filter(move |&i| n > 0 && i + n <= hay.len() && hay[i..i + n] == *needle)
}

/// 어절 구간의 원문. 같은 조각 안이면 원문 그대로, 조각을 넘으면 조각마다 이어 붙인다.
fn span_text(doc: &Doc, words: &[Word], a: usize, b: usize) -> String {
    let mut out = String::new();
    let mut i = a;
    while i < b {
        let p = words[i].part;
        let start = words[i].start;
        let mut end = words[i].end;
        let mut j = i + 1;
        while j < b && words[j].part == p {
            end = words[j].end;
            j += 1;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&doc.parts[p].text[start..end]);
        i = j;
    }
    out
}

// ── 두 기록 대조 ───────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum DiffKind {
    Same,
    OnlyA,
    OnlyB,
}

/// 두 기록을 어절 단위로 대조한다. 같은 종류가 이어지면 하나로 합친다.
/// 결과에서 Same+OnlyA를 이으면 A 원문, Same+OnlyB를 이으면 B 원문이다.
pub fn diff_texts(a: &str, b: &str) -> Vec<(DiffKind, String)> {
    let diff = similar::TextDiff::configure()
        .algorithm(Algorithm::Patience)
        .diff_words(a, b);
    let mut out: Vec<(DiffKind, String)> = Vec::new();
    for ch in diff.iter_all_changes() {
        let kind = match ch.tag() {
            similar::ChangeTag::Equal => DiffKind::Same,
            similar::ChangeTag::Delete => DiffKind::OnlyA,
            similar::ChangeTag::Insert => DiffKind::OnlyB,
        };
        match out.last_mut() {
            Some((k, t)) if *k == kind => t.push_str(ch.value()),
            _ => out.push((kind, ch.value().to_string())),
        }
    }
    out
}
