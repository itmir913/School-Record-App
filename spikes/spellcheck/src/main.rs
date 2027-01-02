//! kecco(T5) 이식 시험. 앱과 분리된 실험 코드다.
//!
//! spellcheck-spike quantize <모델 폴더> <out.gguf>
//! spellcheck-spike run <모델 폴더> <weights.safetensors|.gguf> <입력.txt> <출력.txt>

mod candidates;
mod constants;
mod decoder;
mod difflib;
mod scorer;
mod t5q;
mod rules;
mod neospike;

use anyhow::{Context, Result, bail};
use candle_core::quantized::{GgmlDType, QTensor, gguf_file};
use candle_core::{DType, Device, Tensor};
use rayon::prelude::*;
use candle_nn::VarBuilder;
use candle_transformers::models::{t5};
use std::path::Path;
use std::time::Instant;
use tokenizers::Tokenizer;

const PREFIX: &str = "문법 교정: ";
const MAX_LEN: usize = 256;

/// kecco에 한 번에 주는 입력의 토큰 상한. 출력 상한(MAX_LEN)보다 여유 있게 둔다.
const INPUT_LIMIT: usize = 192;

/// kecco용 토크나이저. 설정 파일의 자르기를 끈다(켜 두면 긴 입력의 뒤가 말없이 사라진다).
fn load_tokenizer(dir: &str) -> Result<Tokenizer> {
    let mut tok = Tokenizer::from_file(Path::new(dir).join("tokenizer.json")).map_err(anyhow::Error::msg)?;
    tok.with_truncation(None).map_err(anyhow::Error::msg)?;
    Ok(tok)
}

/// 글을 문장마다 kecco에 준다
fn second_pass(model: &mut Model, tok: &Tokenizer, s: &str) -> Result<String> {
    let mut out = String::new();
    for (i, part) in decoder::sentences(s).iter().enumerate() {
        match i % 2 {
            0 => out.push_str(&second_piece(model, tok, part)?),
            _ => out.push_str(part),
        }
    }
    Ok(out)
}

/// 상한을 넘는 문장은 원문을 둔다. 말 중간에서 나누면 모델이 문장을 지어내 마무리해 없던 말이 들어간다.
fn second_piece(model: &mut Model, tok: &Tokenizer, s: &str) -> Result<String> {
    if s.trim().is_empty() {
        return Ok(s.to_owned());
    }
    let enc = tok.encode(format!("{PREFIX}{s}"), true).map_err(anyhow::Error::msg)?;
    if enc.get_ids().len() > INPUT_LIMIT {
        eprintln!("warning: sentence too long for kecco, skipped");
        return Ok(s.to_owned());
    }
    let source = tok.encode(s, false).map_err(anyhow::Error::msg)?;
    let ids = model.generate_drafting(enc.get_ids(), source.get_ids(), &Device::Cpu)?;
    if ids.len() + 1 >= MAX_LEN {
        eprintln!("warning: kecco output truncated, skipped one sentence");
        return Ok(s.to_owned());
    }
    tok.decode(&ids, true).map_err(anyhow::Error::msg)
}

enum Model {
    Full(t5::T5ForConditionalGeneration),
    Quant(t5q::T5ForConditionalGeneration),
}

