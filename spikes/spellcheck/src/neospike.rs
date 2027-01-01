//! neospike-ko-gec의 순전파 이식 (원본 check.py, Apache-2.0, 저작권 Daniel-Heo).
//! 원본의 청크 계산 대신 같은 점화식을 글자마다 순서대로 푼다.

use anyhow::{Context, Result};
use candle_core::quantized::{GgmlDType, QMatMul, QTensor};
use candle_core::{DType, Device, Module, Tensor};
use std::collections::HashMap;

/// 계산한 위치 수와 호출 수 (계측)
pub static POSITIONS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
pub static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

const D: usize = 512;
const LAYERS: usize = 16;
const HEADS: usize = 8;
const DH: usize = D / HEADS;
const FEATURES: usize = 64;
const KERNEL: usize = 4;
const HIDDEN: usize = 4 * D;
const TOPK: usize = HIDDEN / 8;
const VOCAB: usize = 256;

/// 가중치(out × cols). NEO_Q8=1이면 Q8_0으로 곱한다.
enum Weight {
    F32(Vec<f32>),
    Q8(QMatMul),
}

impl Weight {
    fn new(w: Vec<f32>, out: usize, cols: usize) -> Result<Self> {
        if std::env::var_os("NEO_Q8").is_none() {
            return Ok(Self::F32(w));
        }
        let t = Tensor::from_vec(w, (out, cols), &Device::Cpu)?;
        let q = QTensor::quantize(&t, GgmlDType::Q8_0)?;
        Ok(Self::Q8(QMatMul::from_qtensor(q)?))
    }

    fn mul(&self, x: &[f32], rows: usize, cols: usize, out: usize) -> Vec<f32> {
        match self {
            Self::F32(w) => linear(x, w, rows, cols, out),
            Self::Q8(q) => Tensor::from_slice(x, (rows, cols), &Device::Cpu)
                .and_then(|x| q.forward(&x))
                .and_then(|y| y.flatten_all()?.to_vec1())
                .expect("Q8 행렬곱의 모양은 불러올 때 정해진다"),
        }
    }
}

struct Block {
    n1: Vec<f32>,
    n2: Vec<f32>,
    conv_w: Vec<f32>,
    conv_b: Vec<f32>,
    qkv: Weight,
    ab_w: Vec<f32>,
    ab_b: Vec<f32>,
    a_log: Vec<f32>,
    gate: Weight,
    onorm: Vec<f32>,
    out: Weight,
    log_scale: Vec<f32>,
    omega: Vec<f32>,
    up_w: Weight,
    up_b: Vec<f32>,
    down: Vec<f32>,
}

/// 한 층이 앞부분에서 물려받는 것: 합성곱의 직전 입력과 delta rule 상태
#[derive(Clone)]
struct Past {
    conv: Vec<f32>,
    delta: Vec<f32>,
}

/// 지금까지 읽은 앞부분. 복제해 두면 같은 앞부분을 다시 계산하지 않는다.
#[derive(Clone)]
pub struct State(Vec<Past>);

impl Default for State {
    fn default() -> Self {
        let past = Past { conv: vec![0.0; (KERNEL - 1) * D], delta: vec![0.0; HEADS * FEATURES * DH] };
        Self(vec![past; LAYERS])
    }
}

pub struct NeoSpike {
    emb: Vec<f32>,
    norm: Vec<f32>,
    blocks: Vec<Block>,
}

/// 행 우선 (rows × cols) → (cols × rows)
fn transpose(m: &[f32], rows: usize, cols: usize) -> Vec<f32> {
    (0..cols).flat_map(|c| (0..rows).map(move |r| m[r * cols + c])).collect()
}

/// x(rows × cols) · w^T. w는 (out × cols) 행 우선.
fn linear(x: &[f32], w: &[f32], rows: usize, cols: usize, out: usize) -> Vec<f32> {
    assert!(x.len() == rows * cols && w.len() == out * cols);
    let mut c = vec![0.0f32; rows * out];
    // SAFETY: 위에서 길이를 확인했고, 보폭이 그 크기 안을 가리킨다. 코어 분산은 rayon 풀을 따른다.
    unsafe {
        gemm::gemm(
            rows, out, cols,
            c.as_mut_ptr(), 1, out as isize, false,
            x.as_ptr(), 1, cols as isize,
            w.as_ptr(), cols as isize, 1,
            0.0, 1.0, false, false, false,
            gemm::Parallelism::Rayon(0),
        );
    }
    c
}

