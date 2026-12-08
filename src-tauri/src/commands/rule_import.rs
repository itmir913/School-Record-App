//! 치환 규칙·유의어 일괄 추가(#76).
//!
//! 계획: `docs/plans/issue-76-rule-import.md`. 프론트는 열만 짝지어 원문 문자열을 넘기고,
//! 행 거르기·값 해석·검증·추가/갱신 판정·저장은 모두 여기서 한다.
//!
//! **미리보기와 저장은 같은 판정 함수를 쓴다.** 저장은 트랜잭션 안에서 판정을 다시 계산해
//! 그 결과대로 쓴다 — 미리보기 뒤 DB가 바뀌었으면 저장 시점의 상태로 판정된다.
//! 오류 행은 건너뛰고 나머지를 한 트랜잭션으로 저장한다. 기존 DB 값은 고치지 않는다
//! (비교할 때만 정규화한다).

use crate::commands::replace::validate_replace_rule_for_save;
use crate::commands::synonym::create_synonym_group_impl;
use crate::db::with_transaction;
use crate::state::{DbState, ReplaceCacheState};
use crate::types::{
    ImportPreview, ImportResult, ImportSummary, RuleImportItem, RuleImportRow, SynonymImportItem,
    SynonymImportRow,
};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};
use tauri::State;

const ADD: &str = "add";
const UPDATE: &str = "update";
const SAME: &str = "same";
const ERROR: &str = "error";

/// 행 번호 목록을 `2–4, 7` 모양으로. 연속 구간은 줄여 쓴다.
pub fn format_row_label(rows: &[i64]) -> String {
    let mut sorted: Vec<i64> = rows.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < sorted.len() {
        let start = sorted[i];
        let mut end = start;
        while i + 1 < sorted.len() && sorted[i + 1] == end + 1 {
            i += 1;
            end = sorted[i];
        }
        parts.push(if start == end { start.to_string() } else { format!("{start}–{end}") });
        i += 1;
    }
    parts.join(", ")
}

fn bool_label(v: bool) -> &'static str {
    if v { "TRUE" } else { "FALSE" }
}

/// TRUE/FALSE(trim, 대소문자 무시). 빈 칸은 None, 그 밖의 값은 Err.
fn parse_bool_cell(label: &str, raw: &str) -> Result<Option<bool>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    match t.to_ascii_lowercase().as_str() {
        "true" => Ok(Some(true)),
        "false" => Ok(Some(false)),
        _ => Err(format!("{label} 값 \"{t}\"를 알 수 없습니다 — TRUE 또는 FALSE")),
    }
}

/// 우선순위 상한. 화면(JS)은 숫자를 배정밀도로 받으므로 2^53-1을 넘으면 값이 바뀌어 보이고,
/// 그 값을 내보내면 다시 넣을 수 없다. 그래서 i64 대신 이 값까지만 받는다.
pub const PRIORITY_MAX: i64 = 9_007_199_254_740_991;

/// 0 이상 PRIORITY_MAX 이하 정수(trim). 빈 칸은 None.
fn parse_priority_cell(raw: &str) -> Result<Option<i64>, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let digits_only = t.bytes().all(|b| b.is_ascii_digit());
    match t.parse::<i64>() {
        Ok(n) if digits_only && n <= PRIORITY_MAX => Ok(Some(n)),
        _ => Err(format!("우선순위 \"{t}\"는 0 이상 {PRIORITY_MAX} 이하의 정수여야 합니다")),
    }
}

// ── 치환 규칙 ────────────────────────────────────────────────────

#[derive(Clone, Debug)]
struct ExistingRule {
    id: i64,
    old_text: String,
    new_text: String,
    is_regex: bool,
    enabled: bool,
    priority: i64,
}

fn load_existing_rules(conn: &Connection) -> Result<Vec<ExistingRule>, String> {
    let mut stmt = conn
        .prepare("SELECT id, old_text, new_text, is_regex, enabled, priority FROM ReplaceRule ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ExistingRule {
                id: r.get(0)?,
                old_text: r.get(1)?,
                new_text: r.get(2)?,
                is_regex: r.get::<_, i64>(3)? != 0,
                enabled: r.get::<_, i64>(4)? != 0,
                priority: r.get(5)?,
            })
        })
        .map_err(|e| e.to_string())?;
    rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

/// 판정된 한 행. 저장 경로가 쓰는 정보(`target`)를 함께 지닌다.
struct RulePlan {
    item: RuleImportItem,
    /// 갱신 대상 규칙 id. 추가·오류면 None.
    target: Option<i64>,
}