impl Model {
    fn load(dir: &Path, weights: &str, dev: &Device) -> Result<Self> {
        let mut cfg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("config.json"))?)?;
        // 이 모델은 설정에 tie_word_embeddings=true라고 적혀 있지만 lm_head 가중치가 따로 있다.
        // 설정을 믿으면 candle이 임베딩을 출력층으로 써서 출력이 전부 망가진다.
        cfg["tie_word_embeddings"] = false.into();
        if weights.ends_with(".gguf") {
            let cfg: t5q::Config = serde_json::from_value(cfg)?;
            let vb = candle_transformers::quantized_var_builder::VarBuilder::from_gguf(weights, dev)?;
            Ok(Self::Quant(t5q::T5ForConditionalGeneration::load(vb, &cfg)?))
        } else {
            let cfg: t5::Config = serde_json::from_value(cfg)?;
            let data = std::fs::read(weights)?;
            let vb = VarBuilder::from_buffered_safetensors(data, DType::F32, dev)?;
            Ok(Self::Full(t5::T5ForConditionalGeneration::load(vb, &cfg)?))
        }
    }

    /// 탐욕 디코딩
    fn generate(&mut self, ids: &[u32], dev: &Device) -> Result<Vec<u32>> {
        let input = Tensor::new(ids, dev)?.unsqueeze(0)?;
        let encoded = match self {
            Self::Full(m) => {
                m.clear_kv_cache();
                m.encode(&input)?
            }
            Self::Quant(m) => {
                m.clear_kv_cache();
                m.encode(&input)?
            }
        };
        let mut out = vec![0u32]; // decoder_start_token_id
        while out.len() < MAX_LEN {
            let last = Tensor::new(&out[out.len() - 1..], dev)?.unsqueeze(0)?;
            let logits = match self {
                Self::Full(m) => m.decode(&last, &encoded)?,
                Self::Quant(m) => m.decode(&last, &encoded)?,
            };
            let next = logits.squeeze(0)?.argmax(0)?.to_scalar::<u32>()?;
            if next == 1 {
                break; // eos
            }
            out.push(next);
        }
        Ok(out.split_off(1))
    }

    /// generate와 거의 같은 탐욕 생성(Q8은 한 번에 읽는 토큰 수에 따라 값이 조금 달라 드물게 갈린다). 교정문은 원문과 거의 같으므로 원문의 다음 토큰들을 초안으로 한 번에
    /// 검증한다(prompt lookup). 초안이 맞는 만큼 받아들인다.
    fn generate_drafting(&mut self, input: &[u32], source: &[u32], dev: &Device) -> Result<Vec<u32>> {
        let Self::Quant(m) = self else { return self.generate(input, dev) };
        let input = Tensor::new(input, dev)?.unsqueeze(0)?;
        m.clear_kv_cache();
        let encoded = m.encode(&input)?;
        // 디코더 시작 토큰. 캐시에는 out의 마지막을 뺀 만큼이 들어 있다.
        let mut out = vec![0u32];
        while out.len() < MAX_LEN {
            let mut feed = vec![out[out.len() - 1]];
            feed.extend(draft(&out[1..], source));
            let tokens = Tensor::new(feed.as_slice(), dev)?.unsqueeze(0)?;
            let next: Vec<u32> = m.decode_all(&tokens, &encoded)?.argmax(1)?.to_vec1()?;
            let mut done = false;
            for (i, &token) in next.iter().enumerate() {
                if token == 1 || out.len() >= MAX_LEN {
                    done = true;
                    break;
                }
                out.push(token);
                if feed.get(i + 1) != Some(&token) {
                    break;
                }
            }
            if done {
                break;
            }
            m.truncate(out.len() - 1)?;
        }
        Ok(out.split_off(1))
    }
}

/// 초안 길이
const DRAFT: usize = 10;

/// 지금까지의 출력 끝과 같은 곳을 원문에서 찾아 그 다음 토큰들을 돌려준다
fn draft(output: &[u32], source: &[u32]) -> Vec<u32> {
    let at = if output.is_empty() {
        Some(0)
    } else {
        [3, 2, 1].iter().filter(|&&n| n <= output.len() && n <= source.len()).find_map(|&n| {
            let tail = &output[output.len() - n..];
            // 같은 조각이 여럿이면 지금 위치에 가까운 곳
            (n..=source.len()).filter(|&e| &source[e - n..e] == tail).min_by_key(|e| e.abs_diff(output.len()))
        })
    };
    at.map_or_else(Vec::new, |a| source[a..source.len().min(a + DRAFT)].to_vec())
}

