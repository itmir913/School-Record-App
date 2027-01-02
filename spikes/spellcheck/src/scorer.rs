//! 문장 채점: 바이트별 비트. 같은 앞부분은 한 번만 계산하고 갈라지는 곳부터 코어에 나눈다.

use crate::neospike::{NeoSpike, State};
use rayon::prelude::*;
use std::collections::BTreeMap;
use std::sync::Arc;

const BOS: u8 = 10;
const VOCAB: usize = 256;
pub const STEP: usize = 16;

/// logits → 바이트별 log2 확률 (제자리)
fn log2_softmax(logits: &mut [f32]) {
    for row in logits.chunks_exact_mut(VOCAB) {
        let max = row.iter().fold(f32::MIN, |m, &v| m.max(v));
        let sum = row.iter().map(|v| (v - max).exp()).sum::<f32>().ln() + max;
        row.iter_mut().for_each(|v| *v = (*v - sum) / std::f32::consts::LN_2);
    }
}

/// 이어 읽을 줄 하나: (번호, seq). seq[..n]을 읽고 seq[1..=n]을 맞힌다 (n = seq.len() - 1)
type Row<'a> = (usize, &'a [u8]);

/// state는 seq[..depth]를 읽은 상태다(줄 모두에 공통)
struct Job<'a> {
    state: Arc<State>,
    depth: usize,
    rows: Vec<Row<'a>>,
}

/// 한 번에 꺼내는 가지 수 (상태 하나가 약 2MB라 제한한다)
const JOBS: usize = 96;

/// depth의 글자가 같은 줄끼리 가지를 만든다
fn branch<'a>(state: Arc<State>, depth: usize, mut rows: Vec<Row<'a>>, jobs: &mut Vec<Job<'a>>) {
    rows.retain(|r| r.1.len() > depth + 1);
    rows.sort_by_key(|r| r.1);
    for group in rows.chunk_by(|a, b| a.1[depth] == b.1[depth]) {
        jobs.push(Job { state: state.clone(), depth, rows: group.to_vec() });
    }
}

/// 줄마다 시작 상태부터의 비트를 out에 이어 붙인다. 갈라지는 곳까지를 한 구간으로, 여러 구간을 묶어 계산한다.
fn tree(model: &NeoSpike, mut jobs: Vec<Job>, out: &mut [Vec<f32>]) {
    let threads = rayon::current_num_threads();
    while !jobs.is_empty() {
        let batch = jobs.split_off(jobs.len().saturating_sub(JOBS));
        // 구간의 끝: 모든 줄이 같은 데까지
        let mut parts: Vec<(usize, usize, Job)> = batch
            .into_iter()
            .map(|job| {
                let first = job.rows[0].1;
                let last = job.rows[job.rows.len() - 1].1;
                let common = first.iter().zip(last).take_while(|(a, b)| a == b).count();
                let longest = (0..job.rows.len()).max_by_key(|&i| job.rows[i].1.len()).unwrap_or(0);
                (common.min(job.rows[longest].1.len() - 1), longest, job)
            })
            .collect();
        // 코어마다 비슷한 글자 수로 나눠 담는다
        parts.sort_by_key(|p| std::cmp::Reverse(p.0 - p.2.depth));
        let mut bins: Vec<(usize, Vec<(usize, usize, Job)>)> = (0..threads).map(|_| (0, Vec::new())).collect();
        for part in parts {
            if let Some(bin) = bins.iter_mut().min_by_key(|b| b.0) {
                bin.0 += part.0 - part.2.depth;
                bin.1.push(part);
            }
        }
        let solved: Vec<_> = bins
            .into_par_iter()
            .filter(|(_, parts)| !parts.is_empty())
            .map(|(_, parts)| {
                let mut states: Vec<State> = parts.iter().map(|p| (*p.2.state).clone()).collect();
                let inputs: Vec<&[u8]> = parts.iter().map(|(end, longest, job)| &job.rows[*longest].1[job.depth..*end]).collect();
                let mut logits = model.extend_batch(&mut states.iter_mut().collect::<Vec<_>>(), &inputs);
                log2_softmax(&mut logits);
                (parts, states, logits)
            })
            .collect();
        for (parts, states, logits) in solved {
            let mut at = 0;
            for ((end, _, job), state) in parts.into_iter().zip(states) {
                let depth = job.depth;
                for &(index, seq) in &job.rows {
                    let upto = end.min(seq.len() - 1);
                    out[index].extend((depth..upto).map(|i| -logits[(at + i - depth) * VOCAB + seq[i + 1] as usize]));
                }
                at += end - depth;
                let more: Vec<Row> = job.rows.into_iter().filter(|r| r.1.len() - 1 > end).collect();
                if !more.is_empty() {
                    branch(Arc::new(state), end, more, &mut jobs);
                }
            }
        }
    }
}