/// 해석까지 끝난 행(오류가 아닌 것).
struct ParsedRule {
    idx: usize,
    row: i64,
    old_text: String,
    new_text: String,
    is_regex: Option<bool>,
    enabled: Option<bool>,
    priority: Option<i64>,
}

fn rule_error(row: &RuleImportRow, is_regex: Option<bool>, enabled: Option<bool>, priority: Option<i64>, msg: String) -> RuleImportItem {
    RuleImportItem {
        row_label: row.row.to_string(),
        status: ERROR,
        old_text: row.old_text.clone(),
        new_text: row.new_text.clone(),
        is_regex,
        enabled,
        priority,
        changes: vec![],
        warnings: vec![],
        message: Some(msg),
    }
}

/// 치환 규칙 판정. 미리보기와 저장이 함께 쓴다(계획 §3).
fn judge_rules(existing: &[ExistingRule], rows: &[RuleImportRow]) -> (Vec<RulePlan>, ImportSummary) {
    let mut summary = ImportSummary::default();
    // 행 순서대로 자리를 잡아 두고 채운다(빈 행은 None).
    let mut plans: Vec<Option<RulePlan>> = Vec::with_capacity(rows.len());
    let mut parsed: Vec<ParsedRule> = Vec::new();

    // 1) 빈 행 · 값 해석
    for (idx, row) in rows.iter().enumerate() {
        let all_blank = [&row.old_text, &row.new_text, &row.is_regex, &row.enabled, &row.priority]
            .iter()
            .all(|s| s.trim().is_empty());
        if all_blank {
            summary.blank += 1;
            plans.push(None);
            continue;
        }
        let r = parse_bool_cell("정규식 사용", &row.is_regex);
        let e = parse_bool_cell("활성화", &row.enabled);
        let p = parse_priority_cell(&row.priority);
        let errs: Vec<String> = [&r.as_ref().err(), &e.as_ref().err(), &p.as_ref().err()]
            .iter()
            .filter_map(|x| x.map(|s| s.clone()))
            .collect();
        if !errs.is_empty() {
            let item = rule_error(row, r.ok().flatten(), e.ok().flatten(), p.ok().flatten(), errs.join(" / "));
            plans.push(Some(RulePlan { item, target: None }));
            continue;
        }
        plans.push(None); // 아래에서 채운다
        parsed.push(ParsedRule {
            idx,
            row: row.row,
            old_text: row.old_text.clone(),
            new_text: row.new_text.clone(),
            is_regex: r.unwrap(),
            enabled: e.unwrap(),
            priority: p.unwrap(),
        });
    }

    // 2) 파일 안 쌍 중복 — 뒤 행이 오류
    let mut first_pair_row: HashMap<(&str, &str), i64> = HashMap::new();
    let mut dup_err: HashMap<usize, String> = HashMap::new();
    for p in &parsed {
        let key = (p.old_text.as_str(), p.new_text.as_str());
        if let Some(first) = first_pair_row.get(&key) {
            dup_err.insert(p.idx, format!("{first}행과 찾을·바꿀 텍스트가 같습니다"));
        } else {
            first_pair_row.insert(key, p.row);
        }
    }

    // 3) 같은 규칙 판정 — 쌍 일치 단계 먼저(파일 순서와 무관하게), 그다음 찾을 텍스트 단계
    let by_pair: HashMap<(&str, &str), &ExistingRule> = existing
        .iter()
        .map(|r| ((r.old_text.as_str(), r.new_text.as_str()), r))
        .collect();
    let mut target: HashMap<usize, i64> = HashMap::new();
    let mut claimed_by_pair: HashSet<i64> = HashSet::new();
    // 값 해석에 실패한 행도 자기 쌍을 잡는다. 그 행이 가리킨 규칙을 다른 행이 찾을 텍스트 단계에서
    // 잡아 바꿔 버리지 않게 하기 위해서다(오류 행은 저장되지 않으므로 규칙은 그대로 남는다).
    for (idx, row) in rows.iter().enumerate() {
        let parse_failed = matches!(&plans[idx], Some(p) if p.item.status == ERROR);
        if parse_failed {
            if let Some(r) = by_pair.get(&(row.old_text.as_str(), row.new_text.as_str())) {
                claimed_by_pair.insert(r.id);
            }
        }
    }
    for p in parsed.iter().filter(|p| !dup_err.contains_key(&p.idx)) {
        if let Some(r) = by_pair.get(&(p.old_text.as_str(), p.new_text.as_str())) {
            target.insert(p.idx, r.id);
            claimed_by_pair.insert(r.id);
        }
    }
    let mut match_err: HashMap<usize, String> = HashMap::new();
    let mut claimed_by_old: HashMap<i64, i64> = HashMap::new(); // 규칙 id → 잡은 행 번호
    let pair_matched: HashSet<usize> = target.keys().copied().collect();
    for p in parsed.iter().filter(|p| !dup_err.contains_key(&p.idx) && !pair_matched.contains(&p.idx)) {
        let candidates: Vec<&ExistingRule> = existing
            .iter()
            .filter(|r| r.old_text == p.old_text && !claimed_by_pair.contains(&r.id))
            .collect();
        match candidates.len() {
            0 => {}
            1 => {
                let id = candidates[0].id;
                if let Some(first) = claimed_by_old.get(&id) {
                    match_err.insert(p.idx, format!("{first}행과 같은 기존 규칙을 갱신하려 합니다"));
                } else {
                    claimed_by_old.insert(id, p.row);
                    target.insert(p.idx, id);
                }
            }
            _ => {
                match_err.insert(
                    p.idx,
                    "찾을 텍스트가 같은 규칙이 여럿이라 갱신할 규칙을 정할 수 없습니다".to_string(),
                );
            }
        }
    }

    // 4) 최종 값(빈 칸 = 갱신은 유지, 추가는 기본값) · 검증 · 경고
    let by_id: HashMap<i64, &ExistingRule> = existing.iter().map(|r| (r.id, r)).collect();
    struct Draft {
        idx: usize,
        target: Option<i64>,
        old_text: String,
        new_text: String,
        is_regex: bool,
        enabled: bool,
        priority: Option<i64>,
        /// 파일에 적힌 우선순위(빈 칸이면 None). 새 규칙 우선순위의 기준값에 쓴다.
        explicit_priority: Option<i64>,
        warnings: Vec<String>,
    }
    let mut drafts: Vec<Draft> = Vec::new();
    for p in &parsed {
        let row = &rows[p.idx];
        if let Some(msg) = dup_err.get(&p.idx).or_else(|| match_err.get(&p.idx)) {
            plans[p.idx] = Some(RulePlan {
                item: rule_error(row, p.is_regex, p.enabled, p.priority, msg.clone()),
                target: None,
            });
            continue;
        }
        let t = target.get(&p.idx).and_then(|id| by_id.get(id).copied());
        let is_regex = p.is_regex.unwrap_or(t.map(|r| r.is_regex).unwrap_or(false));
        let enabled = p.enabled.unwrap_or(t.map(|r| r.enabled).unwrap_or(true));
        let priority = p.priority.or(t.map(|r| r.priority));
        if let Err(msg) = validate_replace_rule_for_save(&p.old_text, &p.new_text, is_regex, enabled) {
            plans[p.idx] = Some(RulePlan {
                item: rule_error(row, Some(is_regex), Some(enabled), priority, msg),
                target: None,
            });
            continue;
        }
        let mut warnings = Vec::new();
        if p.old_text.trim() != p.old_text {
            warnings.push("찾을 텍스트 앞뒤에 공백이 있습니다".to_string());
        }
        if let Some(r) = t {
            if r.is_regex != is_regex && p.new_text.contains('$') {
                warnings.push("정규식 사용이 바뀌어 바꿀 텍스트의 $ 해석이 달라집니다".to_string());
            }
        }
        drafts.push(Draft {
            idx: p.idx,
            target: t.map(|r| r.id),
            old_text: p.old_text.clone(),
            new_text: p.new_text.clone(),
            is_regex,
            enabled,
            priority,
            explicit_priority: p.priority,
            warnings,
        });
    }

    // 5) UNIQUE(old_text, new_text) — 결과끼리, 또는 손대지 않는 기존 규칙과 겹치면 오류.
    //    정확 비교에서는 쌍 일치 단계가 먼저 잡으므로 닿지 않지만, 저장에서 터지지 않게 둔다.
    let touched: HashSet<i64> = drafts.iter().filter_map(|d| d.target).collect();
    let mut final_pairs: HashMap<(String, String), i64> = existing
        .iter()
        .filter(|r| !touched.contains(&r.id))
        .map(|r| ((r.old_text.clone(), r.new_text.clone()), -1))
        .collect();
    let mut kept: Vec<Draft> = Vec::new();
    for d in drafts {
        let key = (d.old_text.clone(), d.new_text.clone());
        if let Some(&other) = final_pairs.get(&key) {
            let msg = if other < 0 {
                "같은 찾을·바꿀 텍스트의 규칙이 이미 있습니다".to_string()
            } else {
                format!("{other}행의 결과와 찾을·바꿀 텍스트가 같습니다")
            };
            plans[d.idx] = Some(RulePlan {
                item: rule_error(&rows[d.idx], Some(d.is_regex), Some(d.enabled), d.priority, msg),
                target: None,
            });
            continue;
        }
        final_pairs.insert(key, rows[d.idx].row);
        kept.push(d);
    }

    // 6) 새 규칙의 빈 우선순위: max(DB, 파일의 오류 아닌 행) + 1부터 파일 순서대로
    let base = existing
        .iter()
        .map(|r| r.priority)
        .chain(kept.iter().filter_map(|d| d.explicit_priority))
        .max();
    let mut next: Option<i64> = match base {
        None => Some(0),
        Some(b) => b.checked_add(1).filter(|n| *n <= PRIORITY_MAX),
    };

    for d in kept {
        let row = &rows[d.idx];
        let priority = match d.priority {
            Some(p) => p,
            None => match next {
                Some(n) => {
                    next = n.checked_add(1).filter(|n| *n <= PRIORITY_MAX);
                    n
                }
                None => {
                    plans[d.idx] = Some(RulePlan {
                        item: rule_error(row, Some(d.is_regex), Some(d.enabled), None, "매길 우선순위가 너무 큽니다".to_string()),
                        target: None,
                    });
                    continue;
                }
            },
        };
        let (status, changes) = match d.target.and_then(|id| by_id.get(&id).copied()) {
            None => (ADD, vec![]),
            Some(r) => {
                let mut ch = Vec::new();
                if r.new_text != d.new_text {
                    ch.push(format!("바꿀 텍스트 \"{}\" → \"{}\"", r.new_text, d.new_text));
                }
                if r.is_regex != d.is_regex {
                    ch.push(format!("정규식 사용 {} → {}", bool_label(r.is_regex), bool_label(d.is_regex)));
                }
                if r.enabled != d.enabled {
                    ch.push(format!("활성화 {} → {}", bool_label(r.enabled), bool_label(d.enabled)));
                }
                if r.priority != priority {
                    ch.push(format!("우선순위 {} → {}", r.priority, priority));
                }
                (if ch.is_empty() { SAME } else { UPDATE }, ch)
            }
        };
        plans[d.idx] = Some(RulePlan {
            item: RuleImportItem {
                row_label: row.row.to_string(),
                status,
                old_text: d.old_text,
                new_text: d.new_text,
                is_regex: Some(d.is_regex),
                enabled: Some(d.enabled),
                priority: Some(priority),
                changes,
                warnings: d.warnings,
                message: None,
            },
            target: d.target,
        });
    }

    let plans: Vec<RulePlan> = plans.into_iter().flatten().collect();
    for p in &plans {
        match p.item.status {
            ADD => summary.add += 1,
            UPDATE => summary.update += 1,
            SAME => summary.same += 1,
            _ => summary.error += 1,
        }
    }
    (plans, summary)
}

