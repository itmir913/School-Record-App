//! 문장 채점: 바이트별 비트. 여러 줄이 같은 앞부분을 가지면 한 번만 계산한다.

use crate::neospike::{NeoSpike, State};
use rayon::prelude::*;

const BOS: u8 = 10;
const VOCAB: usize = 256;

/// logits → 바이트별 log2 확률 (제자리)
fn log2_softmax(logits: &mut [f32]) {
    for row in logits.chunks_exact_mut(VOCAB) {
        let max = row.iter().fold(f32::MIN, |m, &v| m.max(v));
        let sum = row.iter().map(|v| (v - max).exp()).sum::<f32>().ln() + max;
        row.iter_mut().for_each(|v| *v = (*v - sum) / std::f32::consts::LN_2);
    }
}

/// 입력을 state에 이어 읽고, 각 위치에서 targets를 맞히는 비트
fn bits(model: &NeoSpike, state: &mut State, inputs: &[u8], targets: &[u8]) -> Vec<f32> {
    if inputs.is_empty() {
        return Vec::new();
    }
    let mut logits = model.extend(state, inputs);
    log2_softmax(&mut logits);
    targets.iter().enumerate().map(|(i, &t)| -logits[i * VOCAB + t as usize]).collect()
}

fn common(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

/// 정렬된 줄들: 다음 줄과 같은 앞부분에서 상태를 남겨 둔다
fn score_sorted(model: &NeoSpike, rows: &[(usize, &str)]) -> Vec<(usize, Vec<f32>)> {
    // (읽은 글자 수, 상태, 거기까지의 비트)
    let mut stack: Vec<(usize, State, Vec<f32>)> = vec![(0, State::default(), Vec::new())];
    let mut out = Vec::with_capacity(rows.len());
    let mut previous: &[u8] = &[];
    for (k, &(index, row)) in rows.iter().enumerate() {
        let row = row.as_bytes();
        let shared = common(previous, row);
        while stack.last().is_some_and(|top| top.0 > shared) {
            stack.pop();
        }
        let inputs: Vec<u8> = std::iter::once(BOS).chain(row.iter().copied()).take(row.len()).collect();
        let next = rows.get(k + 1).map_or(0, |r| common(row, r.1.as_bytes()));
        let (mut at, mut state, mut done) = match stack.last() {
            Some((n, s, b)) => (*n, s.clone(), b.clone()),
            None => (0, State::default(), Vec::new()),
        };
        if next > at {
            done.extend(bits(model, &mut state, &inputs[at..next], &row[at..next]));
            at = next;
            stack.push((at, state.clone(), done.clone()));
        }
        done.extend(bits(model, &mut state, &inputs[at..], &row[at..]));
        out.push((index, done));
        previous = row;
    }
    out
}

/// 줄마다 바이트별 비트 (입력 순서대로)
pub fn score(model: &NeoSpike, rows: &[&str]) -> Vec<Vec<f32>> {
    let mut sorted: Vec<(usize, &str)> = rows.iter().copied().enumerate().collect();
    sorted.sort_by_key(|r| r.1);
    let per_thread = sorted.len().div_ceil(rayon::current_num_threads()).max(1);
    let mut out = vec![Vec::new(); rows.len()];
    let scored: Vec<_> = sorted.par_chunks(per_thread).flat_map(|c| score_sorted(model, c)).collect();
    for (i, b) in scored {
        out[i] = b;
    }
    out
}

/// 한 줄의 위치별 log2 확률표 (바이트 수 × 256)
pub fn log_probs(model: &NeoSpike, row: &str) -> Vec<f32> {
    let inputs: Vec<u8> = std::iter::once(BOS).chain(row.bytes()).take(row.len()).collect();
    let mut logits = model.logits(&inputs);
    log2_softmax(&mut logits);
    logits
}

/// 긴 글의 국소 채점: 원문의 앞부분 상태에서 창만 계산한다
pub struct Local<'a> {
    model: &'a NeoSpike,
    /// ids[..16k]까지 읽은 상태
    states: Vec<State>,
    ids: Vec<u8>,
}

pub const STEP: usize = 16;

impl<'a> Local<'a> {
    pub fn new(model: &'a NeoSpike, text: &str) -> Self {
        let ids: Vec<u8> = std::iter::once(BOS).chain(text.bytes()).collect();
        let mut state = State::default();
        let mut states = vec![state.clone()];
        for chunk in ids.chunks_exact(STEP) {
            model.extend(&mut state, chunk);
            states.push(state.clone());
        }
        Self { model, states, ids }
    }

    pub fn ids(&self) -> &[u8] {
        &self.ids
    }

    /// (경계 b, 입력, 맞힐 바이트)마다 위치별 비트. b는 STEP의 배수다.
    pub fn bits(&self, rows: &[(usize, Vec<u8>, Vec<u8>)]) -> Vec<Vec<f32>> {
        rows.par_iter()
            .map(|(b, inputs, targets)| bits(self.model, &mut self.states[b / STEP].clone(), inputs, targets))
            .collect()
    }
}