/// 2차원 가중치를 Q8_0으로, 나머지는 F32로 GGUF에 쓴다.
fn quantize(dir: &Path, out: &str) -> Result<()> {
    let tensors = candle_core::safetensors::load(dir.join("model.safetensors"), &Device::Cpu)?;
    let mut quantized: Vec<(String, QTensor)> = Vec::new();
    for (name, t) in tensors {
        let t = t.to_dtype(DType::F32)?;
        let dims = t.dims();
        let q8 = dims.len() == 2 && dims[1] % 32 == 0 && !name.contains("relative_attention_bias");
        let dtype = if q8 { GgmlDType::Q8_0 } else { GgmlDType::F32 };
        quantized.push((name, QTensor::quantize(&t, dtype)?));
    }
    let refs: Vec<(&str, &QTensor)> = quantized.iter().map(|(n, t)| (n.as_str(), t)).collect();
    let mut file = std::io::BufWriter::new(std::fs::File::create_new(out)?);
    gguf_file::write(&mut file, &[], &refs)?;
    Ok(())
}

fn run(dir: &Path, weights: &str, input: &str, output: &str) -> Result<()> {
    let dev = Device::Cpu;
    let tok = Tokenizer::from_file(dir.join("tokenizer.json")).map_err(anyhow::Error::msg)?;
    let started = Instant::now();
    let mut model = Model::load(dir, weights, &dev)?;
    eprintln!("load_s {:.2}", started.elapsed().as_secs_f64());

    let mut results = String::new();
    let mut times = Vec::new();
    for line in std::fs::read_to_string(input)?.lines() {
        let enc = tok.encode(format!("{PREFIX}{line}"), true).map_err(anyhow::Error::msg)?;
        let started = Instant::now();
        let ids = model.generate(enc.get_ids(), &dev)?;
        times.push(started.elapsed().as_secs_f64());
        results.push_str(&tok.decode(&ids, true).map_err(anyhow::Error::msg)?);
        results.push('\n');
    }
    std::fs::write(output, results)?;
    times.sort_by(f64::total_cmp);
    let median = times.get(times.len() / 2).context("입력이 비었다")?;
    eprintln!("sentences {} median_s {median:.3} max_s {:.3}", times.len(), times[times.len() - 1]);
    Ok(())
}

/// 파이썬 기준 logits와 비교하고 속도를 잰다
fn neo(weights: &str, input: &str, reference: &str) -> Result<()> {
    let model = neospike::NeoSpike::load(weights)?;
    let refs: Vec<f32> = std::fs::read(reference)?.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let (mut at, mut worst, mut mismatch, mut positions, mut seconds) = (0, 0.0f32, 0, 0, 0.0);
    for line in std::fs::read_to_string(input)?.lines() {
        let ids: Vec<u8> = [10u8].into_iter().chain(line.bytes()).collect();
        let started = Instant::now();
        let got = model.logits(&ids);
        seconds += started.elapsed().as_secs_f64();
        positions += ids.len();
        let want = refs.get(at..at + got.len()).context("기준값이 짧다")?;
        at += got.len();
        for (g, w) in got.chunks_exact(256).zip(want.chunks_exact(256)) {
            let best = |v: &[f32]| v.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|x| x.0);
            mismatch += usize::from(best(g) != best(w));
            worst = g.iter().zip(w).fold(worst, |m, (a, b)| m.max((a - b).abs()));
        }
    }
    // 후보 문장 묶음처럼 여러 줄을 코어에 나눠 계산할 때
    let lines: Vec<Vec<u8>> = std::fs::read_to_string(input)?.lines().map(|l| [10u8].into_iter().chain(l.bytes()).collect()).collect();
    let started = Instant::now();
    lines.par_iter().for_each(|ids| {
        std::hint::black_box(model.logits(ids));
    });
    println!("parallel us_per_position {:.1}", started.elapsed().as_secs_f64() / positions as f64 * 1e6);
    // 앞부분을 나눠 읽어도 한 번에 읽은 것과 같아야 한다
    let ids = lines.first().context("입력이 비었다")?;
    let mut state = neospike::State::default();
    let cut = ids.len() / 2;
    model.extend(&mut state, &ids[..cut]);
    let tail = model.extend(&mut state.clone(), &ids[cut..]);
    let whole = model.logits(ids);
    let diff = tail.iter().zip(&whole[cut * 256..]).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    println!("resume max_abs_diff {diff:.6}");
    if at != refs.len() {
        bail!("기준값 길이가 다르다");
    }
    println!("positions {positions} argmax_mismatch {mismatch} max_abs_diff {worst:.4} us_per_position {:.1}", seconds / positions as f64 * 1e6);
    Ok(())
}