pub fn preview_replace_rule_import_impl(
    conn: &Connection,
    rows: &[RuleImportRow],
) -> Result<ImportPreview<RuleImportItem>, String> {
    let existing = load_existing_rules(conn)?;
    let (plans, summary) = judge_rules(&existing, rows);
    Ok(ImportPreview { items: plans.into_iter().map(|p| p.item).collect(), summary })
}

pub fn import_replace_rules_impl(conn: &Connection, rows: &[RuleImportRow]) -> Result<ImportResult, String> {
    with_transaction(conn, || {
        let existing = load_existing_rules(conn)?;
        let (plans, summary) = judge_rules(&existing, rows);
        for p in &plans {
            let it = &p.item;
            let (Some(is_regex), Some(enabled), Some(priority)) = (it.is_regex, it.enabled, it.priority) else {
                continue; // 오류 행
            };
            match it.status {
                ADD => {
                    conn.execute(
                        "INSERT INTO ReplaceRule (old_text, new_text, is_regex, enabled, priority) VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![it.old_text, it.new_text, is_regex as i64, enabled as i64, priority],
                    )
                    .map_err(|e| format!("{}행 규칙을 추가하지 못했습니다: {e}", it.row_label))?;
                }
                UPDATE => {
                    let id = p.target.ok_or_else(|| format!("{}행: 갱신 대상이 없습니다", it.row_label))?;
                    let n = conn
                        .execute(
                            "UPDATE ReplaceRule SET old_text=?1, new_text=?2, is_regex=?3, enabled=?4, priority=?5,
                                 updated_at=datetime('now') WHERE id=?6",
                            rusqlite::params![it.old_text, it.new_text, is_regex as i64, enabled as i64, priority, id],
                        )
                        .map_err(|e| format!("{}행 규칙을 갱신하지 못했습니다: {e}", it.row_label))?;
                    if n != 1 {
                        return Err(format!("{}행: 갱신할 규칙을 찾지 못했습니다", it.row_label));
                    }
                }
                _ => {}
            }
        }
        Ok(ImportResult {
            added: summary.add,
            updated: summary.update,
            same: summary.same,
            skipped: summary.error,
            blank: summary.blank,
        })
    })
}

