//! 맞춤법 검사(연결 시험). 검사 엔진은 따로 내려받는 실행 파일이고, 앱과는 한 줄에 JSON 하나씩 주고받는다.
//! 설계: docs/plans/spellcheck.md

use crate::commands::crypto::resolve_data_key;
use crate::commands::spellcheck_cache::{self, cache_dir, Places, SpellCache};
use crate::crypto::maybe_decrypt;
use crate::commands::record::{save_snapshot_internal, upsert_record_impl};
use crate::commands::synonym::get_all_records_for_inspect_impl;
use crate::types::InspectRecord;
use crate::db::with_transaction;
use crate::state::{CryptoStateHandle, DbPathState, DbState};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use similar::{capture_diff_slices, Algorithm, DiffTag};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

pub(crate) const ENGINE: &str = if cfg!(windows) { "spellcheck-engine.exe" } else { "spellcheck-engine" };
const FILES: [&str; 5] = [ENGINE, "neospike.safetensors", "check_patterns.tsv", "kecco", "kecco-q8.gguf"];
const IGNORE_FILE: &str = "spellcheck_ignore.json";
const NOTE: &str = "맞춤법 교정 전";

/// 밑줄 하나. 위치는 글자(Unicode 스칼라) 단위다.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub start: usize,
    pub end: usize,
    pub from: String,
    pub to: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct IgnoreRule {
    pub from: String,
    pub to: String,
}

#[derive(Serialize)]
pub struct SpellStatus {
    pub installed: bool,
    pub state: crate::commands::spellcheck_install::ToolState,
    pub dir: String,
    /// 다운로드할 용량(MB, 어림). 이 OS에 검사기가 없으면 0.
    pub download_mb: u64,
}

#[derive(Serialize)]
pub struct Applied {
    pub content: String,
    pub rest: Vec<Suggestion>,
}

// ── 밑줄 구간 ────────────────────────────────────────────────