/// 원문 하나를 읽어 둔 것. 이 원문과 앞부분이 같은 줄은 거기서 이어 계산한다.
pub struct Prefix<'a> {
    model: &'a NeoSpike,
    /// states[k]는 ids[..16k]까지 읽은 상태
    states: Vec<State>,
    ids: Vec<u8>,
    /// 위치별 log2 확률표 (바이트 수 × 256)
    pub log_probs: Vec<f32>,
}

impl<'a> Prefix<'a> {
    pub fn new(model: &'a NeoSpike, text: &str) -> Self {
        let ids: Vec<u8> = std::iter::once(BOS).chain(text.bytes()).collect();
        let mut state = State::default();
        let mut states = vec![state.clone()];
        let mut log_probs = Vec::new();
        for chunk in ids[..ids.len() - 1].chunks(STEP) {
            log_probs.extend(model.extend(&mut state, chunk));
            if chunk.len() == STEP {
                states.push(state.clone());
            }
        }
        log2_softmax(&mut log_probs);
        Self { model, states, ids, log_probs }
    }

    pub fn ids(&self) -> &[u8] {
        &self.ids
    }

    /// 줄마다 바이트별 비트 (입력 순서대로)
    pub fn score(&self, rows: &[&str]) -> Vec<Vec<f32>> {
        let seqs: Vec<Vec<u8>> = rows.iter().map(|r| std::iter::once(BOS).chain(r.bytes()).collect()).collect();
        let mut out = vec![Vec::new(); rows.len()];
        let mut starts: BTreeMap<usize, Vec<Row>> = BTreeMap::new();
        for (i, seq) in seqs.iter().enumerate() {
            let common = seq.iter().zip(&self.ids).take_while(|(a, b)| a == b).count();
            // 원문 상태는 그 앞의 입력이 같고 맞힐 글자가 남아 있어야 쓸 수 있다
            let k = (common.min(seq.len() - 1) / STEP).min(self.states.len() - 1);
            // 앞부분의 비트는 원문의 확률표에서 읽는다
            out[i] = (0..k * STEP).map(|p| -self.log_probs[p * VOCAB + seq[p + 1] as usize]).collect();
            starts.entry(k).or_default().push((i, seq));
        }
        let mut jobs = Vec::new();
        for (k, rows) in starts {
            branch(Arc::new(self.states[k].clone()), k * STEP, rows, &mut jobs);
        }
        tree(self.model, jobs, &mut out);
        out
    }

    /// (경계 b, 입력, 맞힐 바이트)마다 위치별 비트. b는 STEP의 배수다.
    pub fn windows(&self, rows: &[(usize, Vec<u8>, Vec<u8>)]) -> Vec<Vec<f32>> {
        let seqs: Vec<Vec<u8>> =
            rows.iter().map(|(_, inputs, targets)| inputs.iter().copied().chain(targets.last().copied()).collect()).collect();
        let mut starts: BTreeMap<usize, Vec<Row>> = BTreeMap::new();
        for (i, seq) in seqs.iter().enumerate() {
            starts.entry(rows[i].0).or_default().push((i, seq));
        }
        let mut out = vec![Vec::new(); rows.len()];
        let mut jobs = Vec::new();
        for (b, rows) in starts {
            branch(Arc::new(self.states[b / STEP].clone()), 0, rows, &mut jobs);
        }
        tree(self.model, jobs, &mut out);
        out
    }
}
