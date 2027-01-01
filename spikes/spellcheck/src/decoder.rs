//! 노이지 채널 디코더와 되돌림, 줄 나누기 (원본 check.py, Apache-2.0, 저작권 Daniel-Heo).
//! 원본의 correct_line 경로만 옮겼다(앞 문맥·문서 어절 보호는 그 경로에서 쓰이지 않는다).

use crate::candidates::CandidateGenerator;
use crate::constants::*;
use crate::difflib::opcodes;
use crate::neospike::NeoSpike;
use crate::rules::{self, Edit, Kind, apply, overlap, span};
use crate::scorer::{Prefix, STEP};
use std::collections::{HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

const BEAM: usize = 8;
const PEN_INS: f64 = 2.0;
const PEN_DEL: f64 = 6.0;
const PEN_MIN: f64 = 1.0;
const MARGIN: f64 = 3.0;
const MAX_EDITS: usize = 12;
const PASSES: usize = 2;
const EOMI_PEN: f64 = 6.0;
const GATE: f64 = -2.0;
const LOCAL_MIN: usize = 0;
const LOCAL_MAX: usize = 768;
const LOCAL_RIGHT: usize = 16;

/// 속도 시험용: 환경 변수로 국소 채점의 범위를 바꾼다 (원본 디코더는 NEO_LOCAL_MIN=200 NEO_LOCAL_RIGHT=32. 기본값은 모든 길이에서 편집 주변만 계산한다)
fn setting(name: &str, default: usize) -> usize {
    std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}
const SPLIT_LIMIT: usize = 512;
const SPLIT_PUNCT: &str = ",.?!";

#[derive(Clone)]
struct Pick {
    edit: Edit,
    penalty: f64,
    label: String,
}

impl Pick {
    fn jamo(edit: Edit) -> Self {
        Self { edit, penalty: SUB_P, label: "자모".to_owned() }
    }
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

fn text(s: &[char]) -> String {
    s.iter().collect()
}

fn edits_of(picks: &[Pick]) -> Vec<Edit> {
    picks.iter().map(|p| p.edit.clone()).collect()
}

fn applied(s: &str, edits: &[Edit]) -> String {
    apply(&chars(s), edits)
}

fn one(s: &str, e: &Edit) -> String {
    applied(s, std::slice::from_ref(e))
}

/// 공백만 바뀌는 편집
fn space_only(s: &[char], e: &Edit) -> bool {
    let a = text(&s[e.start..e.end]);
    a != e.text && a.replace(' ', "") == e.text.replace(' ', "")
}

/// 편집이 걸친 원문 어절 + 다음 공백의 (원문 비트 − 후보 비트)
fn local_gain(bo: &[u8], po: &[f32], pc: &[f32], pre: usize, eo: usize, d: isize, base: usize, end: Option<usize>) -> f64 {
    let ws = bo[..pre].iter().rposition(|&b| b == b' ').map_or(0, |p| p + 1);
    let mut we = (eo..bo.len()).find(|&i| bo[i] == b' ').map_or(bo.len(), |p| p + 1);
    if let Some(end) = end {
        we = we.min(end);
    }
    let lo = ws.max(base);
    let sum = |p: &[f32], a: usize, b: usize| p[a.min(p.len())..b.min(p.len())].iter().sum::<f32>();
    let other = (we as isize + d - base as isize).max(0) as usize;
    f64::from(sum(po, lo - base, we.saturating_sub(base)) - sum(pc, lo - base, other))
}

/// 조각 하나의 채점 캐시
#[derive(Default)]
struct Cache<'a> {
    /// 원문 → 읽어 둔 앞부분
    prefixes: HashMap<String, Prefix<'a>>,
    /// 줄 → 바이트별 비트
    pb: HashMap<String, Vec<f32>>,
    lp: HashMap<String, Vec<f32>>,
}

impl Cache<'_> {
    fn sum(&self, row: &str) -> f64 {
        f64::from(self.pb[row].iter().sum::<f32>())
    }
}

pub struct Decoder {
    model: NeoSpike,
    generator: CandidateGenerator,
    split: HashMap<(String, String), String>,
    b_pairs: HashSet<(String, String)>,
    jamo: HashMap<(String, String, String), Vec<(String, String, String)>>,
}

/// pass마다의 입력과 고른 편집
type Passes = Vec<(String, Vec<Pick>)>;

impl Decoder {
    pub fn load(weights: &str, patterns: &std::path::Path) -> anyhow::Result<Self> {
        let generator = CandidateGenerator::load(patterns)?;
        let owned = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        let base: HashSet<(String, String)> = B_ROWS.iter().filter_map(|r| generator.rows.get(r).cloned()).collect();
        let mut split = HashMap::new();
        for (a, b) in &base {
            if !space_neutral(a, b)
                && a.replace(' ', "") != b.replace(' ', "")
                && let Some(x) = split_context(a, b, "")
            {
                split.insert((a.clone(), b.clone()), x);
            }
        }
        let mut b_pairs = base;
        b_pairs.extend(BLOCK.iter().map(|(a, b)| owned(a, b)));
        let mut jamo: HashMap<_, Vec<_>> = HashMap::new();
        for line in JAMO_TABLE.lines() {
            let c: Vec<String> = line.split('\t').map(str::to_owned).collect();
            anyhow::ensure!(c.len() == 6, "자모표의 칸 수가 다르다");
            jamo.entry((c[0].clone(), c[1].clone(), c[2].clone())).or_default().push((c[3].clone(), c[4].clone(), c[5].clone()));
        }
        Ok(Self { model: NeoSpike::load(weights)?, generator, split, b_pairs, jamo })
    }