// ── 유의어 ───────────────────────────────────────────────────────

struct ExistingGroup {
    id: i64,
    name: String,
    words: Vec<String>,
}

fn load_existing_groups(conn: &Connection) -> Result<Vec<ExistingGroup>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT g.id, g.name, i.word FROM SynonymGroup g
             LEFT JOIN SynonymItem i ON i.group_id = g.id ORDER BY g.id, i.word",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?)))
        .map_err(|e| e.to_string())?;
    let mut out: Vec<ExistingGroup> = Vec::new();
    for row in rows {
        let (id, name, word) = row.map_err(|e| e.to_string())?;
        if out.last().map(|g| g.id) != Some(id) {
            out.push(ExistingGroup { id, name, words: vec![] });
        }
        if let Some(w) = word {
            out.last_mut().unwrap().words.push(w);
        }
    }
    Ok(out)
}

struct SynonymPlan {
    item: SynonymImportItem,
    /// 단어를 넣을 기존 그룹. 새 그룹이면 None(저장 때 만든다).
    target: Option<i64>,
}

/// 유의어 판정(계획 §4). 입력은 trim, 기존 값과는 trim한 값끼리 비교, DB 값은 그대로.
fn judge_synonyms(existing: &[ExistingGroup], rows: &[SynonymImportRow]) -> (Vec<SynonymPlan>, ImportSummary) {
    let mut summary = ImportSummary::default();

    // trim한 이름 → 기존 그룹들(공백만 다른 그룹은 하나로 본다)
    let mut by_name: HashMap<String, Vec<&ExistingGroup>> = HashMap::new();
    for g in existing {
        by_name.entry(g.name.trim().to_string()).or_default().push(g);
    }

    // 결과 순서: 오류 행과 그룹을 각각 처음 나온 자리에.
    enum Slot {
        Error(SynonymImportItem),
        Group(String),
    }
    let mut slots: Vec<Slot> = Vec::new();
    let mut groups: HashMap<String, (Vec<i64>, Vec<String>)> = HashMap::new(); // 이름 → (행들, 단어들 파일 순서)
    for row in rows {
        let g = row.group.trim();
        let w = row.word.trim();
        if g.is_empty() && w.is_empty() {
            summary.blank += 1;
            continue;
        }
        if g.is_empty() {
            summary.error += 1;
            slots.push(Slot::Error(SynonymImportItem {
                row_label: row.row.to_string(),
                status: ERROR,
                group: row.group.clone(),
                words: vec![],
                added: vec![],
                warnings: vec![],
                message: Some("그룹 이름이 비어 있습니다".to_string()),
            }));
            continue;
        }
        let entry = groups.entry(g.to_string()).or_insert_with(|| {
            slots.push(Slot::Group(g.to_string()));
            (vec![], vec![])
        });
        entry.0.push(row.row);
        if !w.is_empty() {
            entry.1.push(w.to_string());
        }
    }

    let mut plans = Vec::new();
    for slot in slots {
        let name = match slot {
            Slot::Error(item) => {
                plans.push(SynonymPlan { item, target: None });
                continue;
            }
            Slot::Group(name) => name,
        };
        let (row_nums, file_words) = &groups[&name];
        let olds: &[&ExistingGroup] = by_name.get(&name).map(|v| v.as_slice()).unwrap_or(&[]);
        let mut warnings = Vec::new();
        if olds.len() > 1 {
            warnings.push("공백만 다른 그룹이 여럿 있어 하나로 보고 판정했습니다".to_string());
        }
        // 이미 있는 단어(trim) — 표시 순서는 기존 그룹들의 순서대로
        let mut have: Vec<String> = Vec::new();
        let mut have_set: HashSet<String> = HashSet::new();
        for g in olds {
            for w in &g.words {
                let t = w.trim().to_string();
                if have_set.insert(t.clone()) {
                    have.push(t);
                }
            }
        }
        let mut added: Vec<String> = Vec::new();
        for w in file_words {
            if have_set.insert(w.clone()) {
                added.push(w.clone());
            }
        }
        // 새 단어는 이름이 이미 trim된 그룹에, 없으면 id가 가장 작은 그룹에
        let target = olds
            .iter()
            .find(|g| g.name == name)
            .or_else(|| olds.iter().min_by_key(|g| g.id))
            .map(|g| g.id);
        let status = match target {
            None => ADD,
            Some(_) if added.is_empty() => SAME,
            Some(_) => UPDATE,
        };
        match status {
            ADD => summary.add += 1,
            UPDATE => summary.update += 1,
            _ => summary.same += 1,
        }
        let mut words = have;
        words.extend(added.iter().cloned());
        plans.push(SynonymPlan {
            item: SynonymImportItem {
                row_label: format_row_label(row_nums),
                status,
                group: name,
                words,
                added,
                warnings,
                message: None,
            },
            target,
        });
    }
    (plans, summary)
}