fn rms(x: &mut [f32], w: &[f32]) {
    for row in x.chunks_exact_mut(w.len()) {
        let mean = row.iter().map(|v| v * v).sum::<f32>() / w.len() as f32;
        let scale = (mean + 1e-6).sqrt().recip();
        row.iter_mut().zip(w).for_each(|(v, w)| *v *= scale * w);
    }
}

impl NeoSpike {
    pub fn load(path: &str) -> Result<Self> {
        let mut tensors: HashMap<String, Tensor> = candle_core::safetensors::load(path, &Device::Cpu)?;
        let mut take = |name: &str| -> Result<Vec<f32>> {
            let t = tensors.remove(name).with_context(|| format!("가중치가 없다: {name}"))?;
            Ok(t.to_dtype(DType::F32)?.flatten_all()?.to_vec1()?)
        };
        let mut blocks = Vec::new();
        for i in 0..LAYERS {
            let mut get = |n: &str| take(&format!("blocks.{i}.{n}"));
            blocks.push(Block {
                n1: get("n1.weight")?,
                n2: get("n2.weight")?,
                conv_w: get("attn.conv.conv.weight")?,
                conv_b: get("attn.conv.conv.bias")?,
                qkv: Weight::new(get("attn.qkv.weight")?, 3 * D, D)?,
                ab_w: get("attn.ab.weight")?,
                ab_b: get("attn.ab.bias")?,
                a_log: get("attn.A_log")?,
                gate: Weight::new(get("attn.gate.weight")?, D, D)?,
                onorm: get("attn.onorm.weight")?,
                out: Weight::new(get("attn.out.weight")?, D, D)?,
                log_scale: get("attn.log_scale")?,
                omega: get("attn.omega")?,
                up_w: Weight::new(get("ffn.up.weight")?, HIDDEN, D)?,
                up_b: get("ffn.up.bias")?,
                down: transpose(&get("ffn.down.weight")?, D, HIDDEN),
            });
        }
        Ok(Self { emb: take("emb.weight")?, norm: take("norm.weight")?, blocks })
    }

    /// 글자(바이트)열 → 위치마다 다음 바이트의 logits (길이 × 256)
    pub fn logits(&self, ids: &[u8]) -> Vec<f32> {
        self.extend(&mut State::default(), ids)
    }

    /// state 뒤에 ids를 이어 읽는다. 돌려주는 것은 ids 위치의 logits다.
    pub fn extend(&self, state: &mut State, ids: &[u8]) -> Vec<f32> {
        self.extend_batch(&mut [state], &[ids])
    }

    /// 여러 줄을 한 번에 이어 읽는다(행렬곱을 묶는다). 돌려주는 logits는 줄 순서로 이어 붙인 것이다.
    pub fn extend_batch(&self, states: &mut [&mut State], rows: &[&[u8]]) -> Vec<f32> {
        let lens: Vec<usize> = rows.iter().map(|r| r.len()).collect();
        let ids = rows.concat();
        let t = ids.len();
        POSITIONS.fetch_add(t, std::sync::atomic::Ordering::Relaxed);
        CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut x: Vec<f32> = ids
            .iter()
            .flat_map(|&i| &self.emb[i as usize * D..(i as usize + 1) * D])
            .copied()
            .collect();
        for (n, b) in self.blocks.iter().enumerate() {
            let mut h = x.clone();
            rms(&mut h, &b.n1);
            let mut pasts: Vec<&mut Past> = states.iter_mut().map(|s| &mut s.0[n]).collect();
            let a = b.attention(&h, &lens, &mut pasts);
            x.iter_mut().zip(a).for_each(|(x, a)| *x += a);
            let mut h = x.clone();
            rms(&mut h, &b.n2);
            let f = b.feed_forward(&h, t);
            x.iter_mut().zip(f).for_each(|(x, f)| *x += f);
        }
        rms(&mut x, &self.norm);
        linear(&x, &self.emb, t, D, VOCAB)
    }
}