    /// 후보 − 거르기 규칙, 벌점
    fn picks(&self, s: &str, pass: usize, region: Option<(usize, usize)>) -> Vec<Pick> {
        let c = chars(s);
        let mut out: Vec<Pick> = Vec::new();
        let mut index: HashMap<(usize, usize, String), usize> = HashMap::new();
        for (t, label, chance) in self.generator.generate(s) {
            let edit = span(&c, &chars(&t));
            let penalty = match Kind::of(&label) {
                Kind::Pattern => PEN_MIN.max(-chance.unwrap_or(-20.0)),
                Kind::Split => PEN_INS,
                Kind::Join => PEN_DEL,
            };
            let key = (edit.start, edit.end, edit.text.clone());
            match index.get(&key) {
                Some(&i) if penalty < out[i].penalty => out[i] = Pick { edit, penalty, label },
                Some(_) => {}
                None => {
                    index.insert(key, out.len());
                    out.push(Pick { edit, penalty, label });
                }
            }
        }
        out.retain_mut(|p| {
            let kind = Kind::of(&p.label);
            if rules::prune_r14(&c, &p.edit, kind, pass, region) {
                return false;
            }
            if p.label.ends_with("띄우기") {
                let i = p.edit.start;
                let a = c[..i].iter().rposition(|&x| x == ' ').map_or(0, |n| n + 1);
                let mut b = (i..c.len()).find(|&j| c[j] == ' ').unwrap_or(c.len());
                while b > a && ".,?!\"'()[]…·:;~".contains(c[b - 1]) {
                    b -= 1;
                }
                if rules::prune_r5(&c, i, a) || rules::prune_r6(&c, i, a, b) || rules::hit_abbr2(&c, i) {
                    return false;
                }
                p.penalty = if rules::hit_eomi(&c, i) { EOMI_PEN } else { PEN_INS };
            }
            true
        });
        out
    }