/// 줄마다 후보 목록을 JSON으로 쓴다
fn cands(table: &str, input: &str, output: &str) -> Result<()> {
    let generator = candidates::CandidateGenerator::load(Path::new(table))?;
    let mut out = String::new();
    for line in std::fs::read_to_string(input)?.split_terminator('\n') {
        out.push_str(&serde_json::to_string(&generator.generate(line))?);
        out.push('\n');
    }
    std::fs::write(output, out)?;
    Ok(())
}

/// 후보마다 거르기 규칙의 판정을 쓴다 (파이썬 비교용)
fn rules_dump(table: &str, input: &str, output: &str) -> Result<()> {
    use rules::Kind;
    let generator = candidates::CandidateGenerator::load(Path::new(table))?;
    let mut out = String::new();
    for line in std::fs::read_to_string(input)?.lines() {
        let s: Vec<char> = line.chars().collect();
        let rows: Vec<serde_json::Value> = generator
            .generate(line)
            .into_iter()
            .map(|(t, label, _)| {
                let e = rules::span(&s, &t.chars().collect::<Vec<_>>());
                let kind = Kind::of(&label);
                let split = kind == Kind::Split;
                let a = s[..e.start].iter().rposition(|&c| c == ' ').map_or(0, |p| p + 1);
                let mut b = (e.start..s.len()).find(|&j| s[j] == ' ').unwrap_or(s.len());
                while b > a && ".,?!\"'()[]…·:;~".contains(s[b - 1]) {
                    b -= 1;
                }
                let region = (s.len() / 2, s.len() / 2 + 1);
                serde_json::json!([
                    e.start, e.end, e.text,
                    rules::prune_r14(&s, &e, kind, 0, None), rules::prune_r14(&s, &e, kind, 1, Some(region)),
                    split && rules::prune_r5(&s, e.start, a), split && rules::prune_r6(&s, e.start, a, b),
                    split && rules::hit_abbr2(&s, e.start), split && rules::hit_eomi(&s, e.start),
                    rules::apply(&s, std::slice::from_ref(&e)),
                ])
            })
            .collect();
        let variants: String = s.iter().filter(|c| ('가'..='힣').contains::<char>(c)).flat_map(|&c| rules::variants(c)).collect();
        out.push_str(&serde_json::json!({"rows": rows, "variants": variants}).to_string());
        out.push('\n');
    }
    std::fs::write(output, out)?;
    Ok(())
}