/// (글자 시작, 글자 끝, 어절)
fn words(chars: &[char]) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut start = None;
    for i in 0..=chars.len() {
        let space = i == chars.len() || chars[i].is_whitespace();
        match (start, space) {
            (None, false) => start = Some(i),
            (Some(s), true) => {
                out.push((s, i, chars[s..i].iter().collect()));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// 원문과 교정문을 어절 단위로 비교해 바뀐 곳을 돌려준다. `base`는 원문이 전체 글에서 시작하는 위치다.
pub fn suggestions(original: &str, fixed: &str, base: usize) -> Vec<Suggestion> {
    let a: Vec<char> = original.chars().collect();
    let b: Vec<char> = fixed.chars().collect();
    let (wa, wb) = (words(&a), words(&b));
    let ta: Vec<&str> = wa.iter().map(|w| w.2.as_str()).collect();
    let tb: Vec<&str> = wb.iter().map(|w| w.2.as_str()).collect();
    let mut out = Vec::new();
    let mut push = |i: std::ops::Range<usize>, j: std::ops::Range<usize>| {
        let (start, end) = (wa[i.start].0, wa[i.end - 1].1);
        let from: String = a[start..end].iter().collect();
        let to: String = b[wb[j.start].0..wb[j.end - 1].1].iter().collect();
        if from != to {
            out.push(Suggestion { start: base + start, end: base + end, from, to });
        }
    };
    let mut hunks: Vec<Group> = Vec::new();
    for op in capture_diff_slices(Algorithm::Myers, &ta, &tb) {
        if op.tag() == DiffTag::Equal {
            continue;
        }
        let (mut i, mut j) = (op.old_range(), op.new_range());
        // 한쪽이 비면(어절이 통째로 생기거나 사라짐) 이웃 어절을 함께 보여 준다
        if i.is_empty() || j.is_empty() {
            if i.start > 0 && j.start > 0 {
                i.start -= 1;
                j.start -= 1;
            } else if i.end < ta.len() && j.end < tb.len() {
                i.end += 1;
                j.end += 1;
            }
        }
        if i.is_empty() || j.is_empty() {
            continue;
        }
        // 이웃을 붙이다 앞의 묶음과 겹치면 하나로 합친다. 겹친 밑줄은 글이 두 번 보인다.
        while let Some((a, b)) = hunks.last() {
            if i.start >= a.end && j.start >= b.end {
                break;
            }
            i = a.start.min(i.start)..a.end.max(i.end);
            j = b.start.min(j.start)..b.end.max(j.end);
            hunks.pop();
        }
        hunks.push((i, j));
    }
    for (i, j) in hunks {
        for (x, y) in align(&ta[i.clone()], &tb[j.clone()]) {
            push(i.start + x.start..i.start + x.end, j.start + y.start..j.start + y.end);
        }
    }
    out
}

type Group = (std::ops::Range<usize>, std::ops::Range<usize>);

/// 바뀐 어절들을 따로 고를 수 있는 가장 작은 묶음으로 짝짓는다(한 묶음은 어절 셋까지).
/// 짝지을 수 없으면 통째로 한 묶음이다.
fn align(a: &[&str], b: &[&str]) -> Vec<Group> {
    const MAX: usize = 3;
    let mut best: Vec<Vec<Option<(usize, usize, usize)>>> = vec![vec![None; b.len() + 1]; a.len() + 1];
    best[0][0] = Some((0, 0, 0));
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            let Some((cost, _, _)) = best[i][j] else { continue };
            for n in 1..=MAX.min(a.len() - i) {
                for m in 1..=MAX.min(b.len() - j) {
                    let next = cost + distance(&a[i..i + n].concat(), &b[j..j + m].concat()) * 10 + n + m - 2;
                    if best[i + n][j + m].is_none_or(|c| next < c.0) {
                        best[i + n][j + m] = Some((next, i, j));
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    let (mut i, mut j) = (a.len(), b.len());
    while i > 0 || j > 0 {
        let Some((_, x, y)) = best[i][j] else { return vec![(0..a.len(), 0..b.len())] };
        out.push((x..i, y..j));
        (i, j) = (x, y);
    }
    out.reverse();
    out
}

/// 글자 단위 편집 거리
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, &y) in b.iter().enumerate() {
            let next = (diagonal + usize::from(x != y)).min(row[j] + 1).min(row[j + 1] + 1);
            diagonal = row[j + 1];
            row[j + 1] = next;
        }
    }
    row[b.len()]
}

// ── 영구 기각 ────────────────────────────────────────────────

/// 조사와 문장 부호를 뗀 꼴. `조건부확률을`을 기각하면 `조건부확률의`도 묻지 않는다.
fn rule_key(from: &str, to: &str) -> IgnoreRule {
    const TAILS: [&str; 15] =
        ["에서", "으로", "은", "는", "이", "가", "을", "를", "의", "에", "로", "와", "과", "도", "만"];
    let punct = |c: char| ".,!?·;:)\"'".contains(c);
    let (mut f, mut t) = (from, to);
    while let (Some(x), Some(y)) = (f.chars().last(), t.chars().last()) {
        if x != y || !punct(x) {
            break;
        }
        f = &f[..f.len() - x.len_utf8()];
        t = &t[..t.len() - y.len_utf8()];
    }
    if let Some((a, b)) = TAILS.iter().find_map(|p| Some((f.strip_suffix(p)?, t.strip_suffix(p)?))) {
        if !a.is_empty() && !b.is_empty() {
            (f, t) = (a, b);
        }
    }
    IgnoreRule { from: f.to_string(), to: t.to_string() }
}

pub fn read_rules(path: &Path) -> Result<Vec<IgnoreRule>, String> {
    match std::fs::read_to_string(path) {
        Ok(s) => serde_json::from_str(&s).map_err(|e| format!("예외 목록을 읽지 못했습니다({}): {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(format!("예외 목록을 읽지 못했습니다: {e}")),
    }
}

fn write_rules(path: &Path, rules: &[IgnoreRule]) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("예외 목록을 저장하지 못했습니다: {e}");
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(rules).map_err(|e| e.to_string())?).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(fail)
}

pub fn dismiss_rule(path: &Path, from: &str, to: &str) -> Result<(), String> {
    let mut rules = read_rules(path)?;
    let rule = rule_key(from, to);
    if !rules.contains(&rule) {
        rules.push(rule);
        write_rules(path, &rules)?;
    }
    Ok(())
}

pub fn restore_rule(path: &Path, from: &str, to: &str) -> Result<(), String> {
    let mut rules = read_rules(path)?;
    rules.retain(|r| r.from != from || r.to != to);
    write_rules(path, &rules)
}

pub fn not_dismissed(list: Vec<Suggestion>, rules: &[IgnoreRule]) -> Vec<Suggestion> {
    list.into_iter().filter(|s| !rules.contains(&rule_key(&s.from, &s.to))).collect()
}

// ── 수락 ─────────────────────────────────────────────────────

/// 제안 하나를 기록에 적용한다. 검사한 뒤 글이 바뀌었으면 적용하지 않는다.
#[allow(clippy::too_many_arguments)]
pub fn apply_suggestion_impl(
    conn: &mut Connection,
    activity_id: i64,
    student_id: i64,
    expected: &str,
    target: &Suggestion,
    rest: Vec<Suggestion>,
    snapshot: bool,
    key: Option<[u8; 32]>,
) -> Result<Applied, String> {
    const STALE: &str = "검사한 뒤 내용이 바뀌었습니다. 다시 검사하세요.";
    let chars: Vec<char> = expected.chars().collect();
    if target.start > target.end || target.end > chars.len() {
        return Err(STALE.to_string());
    }
    if chars[target.start..target.end].iter().collect::<String>() != target.from {
        return Err(STALE.to_string());
    }
    let content: String = chars[..target.start]
        .iter()
        .copied()
        .chain(target.to.chars())
        .chain(chars[target.end..].iter().copied())
        .collect();

    with_transaction(conn, |conn| {
        let current: Option<String> = conn
            .query_row(
                "SELECT content FROM ActivityRecord WHERE activity_id = ?1 AND student_id = ?2",
                [activity_id, student_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let current = current.map(|c| maybe_decrypt(c, key)).transpose()?;
        if current.as_deref() != Some(expected) {
            return Err(STALE.to_string());
        }
        if snapshot {
            save_snapshot_internal(conn, activity_id, student_id, Some(NOTE), key)?;
        }
        upsert_record_impl(conn, activity_id, student_id, &content, key)
    })?;

    let grown = target.to.chars().count();
    let rest = rest
        .into_iter()
        .filter(|s| s.end <= target.start || s.start >= target.end)
        .map(|mut s| {
            if s.start >= target.end {
                s.start = s.start - target.end + target.start + grown;
                s.end = s.end - target.end + target.start + grown;
            }
            s
        })
        .collect();
    Ok(Applied { content, rest })
}

// ── 엔진 프로세스 ────────────────────────────────────────────

struct Pipes {
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

/// `pipes`는 검사 한 건이 끝날 때까지 쥔다. `child`를 따로 두어 그 사이에도 중지할 수 있다.
#[derive(Default, Clone)]
pub struct SpellEngine {
    pipes: Arc<Mutex<Option<Pipes>>>,
    child: Arc<Mutex<Option<Child>>>,
    /// 중지할 때마다 오른다. 중지 전에 맡긴 검사는 뒤늦게 돌아도 검사기를 띄우지 않는다.
    epoch: Arc<AtomicU64>,
    /// 검사를 마친 문장의 결과. 파일을 닫으면 비운다(암호화 파일은 `spellcheck_cache`가 디스크에도 둔다).
    /// 문장은 해시로, 값은 문장 안 위치의 밑줄만 담는다. 예외 목록을 거르기 전의 것이라 예외를
    /// 등록·해제해도 그대로 쓴다.
    cache: Arc<Mutex<SpellCache>>,
}

const STOPPED: &str = "맞춤법 검사를 중지했습니다.";
/// 문장 나누기(`split`)를 아는 검사 도구의 입출력 형식 번호.
const PROTOCOL: u32 = 2;

/// 엔진이 나눈 문장. `start`는 글에서의 글자 위치다.
#[derive(Deserialize)]
pub struct Sentence {
    pub start: usize,
    pub text: String,
}

fn shifted(list: &[Suggestion], base: usize) -> impl Iterator<Item = Suggestion> + '_ {
    list.iter().map(move |s| Suggestion { start: s.start + base, end: s.end + base, ..s.clone() })
}

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    done: bool,
    #[serde(default)]
    protocol: u32,
    sentences: Option<Vec<Sentence>>,
    id: Option<u64>,
    start: Option<usize>,
    original: Option<String>,
    fixed: Option<String>,
    error: Option<String>,
}

fn read_reply(out: &mut BufReader<ChildStdout>) -> Result<Reply, String> {
    let mut line = String::new();
    if out.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
        return Err("맞춤법 검사 도구가 종료되었습니다.".to_string());
    }
    serde_json::from_str(&line).map_err(|e| format!("맞춤법 검사 도구의 응답을 읽지 못했습니다: {e}"))
}

impl SpellEngine {
    /// 검사를 시작하는 쪽이 받아 두었다가 `check`에 넘긴다.
    pub fn session(&self) -> u64 {
        self.epoch.load(SeqCst)
    }

    pub fn stop(&self) -> Result<(), String> {
        let mut slot = self.child.lock().map_err(|e| e.to_string())?;
        self.epoch.fetch_add(1, SeqCst);
        let child = slot.take();
        drop(slot);
        Self::end(child)
    }

    /// 캐시를 비운다. `stop` 뒤에 부르면 돌던 검사가 늦게 끝나도 다시 담지 않는다.
    pub fn forget(&self) {
        // 잠금이 손상됐어도 비운다.
        *self.cache.lock().unwrap_or_else(|e| e.into_inner()) = SpellCache::default();
        self.cache.clear_poison();
    }

    pub(crate) fn cache(&self) -> Result<MutexGuard<'_, SpellCache>, String> {
        self.cache.lock().map_err(|e| e.to_string())
    }

    fn kill(&self) -> Result<(), String> {
        let child = self.child.lock().map_err(|e| e.to_string())?.take();
        Self::end(child)
    }

    fn end(child: Option<Child>) -> Result<(), String> {
        if let Some(mut child) = child {
            // 이미 끝난 프로세스면 kill이 실패한다. 거두기(wait)만 되면 된다.
            let _ = child.kill();
            child.wait().map_err(|e| format!("맞춤법 검사 도구를 끝내지 못했습니다: {e}"))?;
        }
        Ok(())
    }

    fn start(&self, dir: &Path, session: u64) -> Result<Pipes, String> {
        self.kill()?;
        let mut command = Command::new(dir.join(ENGINE));
        command
            .arg("serve")
            .args(["neospike.safetensors", "check_patterns.tsv", "kecco", "kecco-q8.gguf"].map(|f| dir.join(f)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000); // CREATE_NO_WINDOW
        let mut child = command.spawn().map_err(|e| format!("맞춤법 검사 도구를 실행하지 못했습니다: {e}"))?;
        let stdin = child.stdin.take().ok_or("맞춤법 검사 도구의 입력을 열지 못했습니다.")?;
        let stdout = BufReader::new(child.stdout.take().ok_or("맞춤법 검사 도구의 출력을 열지 못했습니다.")?);
        {
            // 번호 비교와 등록을 같은 잠금 안에서 한다. 그 사이에 중지가 끼면 프로세스가 남는다.
            let mut slot = self.child.lock().map_err(|e| e.to_string())?;
            if self.session() != session {
                drop(slot);
                Self::end(Some(child))?;
                return Err(STOPPED.to_string());
            }
            *slot = Some(child);
        }
        let mut pipes = Pipes { stdin, stdout, next_id: 0 };
        let hello = read_reply(&mut pipes.stdout)?;
        if !hello.ready {
            return Err("맞춤법 검사 도구가 준비되지 않았습니다.".to_string());
        }
        if hello.protocol < PROTOCOL {
            self.kill()?;
            return Err("맞춤법 검사 도구를 업데이트하세요.".to_string());
        }
        Ok(pipes)
    }

    /// 검사기에 한 건을 맡기고, 응답마다 `on(응답)`을 부른다. `on`이 참을 돌려주면 끝이다.
    fn exchange(
        &self,
        dir: &Path,
        session: u64,
        mut request: serde_json::Value,
        mut on: impl FnMut(Reply) -> Result<bool, String>,
    ) -> Result<(), String> {
        let mut slot = self.pipes.lock().map_err(|e| e.to_string())?;
        if self.session() != session {
            return Err(STOPPED.to_string());
        }
        if self.child.lock().map_err(|e| e.to_string())?.is_none() {
            *slot = None;
        }
        let mut pipes = match slot.take() {
            Some(p) => p,
            None => self.start(dir, session)?,
        };
        pipes.next_id += 1;
        let id = pipes.next_id;
        request["id"] = id.into();
        let mut talk = || -> Result<(), String> {
            writeln!(pipes.stdin, "{request}").map_err(|e| e.to_string())?;
            pipes.stdin.flush().map_err(|e| e.to_string())?;
            loop {
                let reply = read_reply(&mut pipes.stdout)?;
                if reply.id != Some(id) {
                    return Err("맞춤법 검사 도구의 응답 순서가 어긋났습니다.".to_string());
                }
                if let Some(e) = reply.error {
                    return Err(format!("맞춤법 검사에 실패했습니다: {e}"));
                }
                if on(reply)? {
                    return Ok(());
                }
            }
        };
        match talk() {
            Ok(()) => {
                *slot = Some(pipes);
                Ok(())
            }
            Err(e) => {
                let _ = self.kill();
                Err(e)
            }
        }
    }

    /// 글을 문장으로 나눈다. 나누는 규칙은 엔진에만 있다. 모델을 읽지 않아 빠르다.
    pub fn split(&self, dir: &Path, session: u64, text: &str) -> Result<Vec<Sentence>, String> {
        let mut out = None;
        self.exchange(dir, session, serde_json::json!({"text": text, "split": true}), |reply| {
            out = reply.sentences;
            Ok(true)
        })?;
        out.ok_or_else(|| "맞춤법 검사 도구의 응답이 비었습니다.".to_string())
    }

    fn cached(&self, sentence: &str) -> Result<Option<Vec<Suggestion>>, String> {
        let key: [u8; 32] = Sha256::digest(sentence.as_bytes()).into();
        Ok(self.cache()?.get(&key))
    }

    /// 중지 전에 맡긴 검사의 결과는 담지 않는다. 번호 비교와 담기를 같은 잠금 안에서 한다.
    pub(crate) fn remember(&self, session: u64, sentence: &str, list: &[Suggestion]) -> Result<(), String> {
        let mut cache = self.cache()?;
        if self.session() == session {
            cache.insert(Sha256::digest(sentence.as_bytes()).into(), list.to_vec());
        }
        Ok(())
    }

    /// 이미 아는 밑줄과, 아직 검사하지 않은 문장이 있는지를 돌려준다.
    pub fn prepare(&self, dir: &Path, session: u64, text: &str) -> Result<(Vec<Suggestion>, bool), String> {
        let (mut known, mut pending) = (Vec::new(), false);
        for sentence in self.split(dir, session, text)? {
            match self.cached(&sentence.text)? {
                Some(list) => known.extend(shifted(&list, sentence.start)),
                None => pending = true,
            }
        }
        Ok((known, pending))
    }

    /// 문장마다 밑줄(글에서의 위치)을 넘긴다. 캐시에 있는 문장은 검사하지 않고 바로 넘긴다 — 같은 문장이
    /// 앞 기록에서 방금 담겼을 수 있어, `prepare`가 이미 보여 줬다고 볼 수 없다.
    pub fn check(
        &self,
        dir: &Path,
        session: u64,
        text: &str,
        mut found: impl FnMut(Vec<Suggestion>) -> Result<(), String>,
    ) -> Result<(), String> {
        for sentence in self.split(dir, session, text)? {
            if let Some(list) = self.cached(&sentence.text)? {
                if self.session() != session {
                    return Err(STOPPED.to_string());
                }
                found(shifted(&list, sentence.start).collect())?;
                continue;
            }
            let mut list = Vec::new();
            self.exchange(dir, session, serde_json::json!({"text": sentence.text}), |reply| {
                if reply.done {
                    return Ok(true);
                }
                match (reply.start, reply.original, reply.fixed) {
                    (Some(start), Some(original), Some(fixed)) => list.extend(suggestions(&original, &fixed, start)),
                    _ => return Err("맞춤법 검사 도구의 응답이 비었습니다.".to_string()),
                }
                Ok(false)
            })?;
            self.remember(session, &sentence.text, &list)?;
            found(shifted(&list, sentence.start).collect())?;
        }
        Ok(())
    }
}

// ── 경로 ─────────────────────────────────────────────────────

fn install_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("spellcheck"))
}

/// 개발 실행에서만 다른 폴더의 검사기를 쓸 수 있다(연결 시험용).
pub(crate) fn engine_dir(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SCHOOL_RECORD_SPELLCHECK_DIR") {
        return Ok(PathBuf::from(dir));
    }
    install_dir(app)
}