    /// 아직 채점하지 않은 줄을 채점한다
    fn ensure<'a>(&'a self, cache: &mut Cache<'a>, base: &str, rows: &[String]) {
        let mut seen = HashSet::new();
        let new: Vec<&str> = rows
            .iter()
            .map(String::as_str)
            .filter(|r| !cache.pb.contains_key(*r) && seen.insert(*r))
            .collect();
        if new.is_empty() {
            return;
        }
        let prefix = cache.prefixes.entry(base.to_owned()).or_insert_with(|| Prefix::new(&self.model, base));
        for (row, bits) in new.iter().zip(prefix.score(&new)) {
            cache.pb.insert((*row).to_owned(), bits);
        }
    }

    fn keep(&self, picks: &[Pick], bits: &[f64], drop: &HashSet<usize>) -> Vec<usize> {
        let net = |k: usize| bits[0] - bits[k + 1] - picks[k].penalty;
        let mut kept: Vec<usize> = (0..picks.len()).filter(|&k| net(k) > -MARGIN && !drop.contains(&k)).collect();
        kept.sort_by(|&a, &b| net(b).total_cmp(&net(a)));
        kept.truncate(MAX_EDITS);
        kept
    }

    /// 편집 단위 빔. pending 자모 후보는 첫 채점에 얹는다. 남은(채점 못 한) 자모 후보를 돌려준다.
    fn beam<'a>(
        &'a self,
        cache: &mut Cache<'a>,
        s: &str,
        picks: &mut Vec<Pick>,
        bits: &mut Vec<f64>,
        keep: &[usize],
        mut pending: Vec<Pick>,
    ) -> (Vec<usize>, Vec<Pick>) {
        let mut steps = keep.to_vec();
        steps.sort_by_key(|&k| (picks[k].edit.start, picks[k].edit.end));
        let kept = steps.len();
        let mut beam: Vec<(Vec<usize>, f64)> = vec![(Vec::new(), bits[0])];
        let (mut first, mut at) = (true, 0);
        while at < steps.len() {
            let k = steps[at];
            at += 1;
            let new: Vec<Vec<usize>> = beam
                .iter()
                .filter(|(h, _)| !h.iter().any(|&j| overlap(&picks[k].edit, &picks[j].edit)))
                .map(|(h, _)| h.iter().copied().chain([k]).collect())
                .collect();
            if new.is_empty() {
                continue;
            }
            let scores: Vec<f64> = if first {
                vec![bits[k + 1]]
            } else {
                let mut rows: Vec<String> = new
                    .iter()
                    .map(|h| applied(s, &h.iter().map(|&j| picks[j].edit.clone()).collect::<Vec<_>>()))
                    .collect();
                rows.extend(pending.iter().map(|p| one(s, &p.edit)));
                self.ensure(cache, s, &rows);
                if !pending.is_empty() {
                    let base = picks.len();
                    bits.extend(rows[new.len()..].iter().map(|r| cache.sum(r)));
                    let count = pending.len();
                    picks.append(&mut pending);
                    let mut gains: Vec<(f64, usize)> =
                        (0..count).map(|m| (bits[0] - bits[base + 1 + m] - picks[base + m].penalty, base + m)).collect();
                    gains.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.cmp(&a.1)));
                    steps.extend(gains.iter().filter(|g| g.0 > -MARGIN).map(|g| g.1).take(MAX_EDITS.saturating_sub(kept)));
                }
                rows[..new.len()].iter().map(|r| cache.sum(r)).collect()
            };
            first = false;
            for (h, score) in new.into_iter().zip(scores) {
                let penalty: f64 = h.iter().map(|&j| picks[j].penalty).sum();
                beam.push((h, score + penalty));
            }
            beam.sort_by(|a, b| a.1.total_cmp(&b.1));
            beam.truncate(BEAM);
        }
        (beam.swap_remove(0).0, pending)
    }

    /// 짧은 문장 pass. None이면 후보가 없었다.
    fn stage<'a>(&'a self, cache: &mut Cache<'a>, s: &str, pass: usize, region: Option<(usize, usize)>) -> Option<Vec<Pick>> {
        let mut picks = self.picks(s, pass, region);
        let c = chars(s);
        let mut rows = vec![s.to_owned()];
        rows.extend(picks.iter().map(|p| one(s, &p.edit)));
        let known = cache.lp.contains_key(s);
        let mut early = Vec::new();
        if known {
            early = rules::jamo_edits(s, "", &edits_of(&picks), &cache.lp[s]);
            rows.extend(early.iter().map(|e| one(s, e)));
        }
        self.ensure(cache, s, &rows);
        if !known {
            cache.lp.insert(s.to_owned(), cache.prefixes[s].log_probs.clone());
        }
        let mut bits: Vec<f64> = rows.iter().map(|r| cache.sum(r)).collect();
        picks.extend(early.into_iter().map(Pick::jamo));
        let mut late: Vec<Pick> = if known {
            Vec::new()
        } else {
            rules::jamo_edits(s, "", &edits_of(&picks), &cache.lp[s]).into_iter().map(Pick::jamo).collect()
        };
        if !late.is_empty() && picks.is_empty() {
            let rows: Vec<String> = late.iter().map(|p| one(s, &p.edit)).collect();
            self.ensure(cache, s, &rows);
            bits.extend(rows.iter().map(|r| cache.sum(r)));
            picks.append(&mut late);
        }
        if picks.is_empty() {
            return None;
        }
        // 국소 손익 거르기
        let mut drop = HashSet::new();
        for (k, p) in picks.iter().enumerate() {
            if !space_only(&c, &p.edit) || bits[0] - bits[k + 1] - p.penalty <= 0.0 {
                continue;
            }
            let candidate = one(s, &p.edit);
            let bytes = |n: usize| c[..n].iter().map(|x| x.len_utf8()).sum::<usize>();
            let d = candidate.len() as isize - s.len() as isize;
            let gain = local_gain(s.as_bytes(), &cache.pb[s], &cache.pb[&candidate], bytes(p.edit.start), bytes(p.edit.end), d, 0, None);
            if gain <= GATE {
                drop.insert(k);
            }
        }
        let keep = self.keep(&picks, &bits, &drop);
        if keep.is_empty() && late.is_empty() {
            return Some(Vec::new());
        }
        let had_late = !late.is_empty();
        let mut trial = (picks.clone(), bits.clone());
        let (mut best, left) = self.beam(cache, s, &mut trial.0, &mut trial.1, &keep, late);
        if had_late && !left.is_empty() {
            // 빔 채점이 없었다 → 따로 채점하고 다시 돈다
            let rows: Vec<String> = left.iter().map(|p| one(s, &p.edit)).collect();
            self.ensure(cache, s, &rows);
            bits.extend(rows.iter().map(|r| cache.sum(r)));
            picks.extend(left);
            let keep = self.keep(&picks, &bits, &drop);
            best = self.beam(cache, s, &mut picks, &mut bits, &keep, Vec::new()).0;
        } else {
            picks = trial.0;
        }
        Some(best.into_iter().map(|j| picks[j].clone()).collect())
    }

    /// 긴 문장 pass: 원문 상태에서 편집 주변 창만 계산하고, 겹치는 창끼리 묶어 빔을 돈다
    fn local(&self, s: &str, pass: usize, region: Option<(usize, usize)>) -> Vec<Pick> {
        let picks = self.picks(s, pass, region);
        if picks.is_empty() {
            return Vec::new();
        }
        let right = setting("NEO_LOCAL_RIGHT", LOCAL_RIGHT);
        let c = chars(s);
        let local = Prefix::new(&self.model, s);
        let ids = local.ids();
        let last = ids.len() - 1;
        // 글자 위치 → ids 위치
        let mut pos = vec![1];
        for x in &c {
            pos.push(pos[pos.len() - 1] + x.len_utf8());
        }
        let replacement: Vec<&[u8]> = picks.iter().map(|p| p.edit.text.as_bytes()).collect();
        let start: Vec<usize> = picks.iter().map(|p| (pos[p.edit.start] - 1) / STEP * STEP).collect();
        let reach: Vec<usize> = picks.iter().map(|p| last.min(pos[p.edit.end] + right)).collect();
        let row = |b: usize, end: usize, js: &[usize]| {
            let mut cid = ids.to_vec();
            let mut shift = 0isize;
            let mut order = js.to_vec();
            order.sort_by_key(|&j| std::cmp::Reverse(picks[j].edit.start));
            for j in order {
                let (x, y) = (pos[picks[j].edit.start].min(cid.len()), pos[picks[j].edit.end].min(cid.len()));
                cid.splice(x..y, replacement[j].iter().copied());
                shift += replacement[j].len() as isize - (pos[picks[j].edit.end] - pos[picks[j].edit.start]) as isize;
            }
            let e = (end as isize + shift).max(b as isize) as usize;
            let inputs = cid[b.min(cid.len())..e.min(cid.len())].to_vec();
            let targets = cid[(b + 1).min(cid.len())..(e + 1).min(cid.len())].to_vec();
            (b, inputs, targets)
        };
        let total = |v: &[f32]| f64::from(v.iter().sum::<f32>());
        let mut keys: Vec<(usize, usize)> = (0..picks.len()).map(|k| (start[k], reach[k])).collect();
        keys.sort_unstable();
        keys.dedup();
        let mut rows: Vec<_> = keys.iter().map(|&(b, e)| row(b, e, &[])).collect();
        rows.extend((0..picks.len()).map(|k| row(start[k], reach[k], &[k])));
        let got = local.windows(&rows);
        let base: HashMap<(usize, usize), &Vec<f32>> = keys.iter().copied().zip(&got).collect();
        let net: Vec<f64> = (0..picks.len())
            .map(|k| total(base[&(start[k], reach[k])]) - total(&got[keys.len() + k]) - picks[k].penalty)
            .collect();
        let mut drop = HashSet::new();
        for k in 0..picks.len() {
            if space_only(&c, &picks[k].edit) && net[k] > 0.0 {
                let (pre, eo) = (pos[picks[k].edit.start] - 1, pos[picks[k].edit.end] - 1);
                let d = replacement[k].len() as isize - (eo - pre) as isize;
                let gain = local_gain(s.as_bytes(), base[&(start[k], reach[k])], &got[keys.len() + k], pre, eo, d, start[k], Some(reach[k]));
                if gain <= GATE {
                    drop.insert(k);
                }
            }
        }
        let mut keep: Vec<usize> = (0..picks.len()).filter(|&k| net[k] > -MARGIN && !drop.contains(&k)).collect();
        keep.sort_by(|&a, &b| net[b].total_cmp(&net[a]));
        keep.sort_by_key(|&k| picks[k].edit.start);
        let mut clusters: Vec<(usize, Vec<usize>)> = Vec::new();
        for k in keep {
            match clusters.last_mut() {
                Some(c) if start[k] <= c.0 => {
                    c.0 = c.0.max(reach[k]);
                    c.1.push(k);
                }
                _ => clusters.push((reach[k], vec![k])),
            }
        }
        for c in &mut clusters {
            c.1.truncate(MAX_EDITS);
        }
        let mut beams: Vec<Vec<(Vec<usize>, f64)>> = vec![vec![(Vec::new(), 0.0)]; clusters.len()];
        for step in 0..clusters.iter().map(|c| c.1.len()).max().unwrap_or(0) {
            // (묶음, 앞선 편집, 비용, 편집, 창 시작, 창 끝, 창에 걸친 편집)
            let mut todo = Vec::new();
            for (ci, cluster) in clusters.iter().enumerate() {
                let Some(&k) = cluster.1.get(step) else { continue };
                for (h, cost) in &beams[ci] {
                    if h.iter().any(|&j| overlap(&picks[k].edit, &picks[j].edit)) {
                        continue;
                    }
                    let near: Vec<usize> =
                        h.iter().copied().filter(|&j| pos[picks[j].edit.end] + right > pos[picks[k].edit.start]).collect();
                    let b = near.iter().map(|&j| start[j]).fold(start[k], usize::min);
                    todo.push((ci, h.clone(), *cost, k, b, reach[k], near));
                }
            }
            let mut need: Vec<(usize, usize, Vec<usize>)> = Vec::new();
            let mut index = HashMap::new();
            for t in &todo {
                let with: Vec<usize> = t.6.iter().copied().chain([t.3]).collect();
                for key in [(t.4, t.5, t.6.clone()), (t.4, t.5, with)] {
                    index.entry(key.clone()).or_insert_with(|| {
                        need.push(key);
                        need.len() - 1
                    });
                }
            }
            let rows: Vec<_> = need.iter().map(|(b, e, js)| row(*b, *e, js)).collect();
            let sums: Vec<f64> = local.windows(&rows).iter().map(|v| total(v)).collect();
            for (ci, h, cost, k, b, end, near) in todo {
                let with: Vec<usize> = near.iter().copied().chain([k]).collect();
                let delta = sums[index[&(b, end, with)]] - sums[index[&(b, end, near)]];
                beams[ci].push((h.into_iter().chain([k]).collect(), cost + delta + picks[k].penalty));
            }
            for beam in &mut beams {
                beam.sort_by(|a, b| a.1.total_cmp(&b.1));
                beam.truncate(BEAM);
            }
        }
        beams.iter().flat_map(|b| b[0].0.iter()).map(|&j| picks[j].clone()).collect()
    }

    /// 조각 하나 교정
    fn correct(&self, source: &str) -> String {
        let mut cache = Cache::default();
        let mut s = source.to_owned();
        let mut region = None;
        let mut pass = 0;
        let mut passes: Passes = Vec::new();
        for p in 0..PASSES {
            let long = setting("NEO_LOCAL_MIN", LOCAL_MIN) < s.len() && s.len() < LOCAL_MAX;
            let chosen = if long { Some(self.local(&s, pass, region)) } else { self.stage(&mut cache, &s, pass, region) };
            let Some(chosen) = chosen else { break };
            let out = applied(&s, &edits_of(&chosen));
            pass += 1;
            if out == s {
                break;
            }
            let changed = span(&chars(&s), &chars(&out));
            let (len_in, len_out) = (s.chars().count(), out.chars().count());
            region = Some((changed.start, len_out - (len_in - changed.end)));
            passes.push((s, chosen));
            s = out;
            // 다음 pass는, 이번에 채점해 둔 줄이면 원문 확률을 처음부터 안다
            let next_long = setting("NEO_LOCAL_MIN", LOCAL_MIN) < s.len() && s.len() < LOCAL_MAX;
            if p + 1 < PASSES && !next_long && !long && cache.pb.contains_key(&s) && !cache.lp.contains_key(&s) {
                let lp = Prefix::new(&self.model, &s).log_probs;
                cache.lp.insert(s.clone(), lp);
            }
        }
        if s == source { s } else { self.revert(&mut cache, source, &s, passes) }
    }

    fn jamo_use(&self, s: &[char], i: usize, v: char) -> Option<&str> {
        let parts = |c: char| -> Option<[String; 3]> {
            if !('가'..='힣').contains(&c) {
                return None;
            }
            let o = c as u32 - '가' as u32;
            let pick = |t: &str, n: u32| match t.chars().nth(n as usize) {
                Some(' ') | None => "∅".to_owned(),
                Some(x) => x.to_string(),
            };
            Some([
                pick("ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ", o / 588),
                pick("ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ", o % 588 / 28),
                pick(" ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ", o % 28),
            ])
        };
        let (x, y) = (parts(s[i])?, parts(v)?);
        if s[i] == v {
            return None;
        }
        let diffs: Vec<usize> = (0..3).filter(|&n| x[n] != y[n]).collect();
        let [n] = diffs[..] else { return None };
        let slot = ["초", "중", "종"][n];
        let rules = self.jamo.get(&(slot.to_owned(), x[n].clone(), y[n].clone()))?;
        if rules[0].0 == "-" {
            return Some(&rules[0].2);
        }
        let next = s.get(i + 1).copied();
        let position = match next {
            None => "조각 끝",
            Some(c) if c == ' ' || parts(c).is_none() => "어절 끝",
            Some(_) => "그 밖",
        };
        let context = match slot {
            "종" => match next.map(parts) {
                None => "조각 끝".to_owned(),
                Some(None) => "어절 끝".to_owned(),
                Some(Some(p)) => if p[0] == "ㅇ" { "모음" } else { "자음" }.to_owned(),
            },
            "초" => match i.checked_sub(1).map(|j| parts(s[j])) {
                None => "조각 시작".to_owned(),
                Some(None) => "어절 시작".to_owned(),
                Some(Some(p)) => format!("받침 {}", p[2]),
            },
            _ => "-".to_owned(),
        };
        let open = match slot {
            "종" => "조각 끝",
            "초" => "조각 시작",
            _ => &context,
        };
        let dim = rules[0].0.as_str();
        for (c, p) in [(context.as_str(), position), (&context, "조각 끝"), (open, position), (open, "조각 끝")] {
            let value = match dim {
                "문맥" => c.to_owned(),
                "위치" => p.to_owned(),
                _ => format!("{c}/{p}"),
            };
            if let Some(rule) = rules.iter().find(|r| r.1 == value) {
                return Some(&rule.2);
            }
        }
        None
    }

    /// 띄우기가 놀라움이 큰 자리인가
    fn surprising_split(&self, cache: &Cache<'_>, s: &str, picks: &[Pick], k: usize) -> bool {
        let out = chars(&applied(s, &edits_of(picks)));
        let e = &picks[k].edit;
        let shift: isize = picks
            .iter()
            .enumerate()
            .filter(|(j, p)| *j != k && p.edit.end <= e.start)
            .map(|(_, p)| delta(&p.edit))
            .sum();
        let q = (e.start as isize + shift) as usize;
        if out.get(q) != Some(&' ') {
            return false;
        }
        let mut a = out[..q].iter().rposition(|&c| c == ' ' || c == '\n').map_or(0, |p| p + 1);
        while a < q && FEAT_PUNCT.contains(out[a]) {
            a += 1;
        }
        let joined = text(&out);
        let computed;
        let bits = match cache.pb.get(&joined) {
            Some(b) => b,
            None => {
                computed = Prefix::new(&self.model, s).score(&[&joined]).remove(0);
                &computed
            }
        };
        let mut nll = Vec::new();
        let mut at = 0;
        for c in &out {
            nll.push(bits[at..at + c.len_utf8()].iter().map(|&b| f64::from(b)).sum::<f64>());
            at += c.len_utf8();
        }
        let round = |v: f64| (v * 1000.0).round_ties_even() / 1000.0;
        let left = &nll[a..q];
        round(nll[q]) >= M1B_SP && round(left.iter().sum::<f64>() / left.len().max(1) as f64) >= M1B_AVG_L
    }

    fn revert(&self, cache: &mut Cache<'_>, source: &str, out: &str, mut passes: Passes) -> String {
        let mut pairs = self.b_pairs.clone();
        for layer in 0..3 {
            let mut added = HashSet::new();
            let mut next = Vec::with_capacity(passes.len());
            for (s, picks) in &passes {
                let c = chars(s);
                let mut marked = picks.clone();
                for (k, p) in picks.iter().enumerate() {
                    let edit = &p.edit;
                    let pair = (text(&c[edit.start..edit.end]), edit.text.clone());
                    let relabel = format!("패턴 {}→{}", pair.0, pair.1);
                    let pattern = p.label.strip_prefix("패턴 ").and_then(|l| l.split_once('→'));
                    match layer {
                        0 => {
                            if let Some((a, b)) = pattern
                                && !pairs.contains(&(a.to_owned(), b.to_owned()))
                                && REV7.contains(&(a, b))
                            {
                                added.insert(pair);
                                marked[k].label = relabel;
                            }
                        }
                        1 => {
                            if p.label.ends_with("띄우기") && edit.start == edit.end && edit.text == " " {
                                if self.surprising_split(cache, s, picks, k) {
                                    added.insert((SPACE_PAIR.0.to_owned(), SPACE_PAIR.1.to_owned()));
                                    marked[k].label = SPACE_LABEL.to_owned();
                                }
                            } else if let Some((a, b)) = pattern {
                                let digits = |x: &str| x.chars().filter(char::is_ascii_digit).count();
                                if digits(&pair.0) > digits(&pair.1)
                                    && pair.1.chars().any(|x| ('가'..='힣').contains(&x))
                                    && !pairs.contains(&(a.to_owned(), b.to_owned()))
                                {
                                    added.insert(pair);
                                    marked[k].label = relabel;
                                }
                            }
                        }
                        _ => {
                            if p.label == "자모"
                                && edit.end == edit.start + 1
                                && edit.text.chars().next().is_some_and(|v| self.jamo_use(&c, edit.start, v) == Some("B"))
                            {
                                added.insert(pair);
                                marked[k].label = relabel;
                            }
                        }
                    }
                }
                next.push((s.clone(), marked));
            }
            pairs.extend(added);
            passes = next;
        }
        self.revert_positions(source, out, &passes, &pairs)
    }

    fn revert_positions(&self, source: &str, out: &str, passes: &Passes, pairs: &HashSet<(String, String)>) -> String {
        let whole = || self.revert_split(source, out, passes, pairs);
        let mut targets: Vec<(usize, (String, String), String, String)> = Vec::new();
        for (p, (s, picks)) in passes.iter().enumerate() {
            let c = chars(s);
            for (k, pick) in picks.iter().enumerate() {
                let Some(pair) = pattern_pair(&pick.label).filter(|x| pairs.contains(x)) else { continue };
                let e = &pick.edit;
                let shift: isize = picks
                    .iter()
                    .enumerate()
                    .filter(|(j, f)| *j != k && f.edit.end <= e.start)
                    .map(|(_, f)| delta(&f.edit))
                    .sum();
                let mut at = (e.start as isize + shift) as usize;
                let length = e.text.chars().count();
                for (_, later) in &passes[p + 1..] {
                    if later.iter().any(|f| f.edit.start < at + length && f.edit.end > at) {
                        return whole();
                    }
                    let mut moved = 0isize;
                    for f in later {
                        if f.edit.end <= at {
                            moved += delta(&f.edit);
                        } else if f.edit.start < at && at < f.edit.end {
                            return whole();
                        }
                    }
                    at = (at as isize + moved) as usize;
                }
                targets.push((at, pair, e.text.clone(), text(&c[e.start..e.end])));
            }
        }
        if targets.is_empty() {
            return out.to_owned();
        }
        targets.sort_by_key(|t| std::cmp::Reverse(t.0));
        let mut result = chars(out);
        for (at, pair, replacement, original) in targets {
            let end = at + replacement.chars().count();
            if result.get(at..end) != Some(&chars(&replacement)[..]) {
                return whole();
            }
            let mut x = original.clone();
            if self.split.contains_key(&pair)
                && let Some(y) = split_context(&original, &replacement, "")
            {
                x = y;
            }
            result.splice(at..end, x.chars());
        }
        text(&result)
    }

    /// 원문↔출력 차이 단위로 되돌린다
    fn revert_split(&self, source: &str, out: &str, passes: &Passes, pairs: &HashSet<(String, String)>) -> String {
        let mut spans = Vec::new();
        for (p, (_, picks)) in passes.iter().enumerate() {
            for pick in picks {
                let Some(pair) = pattern_pair(&pick.label).filter(|x| pairs.contains(x)) else { continue };
                let (mut a, mut b) = (pick.edit.start, pick.edit.end);
                for (_, earlier) in passes[..p].iter().rev() {
                    (a, b) = (map_back(a, earlier, false), map_back(b, earlier, true));
                }
                spans.push((a, b, pair));
            }
        }
        if spans.is_empty() {
            return out.to_owned();
        }
        let (src, new) = (chars(source), chars(out));
        let mut result = String::new();
        for (equal, a1, a2, b1, b2) in opcodes(&src, &new) {
            let mut segment = text(&new[b1..b2]);
            let hits: Vec<&(String, String)> = spans
                .iter()
                .filter(|(x, y, _)| (a1 < *y && *x < a2) || (a1 == a2 && *x <= a1 && a1 <= *y) || (x == y && a1 <= *x && *x <= a2))
                .map(|s| &s.2)
                .collect();
            let original = text(&src[a1..a2]);
            let spaces_only = original.trim().is_empty() && segment.trim().is_empty();
            if equal || hits.is_empty() || (spaces_only && hits.iter().all(|h| space_neutral(&h.0, &h.1) || self.split.contains_key(*h))) {
                result.push_str(&segment);
                continue;
            }
            let mut ok = true;
            for hit in hits {
                let (a, b) = hit;
                let (x, y) = if space_neutral(a, b) {
                    (a.trim(), b.trim())
                } else if let Some(s) = self.split.get(hit) {
                    (s.trim(), b.trim())
                } else {
                    (a.as_str(), b.as_str())
                };
                if !y.is_empty() && segment.contains(y) {
                    segment = segment.replacen(y, x, 1);
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && segment.replace(' ', "") == original.replace(' ', "") {
                result.push_str(&segment);
            } else {
                result.push_str(&original);
            }
        }
        result
    }

    /// 한 줄(줄바꿈 제외) 교정. 조각이 끝날 때마다 done에 지금까지의 글을 알려 준다.
    pub fn correct_line(&self, line: &str, mut second: impl FnMut(&str) -> anyhow::Result<String>, mut done: impl FnMut(&str)) -> anyhow::Result<String> {
        let line = space_neun(line);
        if line.trim().is_empty() {
            return Ok(line);
        }
        let lead = &line[..line.len() - line.trim_start().len()];
        let trail = &line[line.trim_end().len()..];
        let mut result = lead.to_owned();
        for (i, part) in split_sentences(line.trim()).iter().enumerate() {
            if i % 2 == 0 {
                let first = self.correct(part);
                let next = second(&first)?;
                result.push_str(&restore_symbols(&first, &next));
                done(&result);
            } else {
                result.push_str(part);
            }
        }
        result.push_str(trail);
        Ok(result)
    }
}

/// kecco 토크나이저(NFKC)가 읽으면서 바꾼 기호(㎡→m2, ①→1)를 원문 글자로 되돌린다.
/// 그 밖의 변경은 거르지 않고 제안으로 보여 준다. 받아들일지는 사용자가 정한다.
fn restore_symbols(before: &str, after: &str) -> String {
    if before == after {
        return after.to_owned();
    }
    // 원문을 NFKC로 풀면서, 기호마다 풀린 글의 어느 구간이 됐는지 적는다
    let mut read = Vec::new();
    let mut symbols = Vec::new();
    for c in before.chars() {
        let start = read.len();
        read.extend(std::iter::once(c).nfkc());
        if read[start..] != [c] {
            symbols.push((start, read.len(), c));
        }
    }
    let out = chars(after);
    let ops = opcodes(&read, &out);
    let mut result = String::new();
    let mut at = 0;
    for (start, end, c) in symbols {
        // 풀린 글자가 모두 그대로인 한 구간에 있을 때만 그 자리를 원문 기호로 바꾼다
        let Some(op) = ops.iter().find(|o| o.0 && o.1 <= start && end <= o.2) else { continue };
        let (from, to) = (op.3 + start - op.1, op.3 + end - op.1);
        result.extend(&out[at..from]);
        result.push(c);
        at = to;
    }
    result.extend(&out[at..]);
    result
}

/// 문장 부호 자리마다 나눈다: [문장, 구분자, 문장, ...] (이어 붙이면 원문)
pub fn sentences(text_in: &str) -> Vec<String> {
    let s = chars(text_in);
    let mut out = Vec::new();
    let mut lo = 0;
    for (i, j) in cuts(&s, 0, s.len()) {
        out.push(text(&s[lo..i]));
        out.push(text(&s[i..j]));
        lo = j;
    }
    out.push(text(&s[lo..]));
    out
}

fn delta(e: &Edit) -> isize {
    e.text.chars().count() as isize - (e.end - e.start) as isize
}

fn map_back(p: usize, picks: &[Pick], end: bool) -> usize {
    let mut order: Vec<&Edit> = picks.iter().map(|x| &x.edit).collect();
    order.sort_by_key(|e| (e.start, e.end));
    let p = p as isize;
    let mut shift = 0;
    for e in order {
        let start = e.start as isize + shift;
        if p < start {
            break;
        }
        if p <= start + e.text.chars().count() as isize {
            return if end { e.end } else { e.start };
        }
        shift += delta(e);
    }
    (p - shift).max(0) as usize
}

fn pattern_pair(label: &str) -> Option<(String, String)> {
    let (a, b) = label.strip_prefix("패턴 ")?.split_once('→')?;
    Some((a.to_owned(), b.to_owned()))
}

fn space_neutral(a: &str, b: &str) -> bool {
    let count = |s: &str| s.matches(' ').count();
    count(a) == count(b) && a.starts_with(' ') == b.starts_with(' ') && a.ends_with(' ') == b.ends_with(' ')
}

/// (a→b)를 '글자 바꾸기 + 공백 넣기'로 나눈 되돌림 꼴
fn split_line(a: &str, b: &str) -> Option<String> {
    if space_neutral(a, b) || a.replace(' ', "") == b.replace(' ', "") {
        return None;
    }
    let (ca, cb) = (chars(a), chars(b));
    let ops = opcodes(&ca, &cb);
    let mut out = String::new();
    for (n, &(equal, a1, a2, b1, b2)) in ops.iter().enumerate() {
        let (sa, sb) = (text(&ca[a1..a2]), text(&cb[b1..b2]));
        if equal {
            out.push_str(&sa);
            continue;
        }
        if sa.trim().is_empty() && sb.trim().is_empty() {
            let inside = 0 < a1 && a1 < ca.len() && ca[a1 - 1] != ' ' && ca[a1] != ' ';
            if inside && n > 0 && ops[n - 1].0 && ops.get(n + 1).is_some_and(|o| !o.0) {
                return None;
            }
            out.push_str(&sb);
            continue;
        }
        if sb.trim().contains(' ') || sa.trim().contains(' ') {
            return None;
        }
        let lead = &sb[..sb.len() - sb.trim_start().len()];
        let trail = &sb[sb.trim_end().len()..];
        if !lead.is_empty() && a1 > 0 && ca[a1 - 1] != ' ' && !sa.starts_with(' ') {
            return None;
        }
        out.push_str(lead);
        out.push_str(sa.trim());
        out.push_str(trail);
    }
    (out.replace(' ', "") == a.replace(' ', "")).then_some(out)
}

fn split_context(a: &str, b: &str, left: &str) -> Option<String> {
    let (ca, cb) = (chars(a), chars(b));
    let e = span(&ca, &cb);
    let tail = ca.len() - e.end;
    let context: String = if e.start > 0 { ca[e.start - 1].to_string() } else { left.chars().last().map(String::from).unwrap_or_default() };
    let first = context.clone() + &text(&ca[e.start..e.end]);
    let second = context.clone() + &text(&cb[e.start..cb.len() - tail]);
    let x = split_line(&first, &second)?;
    Some(text(&ca[..e.start]) + &x[context.len()..] + &text(&ca[e.end..]))
}

/// '하는거' → '하는 거'
fn space_neun(line: &str) -> String {
    let c = chars(line);
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if ('가'..='힣').contains(&c[i]) && c.get(i + 1) == Some(&'는') && c.get(i + 2) == Some(&'거') {
            out.extend([c[i], '는', ' ', '거']);
            i += 3;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// 문장 부호 덩어리 자리: (조각 끝, 구분자 끝). 위치는 글자 단위.
fn cuts(s: &[char], lo: usize, hi: usize) -> Vec<(usize, usize)> {
    let member = |c: char| SPLIT_PUNCT.contains(c) || c.is_whitespace();
    let mut out = Vec::new();
    let mut a = lo;
    while a < hi {
        if !member(s[a]) {
            a += 1;
            continue;
        }
        let b = (a..hi).find(|&i| !member(s[i])).unwrap_or(hi);
        if let Some(last) = (a..b).rev().find(|&i| SPLIT_PUNCT.contains(s[i])) {
            let end = last + 1;
            let has_text = s[lo..end].iter().any(|&c| !SPLIT_PUNCT.contains(c) && !c.is_whitespace());
            let has_rest = s[b..].iter().any(|c| !c.is_whitespace());
            let number = !s[a..b].iter().any(|c| c.is_whitespace())
                && a > 0
                && b < s.len()
                && s[a - 1].is_ascii_digit()
                && s[b].is_ascii_digit();
            if has_text && has_rest && !number {
                out.push((end, b));
            }
        }
        a = b;
    }
    out
}

/// [조각, 구분자, 조각, ...] (이어 붙이면 원문). 조각은 SPLIT_LIMIT 바이트 이하.
fn split_sentences(core: &str) -> Vec<String> {
    let s = chars(core);
    let n = s.len();
    let bytes = |a: usize, b: usize| s[a..b].iter().map(|c| c.len_utf8()).sum::<usize>();
    let mut out = Vec::new();
    let mut lo = 0;
    while lo < n {
        if bytes(lo, n) <= SPLIT_LIMIT {
            for (i, j) in cuts(&s, lo, n) {
                out.push(text(&s[lo..i]));
                out.push(text(&s[i..j]));
                lo = j;
            }
            out.push(text(&s[lo..]));
            return out;
        }
        let mut window = lo;
        while window < n && bytes(lo, window + 1) <= SPLIT_LIMIT {
            window += 1;
        }
        // 문장 부호가 있으면 문장마다 자른다(결과를 문장 단위로 먼저 보여 주기 위해)
        let mut cut = cuts(&s, lo, window).first().copied();
        if cut.is_none() {
            let limit = (window + 1).min(n);
            let mut a = lo;
            while a < limit {
                if !s[a].is_whitespace() {
                    a += 1;
                    continue;
                }
                let b = (a..limit).find(|&i| !s[i].is_whitespace()).unwrap_or(limit);
                if s[lo..a].iter().any(|c| !c.is_whitespace()) && s[b..].iter().any(|c| !c.is_whitespace()) {
                    cut = Some((a, b));
                }
                a = b;
            }
        }
        let cut = cut.filter(|c| c.0 <= window).unwrap_or((window, window));
        out.push(text(&s[lo..cut.0]));
        out.push(text(&s[cut.0..cut.1]));
        lo = cut.1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::restore_symbols;

    #[test]
    fn restores_symbols_changed_by_the_tokenizer() {
        for (before, read) in [
            ("교실 넓이 20㎡를 구함.", "교실 넓이 20m2를 구함."),
            ("부피 50㎖, 질량 3㎏, 길이 10㎝", "부피 50ml, 질량 3kg, 길이 10cm"),
            ("① 가설 ② 실험", "1 가설 2 실험"),
            ("½ah", "1⁄2ah"),
            ("25℃", "25°C"),
            ("Ⅱ단원", "II단원"),
        ] {
            assert_eq!(restore_symbols(before, read), before);
        }
    }

    #[test]
    fn restores_at_the_symbol_position_only() {
        for (before, read) in [
            ("1학기에 ① 가설 ② 검증 단계를 정리함.", "1학기에 1 가설 2 검증 단계를 정리함."),
            ("2학년 때 x² 그래프를 그림.", "2학년 때 x2 그래프를 그림."),
            ("10cm 막대와 5㎝ 막대를 비교함.", "10cm 막대와 5cm 막대를 비교함."),
            ("3개 조 중 ③조에서 발표함.", "3개 조 중 3조에서 발표함."),
        ] {
            assert_eq!(restore_symbols(before, read), before);
            assert_eq!(restore_symbols(before, before), before);
        }
    }

    #[test]
    fn keeps_every_other_change() {
        for (before, after) in [("능력이 뛰어남ㅁ.", "능력이 뛰어남."), ("20㎡를 조사햇음", "20㎡를 조사했음")] {
            assert_eq!(restore_symbols(before, &after.replace('㎡', "m2")), after);
        }
    }
}