/// 줄마다 neospike 교정
fn check_lines(weights: &str, table: &str, input: &str, output: &str, second: Option<(&str, &str)>) -> Result<()> {
    let mut kecco = match second {
        Some((dir, gguf)) => {
            let tok = load_tokenizer(dir)?;
            Some((Model::load(Path::new(dir), gguf, &Device::Cpu)?, tok))
        }
        None => None,
    };
    let decoder = decoder::Decoder::load(weights, Path::new(table))?;
    let started = Instant::now();
    let mut out = String::new();
    let mut first = None;
    let mut kecco_s = 0.0;
    for line in std::fs::read_to_string(input)?.split_terminator('\n') {
        let pass = |s: &str| match &mut kecco {
            Some((model, tok)) => {
                let t = Instant::now();
                let r = second_pass(model, tok, s);
                kecco_s += t.elapsed().as_secs_f64();
                r
            }
            None => Ok(s.to_owned()),
        };
        out.push_str(&decoder.correct_line(line, pass, |_| {
            first.get_or_insert_with(|| started.elapsed().as_secs_f64());
        })?);
        out.push('\n');
    }
    let read = |a: &std::sync::atomic::AtomicUsize| a.load(std::sync::atomic::Ordering::Relaxed);
    println!("positions {} calls {} kecco_s {kecco_s:.2}", read(&neospike::POSITIONS), read(&neospike::CALLS));
    println!("first_result_s {:.2} total_s {:.2}", first.unwrap_or(0.0), started.elapsed().as_secs_f64());
    std::fs::write(output, out)?;
    Ok(())
}

/// 앱이 띄우는 상주 모드. 한 줄에 JSON 하나를 주고받는다.
/// 입력 {"id","text"} → 문장마다 {"id","start","original","fixed"}, 끝나면 {"id","done"}. start는 글자 단위 위치.
fn serve(weights: &str, table: &str, dir: &str, gguf: &str) -> Result<()> {
    use std::io::{BufRead, Write};
    let tok = load_tokenizer(dir)?;
    let mut model = Model::load(Path::new(dir), gguf, &Device::Cpu)?;
    let decoder = decoder::Decoder::load(weights, Path::new(table))?;
    let mut out = std::io::stdout().lock();
    let mut send = |v: serde_json::Value| -> Result<()> {
        writeln!(out, "{v}")?;
        out.flush()?;
        Ok(())
    };
    send(serde_json::json!({"ready": true}))?;
    for request in std::io::stdin().lock().lines() {
        #[derive(serde::Deserialize)]
        struct Request {
            id: u64,
            text: String,
        }
        let request: Request = serde_json::from_str(&request?)?;
        let id = request.id;
        let mut start = 0;
        let mut failed = None;
        'text: for (n, line) in request.text.split('\n').enumerate() {
            start += usize::from(n > 0);
            for (i, part) in decoder::sentences(line).iter().enumerate() {
                if i % 2 == 0 && !part.trim().is_empty() {
                    match decoder.correct_line(part, |s| second_pass(&mut model, &tok, s), |_| {}) {
                        Ok(fixed) => send(serde_json::json!({"id": id, "start": start, "original": part, "fixed": fixed}))?,
                        Err(e) => {
                            failed = Some(e.to_string());
                            break 'text;
                        }
                    }
                }
                start += part.chars().count();
            }
        }
        match failed {
            Some(e) => send(serde_json::json!({"id": id, "error": e}))?,
            None => send(serde_json::json!({"id": id, "done": true}))?,
        }
    }
    Ok(())
}

fn main() -> Result<()> {
    // 코어 수는 PC에 맞춰 자동으로 정한다(물리 코어). RAYON_NUM_THREADS는 시험용이다.
    if std::env::var_os("RAYON_NUM_THREADS").is_none() {
        rayon::ThreadPoolBuilder::new().num_threads(num_cpus::get_physical()).build_global()?;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["quantize", dir, out] => quantize(Path::new(dir), out),
        ["run", dir, weights, input, output] => run(Path::new(dir), weights, input, output),
        ["serve", weights, table, dir, gguf] => serve(weights, table, dir, gguf),
        ["neo", weights, input, reference] => neo(weights, input, reference),
        ["cands", table, input, output] => cands(table, input, output),
        ["rules", table, input, output] => rules_dump(table, input, output),
        ["check", weights, table, input, output] => check_lines(weights, table, input, output, None),
        ["check", weights, table, input, output, dir, gguf] => check_lines(weights, table, input, output, Some((dir, gguf))),
        _ => bail!("quantize <dir> <out.gguf> | run <dir> <weights> <in.txt> <out.txt>"),
    }
}