fn ignore_path(app: &AppHandle) -> Result<PathBuf, String> {
    // 연결 시험은 실제 앱의 예외 목록을 건드리지 않는다.
    #[cfg(debug_assertions)]
    if let Some(dir) = std::env::var_os("SCHOOL_RECORD_SPELLCHECK_DIR") {
        return Ok(PathBuf::from(dir).join(IGNORE_FILE));
    }
    Ok(app.path().app_data_dir().map_err(|e| e.to_string())?.join(IGNORE_FILE))
}

// ── 검사 대상 ────────────────────────────────────────────────

/// `ids`가 있으면 `unit`(`area`·`activity`)의 id로 거른다. 없으면 전체이고, 범위는 유사도 검증과 같다 —
/// 전체 영역은 영역에 속한 기록만, 전체 활동은 모든 기록이다.
pub fn spellcheck_records_impl(
    conn: &Connection,
    unit: &str,
    ids: Option<Vec<i64>>,
    key: Option<[u8; 32]>,
) -> Result<Vec<InspectRecord>, String> {
    match (unit, ids) {
        ("area", None) => {
            let mut records = get_all_records_for_inspect_impl(conn, "all", vec![], key)?;
            records.retain(|r| !r.areas.is_empty());
            Ok(records)
        }
        ("activity", None) => get_all_records_for_inspect_impl(conn, "all", vec![], key),
        ("area", Some(ids)) => get_all_records_for_inspect_impl(conn, "areas", ids, key),
        ("activity", Some(ids)) => {
            let mut records = get_all_records_for_inspect_impl(conn, "all", vec![], key)?;
            records.retain(|r| ids.contains(&r.activity_id));
            Ok(records)
        }
        _ => Err(format!("알 수 없는 검사 단위: {unit}")),
    }
}