impl Block {
    fn attention(&self, x: &[f32], lens: &[usize], pasts: &mut [&mut Past]) -> Vec<f32> {
        let t: usize = lens.iter().sum();
        // 인과 채널별 합성곱
        let mut u = vec![0.0f32; t * D];
        let mut at = 0;
        for (&len, past) in lens.iter().zip(pasts.iter_mut()) {
            let mut padded = std::mem::take(&mut past.conv);
            padded.extend_from_slice(&x[at * D..(at + len) * D]);
            for step in 0..len {
                for c in 0..D {
                    let mut v = self.conv_b[c];
                    for j in 0..KERNEL {
                        v += self.conv_w[c * KERNEL + j] * padded[(step + j) * D + c];
                    }
                    u[(at + step) * D + c] = v;
                }
            }
            past.conv = padded.split_off(len * D);
            at += len;
        }
        let qkv = self.qkv.mul(&u, t, D, 3 * D);
        let gates = linear(x, &self.ab_w, t, D, HEADS);
        let mut o = vec![0.0f32; t * D];
        for h in 0..HEADS {
            let q = self.features(&qkv, t, h, 0);
            let k = self.features(&qkv, t, h, D);
            let rate = self.a_log[h].exp();
            let owner = lens.iter().enumerate().flat_map(|(i, &len)| std::iter::repeat_n(i, len));
            for (step, i) in owner.enumerate() {
                let state = &mut pasts[i].delta[h * FEATURES * DH..(h + 1) * FEATURES * DH];
                let z = gates[step * HEADS + h] + self.ab_b[h];
                let delta = if z > 20.0 { z } else { z.exp().ln_1p() };
                let alpha = (-delta * rate).exp();
                let beta = -(-delta).exp_m1();
                let k = &k[step * FEATURES..(step + 1) * FEATURES];
                let q = &q[step * FEATURES..(step + 1) * FEATURES];
                let v = &qkv[step * 3 * D + 2 * D + h * DH..][..DH];
                // S = αS + k uᵀ,  u = β(v − α Sᵀk)
                let mut old = [0.0f32; DH];
                for (row, &k) in state.chunks_exact(DH).zip(k) {
                    old.iter_mut().zip(row).for_each(|(o, s)| *o += k * s);
                }
                let mut update = [0.0f32; DH];
                for ((u, v), old) in update.iter_mut().zip(v).zip(old) {
                    *u = beta * (v - alpha * old);
                }
                let out = &mut o[step * D + h * DH..][..DH];
                for ((row, &k), &q) in state.chunks_exact_mut(DH).zip(k).zip(q) {
                    for ((s, u), out) in row.iter_mut().zip(update).zip(out.iter_mut()) {
                        *s = alpha * *s + k * u;
                        *out += *s * q;
                    }
                }
                rms(out, &self.onorm);
            }
        }
        let gate = self.gate.mul(x, t, D, D);
        o.iter_mut().zip(gate).for_each(|(o, g)| *o *= g / (1.0 + (-g).exp()));
        self.out.mul(&o, t, D, D)
    }

    /// FAVOR 특징 (t × FEATURES)
    fn features(&self, qkv: &[f32], t: usize, h: usize, offset: usize) -> Vec<f32> {
        let scale = self.log_scale[h].exp();
        let mut x = vec![0.0f32; t * DH];
        for (step, row) in x.chunks_exact_mut(DH).enumerate() {
            row.copy_from_slice(&qkv[step * 3 * D + offset + h * DH..][..DH]);
            let norm = row.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-12);
            row.iter_mut().for_each(|v| *v *= scale / norm);
        }
        let omega = &self.omega[h * FEATURES * DH..(h + 1) * FEATURES * DH];
        let mut proj = linear(&x, omega, t, DH, FEATURES);
        for row in proj.chunks_exact_mut(FEATURES) {
            let max = row.iter().fold(f32::MIN, |m, &v| m.max(2.0 * v));
            let sum = max + row.iter().map(|&v| (2.0 * v - max).exp()).sum::<f32>().ln();
            row.iter_mut().for_each(|v| *v = (*v - 0.5 * sum).exp());
        }
        proj
    }

    fn feed_forward(&self, x: &[f32], t: usize) -> Vec<f32> {
        let mut z = self.up_w.mul(x, t, D, HIDDEN);
        let mut scratch = vec![0.0f32; HIDDEN];
        for row in z.chunks_exact_mut(HIDDEN) {
            row.iter_mut().zip(&self.up_b).for_each(|(v, b)| *v = (*v + b).max(0.0));
            scratch.copy_from_slice(row);
            let (_, &mut kth, _) = scratch.select_nth_unstable_by(TOPK - 1, |a, b| b.total_cmp(a));
            row.iter_mut().for_each(|v| {
                if *v < kth {
                    *v = 0.0;
                }
            });
        }
        // 위치마다 TOPK개만 0이 아니므로 그 열만 더한다
        let mut out = vec![0.0f32; t * D];
        for (row, out) in z.chunks_exact(HIDDEN).zip(out.chunks_exact_mut(D)) {
            for (&a, column) in row.iter().zip(self.down.chunks_exact(D)) {
                if a != 0.0 {
                    out.iter_mut().zip(column).for_each(|(o, w)| *o += a * w);
                }
            }
        }
        out
    }
}