pub fn preview_synonym_import_impl(
    conn: &Connection,
    rows: &[SynonymImportRow],
) -> Result<ImportPreview<SynonymImportItem>, String> {
    let existing = load_existing_groups(conn)?;
    let (plans, summary) = judge_synonyms(&existing, rows);
    Ok(ImportPreview { items: plans.into_iter().map(|p| p.item).collect(), summary })
}

pub fn import_synonyms_impl(conn: &Connection, rows: &[SynonymImportRow]) -> Result<ImportResult, String> {
    with_transaction(conn, || {
        let existing = load_existing_groups(conn)?;
        let (plans, summary) = judge_synonyms(&existing, rows);
        for p in &plans {
            let it = &p.item;
            let group_id = match it.status {
                ADD => create_synonym_group_impl(conn, &it.group)
                    .map_err(|e| format!("그룹 \"{}\"를 만들지 못했습니다: {e}", it.group))?,
                UPDATE => p.target.ok_or_else(|| format!("그룹 \"{}\": 단어를 넣을 그룹이 없습니다", it.group))?,
                _ => continue,
            };
            for w in &it.added {
                conn.execute(
                    "INSERT INTO SynonymItem (group_id, word) VALUES (?1, ?2)",
                    rusqlite::params![group_id, w],
                )
                .map_err(|e| format!("그룹 \"{}\"에 \"{w}\"를 더하지 못했습니다: {e}", it.group))?;
            }
        }
        Ok(ImportResult {
            added: summary.add,
            updated: summary.update,
            same: summary.same,
            skipped: summary.error,
            blank: summary.blank,
        })
    })
}

// ── Tauri 커맨드 ─────────────────────────────────────────────────

#[tauri::command]
pub fn preview_replace_rule_import(
    rows: Vec<RuleImportRow>,
    state: State<DbState>,
) -> Result<ImportPreview<RuleImportItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    preview_replace_rule_import_impl(conn, &rows)
}

#[tauri::command]
pub fn import_replace_rules(
    rows: Vec<RuleImportRow>,
    state: State<DbState>,
    cache: State<ReplaceCacheState>,
) -> Result<ImportResult, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    let result = import_replace_rules_impl(conn, &rows)?;
    drop(guard);
    cache.lock().map_err(|e| e.to_string())?.invalidate();
    Ok(result)
}

#[tauri::command]
pub fn preview_synonym_import(
    rows: Vec<SynonymImportRow>,
    state: State<DbState>,
) -> Result<ImportPreview<SynonymImportItem>, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    preview_synonym_import_impl(conn, &rows)
}

#[tauri::command]
pub fn import_synonyms(rows: Vec<SynonymImportRow>, state: State<DbState>) -> Result<ImportResult, String> {
    let guard = state.0.lock().map_err(|e| e.to_string())?;
    let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
    import_synonyms_impl(conn, &rows)
}