// ── 명령 ─────────────────────────────────────────────────────

#[tauri::command]
pub fn spellcheck_records(
    unit: String,
    ids: Option<Vec<i64>>,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Vec<InspectRecord>, String> {
    let guard = state.0.lock()?;
    let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    spellcheck_records_impl(conn, &unit, ids, key)
}

#[tauri::command]
pub fn spellcheck_status(app: AppHandle) -> Result<SpellStatus, String> {
    let dir = engine_dir(&app)?;
    use crate::commands::spellcheck_install::{download_mb, tool_state};
    let installed = FILES.iter().all(|f| dir.join(f).exists());
    Ok(SpellStatus {
        installed,
        state: tool_state(&dir, installed),
        download_mb: download_mb(&dir),
        dir: dir.display().to_string(),
    })
}

#[tauri::command]
pub fn spellcheck_begin(engine: State<SpellEngine>) -> u64 {
    engine.session()
}

pub(crate) fn places(app: &AppHandle) -> Result<Places, String> {
    Ok(Places { tool: engine_dir(app)?, cache: cache_dir(app)? })
}

/// 캐시를 디스크에 남긴다. 실패는 오류가 아니라 경고다 — 화면은 검사 명령의 오류를 검사 실패로 본다.
pub(crate) fn save_cache(
    engine: &SpellEngine,
    state: &DbState,
    db_path: &DbPathState,
    crypto: &CryptoStateHandle,
    places: Result<Places, String>,
) -> Option<String> {
    match places {
        Ok(places) => spellcheck_cache::save(engine, state, db_path, crypto, &places),
        Err(e) => Some(format!("맞춤법 검사 결과를 이 컴퓨터에 보관하지 못했습니다: {e}")),
    }
}

fn save_open_cache(app: &AppHandle, engine: &SpellEngine) -> Option<String> {
    save_cache(
        engine,
        &app.state::<DbState>(),
        &app.state::<DbPathState>(),
        &app.state::<CryptoStateHandle>(),
        places(app),
    )
}

#[derive(Serialize)]
pub struct Checked {
    /// 보낸 밑줄 묶음의 수. 채널의 글이 응답보다 늦게 올 수 있어 화면이 이 수만큼 기다린다.
    pub sent: usize,
    pub warning: Option<String>,
}

#[tauri::command]
pub async fn spellcheck_check(
    session: u64,
    text: String,
    app: AppHandle,
    engine: State<'_, SpellEngine>,
    on_sentence: Channel<Vec<Suggestion>>,
) -> Result<Checked, String> {
    let dir = engine_dir(&app)?;
    let rules = read_rules(&ignore_path(&app)?)?;
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut sent = 0;
        let checked = engine.check(&dir, session, &text, |list| {
            sent += 1;
            on_sentence.send(not_dismissed(list, &rules)).map_err(|e| e.to_string())
        });
        // 중간에 끊겨도 끝난 문장은 남긴다.
        let warning = save_open_cache(&app, &engine);
        checked?;
        Ok(Checked { sent, warning })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
pub struct Prepared {
    pub suggestions: Vec<Suggestion>,
    pub pending: bool,
}

#[derive(Serialize)]
pub struct PreparedAll {
    pub records: Vec<Prepared>,
    pub warning: Option<String>,
}

/// 검사할 글 전부에서 캐시로 알 수 있는 것을 먼저 돌려준다.
#[tauri::command]
pub async fn spellcheck_prepare(
    session: u64,
    texts: Vec<String>,
    app: AppHandle,
    engine: State<'_, SpellEngine>,
) -> Result<PreparedAll, String> {
    let places = places(&app)?;
    let rules = read_rules(&ignore_path(&app)?)?;
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let warning = spellcheck_cache::adopt(
            &engine,
            &app.state::<DbState>(),
            &app.state::<DbPathState>(),
            &app.state::<CryptoStateHandle>(),
            &places,
        );
        let records = texts
            .iter()
            .map(|text| {
                let (known, pending) = engine.prepare(&places.tool, session, text)?;
                Ok(Prepared { suggestions: not_dismissed(known, &rules), pending })
            })
            .collect::<Result<_, String>>()?;
        Ok(PreparedAll { records, warning })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 검사를 멈추고 프로세스를 끝내 메모리를 돌려준다. 돌려주는 값은 캐시를 남기지 못했다는 경고다.
#[tauri::command]
pub fn spellcheck_stop(app: AppHandle, engine: State<SpellEngine>) -> Result<Option<String>, String> {
    let stopped = engine.stop();
    let warning = save_open_cache(&app, &engine);
    stopped.map(|()| warning)
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub fn spellcheck_apply(
    activity_id: i64,
    student_id: i64,
    expected: String,
    target: Suggestion,
    rest: Vec<Suggestion>,
    snapshot: bool,
    state: State<DbState>,
    crypto: State<CryptoStateHandle>,
) -> Result<Applied, String> {
    let mut guard = state.0.lock()?;
    let conn = guard.as_mut().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let key = resolve_data_key(conn, &crypto)?;
    apply_suggestion_impl(conn, activity_id, student_id, &expected, &target, rest, snapshot, key)
}

#[tauri::command]
pub fn spellcheck_dismiss(from: String, to: String, app: AppHandle) -> Result<(), String> {
    dismiss_rule(&ignore_path(&app)?, &from, &to)
}

/// 이미 받은 밑줄에서 기각한 것을 뺀다.
#[tauri::command]
pub fn spellcheck_filter(list: Vec<Suggestion>, app: AppHandle) -> Result<Vec<Suggestion>, String> {
    Ok(not_dismissed(list, &read_rules(&ignore_path(&app)?)?))
}

#[tauri::command]
pub fn spellcheck_dismissed(app: AppHandle) -> Result<Vec<IgnoreRule>, String> {
    read_rules(&ignore_path(&app)?)
}

#[tauri::command]
pub fn spellcheck_restore(from: String, to: String, app: AppHandle) -> Result<(), String> {
    restore_rule(&ignore_path(&app)?, &from, &to)
}

/// 내려받은 검사기를 지운다. 앱이 정한 폴더만 지운다.
#[tauri::command]
pub fn spellcheck_remove(app: AppHandle, engine: State<SpellEngine>) -> Result<Option<String>, String> {
    engine.stop()?;
    engine.forget();
    let cache = cache_dir(&app)?;
    let mut warning = None;
    let removed = crate::commands::spellcheck_install::remove_impl(&install_dir(&app)?, || {
        warning = spellcheck_cache::remove_all(&cache);
    });
    spellcheck_cache::with_warning(removed, warning)
}
