//! 맞춤법 검사(연결 시험). 검사 엔진은 따로 내려받는 실행 파일이고, 앱과는 한 줄에 JSON 하나씩 주고받는다.
//! 설계: docs/plans/spellcheck.md

use crate::commands::crypto::resolve_data_key;
use crate::crypto::maybe_decrypt;
use crate::commands::record::{save_snapshot_internal, upsert_record_impl};
use crate::commands::synonym::get_all_records_for_inspect_impl;
use crate::types::InspectRecord;
use crate::db::with_transaction;
use crate::state::{CryptoStateHandle, DbState};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use similar::{capture_diff_slices, Algorithm, DiffTag};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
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
    pub dir: String,
    /// 다운로드할 크기. 이 OS에 검사기가 없으면 0.
    pub download_bytes: u64,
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
    /// 끝까지 검사한 글의 결과. 메모리에만 두고 파일을 닫으면 비운다. 글은 해시로, 값은 밑줄만 담는다.
    /// 예외 목록을 거르기 전의 것이라 예외를 등록·해제해도 그대로 쓴다.
    cache: Arc<Mutex<HashMap<[u8; 32], Vec<Vec<Suggestion>>>>>,
}

const STOPPED: &str = "맞춤법 검사를 중지했습니다.";

#[derive(Deserialize)]
struct Reply {
    #[serde(default)]
    ready: bool,
    #[serde(default)]
    done: bool,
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
    pub fn forget(&self) -> Result<(), String> {
        self.cache.lock().map_err(|e| e.to_string())?.clear();
        Ok(())
    }

    /// `check`의 밑줄판. 같은 글을 이미 검사했으면 검사기를 띄우지 않고 그 결과를 돌려준다.
    pub fn check_cached(
        &self,
        dir: &Path,
        session: u64,
        text: &str,
        mut sentence: impl FnMut(Vec<Suggestion>) -> Result<(), String>,
    ) -> Result<(), String> {
        let key: [u8; 32] = Sha256::digest(text.as_bytes()).into();
        let hit = self.cache.lock().map_err(|e| e.to_string())?.get(&key).cloned();
        if let Some(lists) = hit {
            if self.session() != session {
                return Err(STOPPED.to_string());
            }
            return lists.into_iter().try_for_each(sentence);
        }
        let mut lists = Vec::new();
        self.check(dir, session, text, |start, original, fixed| {
            let list = suggestions(original, fixed, start);
            lists.push(list.clone());
            sentence(list)
        })?;
        let mut cache = self.cache.lock().map_err(|e| e.to_string())?;
        if self.session() == session {
            cache.insert(key, lists);
        }
        Ok(())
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
        if !read_reply(&mut pipes.stdout)?.ready {
            return Err("맞춤법 검사 도구가 준비되지 않았습니다.".to_string());
        }
        Ok(pipes)
    }

    /// 글 하나를 검사한다. 문장이 끝날 때마다 `sentence(원문 위치, 원문, 교정문)`를 부른다.
    pub fn check(
        &self,
        dir: &Path,
        session: u64,
        text: &str,
        mut sentence: impl FnMut(usize, &str, &str) -> Result<(), String>,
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
        let mut exchange = || -> Result<(), String> {
            let request = serde_json::json!({"id": id, "text": text});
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
                if reply.done {
                    return Ok(());
                }
                match (reply.start, reply.original, reply.fixed) {
                    (Some(start), Some(original), Some(fixed)) => sentence(start, &original, &fixed)?,
                    _ => return Err("맞춤법 검사 도구의 응답이 비었습니다.".to_string()),
                }
            }
        };
        match exchange() {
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
    Ok(SpellStatus { installed: FILES.iter().all(|f| dir.join(f).exists()),
        dir: dir.display().to_string(),
        download_bytes: crate::commands::spellcheck_install::pack().iter().map(|f| f.size).sum(),
        })
}

#[tauri::command]
pub fn spellcheck_begin(engine: State<SpellEngine>) -> u64 {
    engine.session()
}

/// 보낸 밑줄 묶음의 수를 돌려준다. 채널의 글이 응답보다 늦게 올 수 있어 화면이 이 수만큼 기다린다.
#[tauri::command]
pub async fn spellcheck_check(
    session: u64,
    text: String,
    app: AppHandle,
    engine: State<'_, SpellEngine>,
    on_sentence: Channel<Vec<Suggestion>>,
) -> Result<usize, String> {
    let dir = engine_dir(&app)?;
    let rules = read_rules(&ignore_path(&app)?)?;
    let engine = engine.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut sent = 0;
        engine.check_cached(&dir, session, &text, |list| {
            sent += 1;
            on_sentence.send(not_dismissed(list, &rules)).map_err(|e| e.to_string())
        })?;
        Ok(sent)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// 검사를 멈추고 프로세스를 끝내 메모리를 돌려준다.
#[tauri::command]
pub fn spellcheck_stop(engine: State<SpellEngine>) -> Result<(), String> {
    engine.stop()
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
pub fn spellcheck_remove(app: AppHandle, engine: State<SpellEngine>) -> Result<(), String> {
    engine.stop()?;
    crate::commands::spellcheck_install::remove_impl(&install_dir(&app)?)
}
