//! 유사도 검증(#59) 커맨드. DB에서 범위별 기록을 읽어(복호화 포함) `crate::similarity`에 넘기고,
//! 결과를 화면용 구조로 돌려준다. DB를 바꾸지 않는다.
//!
//! - 활동 단위: 활동마다 따로. 그 활동에 문장이 적힌 모든 학생끼리 비교한다(영역 배정과 무관).
//! - 영역 단위: 영역마다 따로. 영역에 배정된 학생마다 그 영역 활동들의 문장을 활동 이름순으로 이어
//!   한 기록으로 비교한다(기록 화면 미리보기·내보내기와 같은 순서).
//! - 기록이 없는 범위는 결과에서 뺀다. 하나뿐인 범위는 비교할 상대가 없어 그룹이 비지만 범위로는 남는다(검증한 범위 수에 든다).

use crate::commands::crypto::resolve_data_key;
use crate::crypto::maybe_decrypt;
use crate::similarity::{analyze_scope, diff_texts, DiffKind, Doc, DocPart, MarkedPart};
use crate::state::{CryptoStateHandle, DbState};
use crate::text::{is_blank, sort_by_name};
use crate::types::AreaRef;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use tauri::State;

/// 화면으로 넘기는 그룹 수 상한(전체 범위 합). 넘으면 잘라 내고 `truncated`로 알린다.
pub const MAX_GROUPS_TOTAL: usize = 500;

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SimilarityUnit {
    Area,
    Activity,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimStudent {
    pub id: i64,
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub name: String,
    /// 이 기록을 기록 화면에서 열 수 있는 영역(이름순). 활동 단위: 그 활동이 속하고 학생이 배정된 영역,
    /// 영역 단위: 그 범위의 영역. 비었으면 칸이 없다.
    pub areas: Vec<AreaRef>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimSeg {
    pub text: String,
    pub cluster: Option<u32>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimPart {
    pub activity_id: i64,
    pub activity_name: String,
    pub segs: Vec<SimSeg>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimEntry {
    pub student: SimStudent,
    /// 이 기록이 모든 상대와 낸 가장 높은 값(화면의 거르기 기준). 반복 표현의 기록은 0이다.
    pub best_pct: u32,
    pub best_run: u32,
    pub parts: Vec<SimPart>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimMember {
    pub student: SimStudent,
    pub best_pct: u32,
    pub best_run: u32,
    pub parts: Vec<SimPart>,
    pub overlap: u32,
    pub cosine: u32,
    pub run: u32,
    pub overlap_chars: u32,
    pub guest: bool,
    pub host_pct: Option<u32>,
    pub host_run: Option<u32>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimGroup {
    pub rep: SimEntry,
    pub members: Vec<SimMember>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimPhrase {
    pub text: String,
    pub records: Vec<SimEntry>,
    /// 표현을 조금 바꿔 쓴 기록. `variant`는 그 기록에 쓰인 변형의 원문.
    pub variants: Vec<SimVariant>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimVariant {
    pub student: SimStudent,
    pub parts: Vec<SimPart>,
    pub variant: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimScope {
    pub id: i64,
    pub name: String,
    /// 활동 단위: 비교에 들어간 학생이 한 명이라도 배정된 소속 영역 이름들(이름순). 영역 단위·모아 비교: 빈 목록.
    pub areas: Vec<String>,
    pub record_count: usize,
    pub groups: Vec<SimGroup>,
    pub phrases: Vec<SimPhrase>,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimilarityReport {
    pub scopes: Vec<SimScope>,
    /// 비교한 기록 수(범위 합). 같은 학생이 여러 범위에 있으면 범위마다 센다.
    pub record_count: usize,
    pub student_count: usize,
    pub pair_count: usize,
    pub truncated: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct SimDiffSeg {
    /// "same" | "a" | "b"
    pub kind: &'static str,
    pub text: String,
}

/// 범위 하나의 입력: 범위 정보 + 학생별 기록.
pub struct ScopeInput {
    pub id: i64,
    pub name: String,
    pub areas: Vec<String>,
    pub students: Vec<SimStudent>,
    pub docs: Vec<Doc>,
}

fn err(e: rusqlite::Error) -> String {
    e.to_string()
}

/// 모아 비교(`pooled`)한 범위의 이름.
pub const POOLED_SCOPE_NAME: &str = "선택한 활동 전체";

/// 범위 목록을 읽는다. `scope_ids`가 None이면 전부, Some이면 그 id만(순서는 이름순, `text::sort_by_name`).
/// `pooled`는 활동 단위에서만 뜻이 있다: 고른 활동의 기록을 한 범위(id 0)에 모아 서로 비교한다. 같은 학생이
/// 여러 활동에 같은 글을 쓴 것도 비교 대상이다. 영역 단위에서는 무시한다.
pub fn load_scopes(
    conn: &Connection,
    unit: SimilarityUnit,
    scope_ids: Option<&[i64]>,
    pooled: bool,
    key: Option<[u8; 32]>,
) -> Result<Vec<ScopeInput>, String> {
    let wanted = |id: i64| scope_ids.is_none_or(|ids| ids.contains(&id));
    let mut out = Vec::new();
    match unit {
        SimilarityUnit::Activity => {
            let mut stmt = conn.prepare("SELECT id, name FROM Activity").map_err(err)?;
            let mut acts: Vec<(i64, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(err)?
                .collect::<Result<_, _>>()
                .map_err(err)?;
            sort_by_name(&mut acts, |a| (a.1.as_str(), a.0));
            let mut rec_stmt = conn
                .prepare(
                    "SELECT s.id, s.grade, s.class_num, s.number, s.name, ar.content
                     FROM ActivityRecord ar JOIN Student s ON s.id = ar.student_id
                     WHERE ar.activity_id = ?1 AND ar.content != ''
                     ORDER BY s.grade, s.class_num, s.number, s.id",
                )
                .map_err(err)?;
            // 활동이 속한 영역 중 학생이 배정된 곳(이름순). 영역마다 "기록에서 열기" 단추가 된다.
            let mut open_stmt = conn
                .prepare(
                    "SELECT x.student_id, a.id, a.name FROM Area a
                     JOIN AreaActivity aa ON aa.area_id = a.id
                     JOIN AreaStudent x ON x.area_id = a.id
                     WHERE aa.activity_id = ?1",
                )
                .map_err(err)?;
            for (act_id, act_name) in acts.into_iter().filter(|(id, _)| wanted(*id)) {
                let mut open_rows: Vec<(i64, i64, String)> = open_stmt
                    .query_map([act_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(err)?
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                // 이름순으로 세운 뒤 학생마다 모은다.
                sort_by_name(&mut open_rows, |r| (r.2.as_str(), r.1));
                let mut assigned: HashMap<i64, Vec<AreaRef>> = HashMap::new();
                for (student_id, area_id, area_name) in &open_rows {
                    assigned.entry(*student_id).or_default().push(AreaRef { id: *area_id, name: area_name.clone() });
                }
                let rows: Vec<(i64, i64, i64, i64, String, String)> = rec_stmt
                    .query_map([act_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))
                    .map_err(err)?
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                let mut students = Vec::new();
                let mut docs = Vec::new();
                for (id, grade, class_num, number, name, content) in rows {
                    let text = maybe_decrypt(content, key)?;
                    if is_blank(&text) {
                        continue;
                    }
                    students.push(SimStudent {
                        id,
                        grade,
                        class_num,
                        number,
                        name: maybe_decrypt(name, key)?,
                        areas: assigned.get(&id).cloned().unwrap_or_default(),
                    });
                    docs.push(Doc {
                        student_id: id,
                        parts: vec![DocPart { activity_id: act_id, activity_name: act_name.clone(), text }],
                    });
                }
                let included: HashSet<i64> = students.iter().map(|s| s.id).collect();
                let mut seen = HashSet::new();
                let areas: Vec<String> = open_rows
                    .into_iter()
                    .filter(|(student_id, area_id, _)| included.contains(student_id) && seen.insert(*area_id))
                    .map(|r| r.2)
                    .collect();
                // 영역은 학생 순이 아니라 영역 순으로 읽은 목록에서 거르므로 이름순이 유지된다.
                out.push(ScopeInput { id: act_id, name: act_name, areas, students, docs });
            }
        }
        SimilarityUnit::Area => {
            let mut stmt = conn.prepare("SELECT id, name FROM Area").map_err(err)?;
            let mut areas: Vec<(i64, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map_err(err)?
                .collect::<Result<_, _>>()
                .map_err(err)?;
            sort_by_name(&mut areas, |a| (a.1.as_str(), a.0));
            let mut act_stmt = conn
                .prepare(
                    "SELECT act.id, act.name FROM Activity act JOIN AreaActivity aa ON aa.activity_id = act.id
                     WHERE aa.area_id = ?1",
                )
                .map_err(err)?;
            let mut stu_stmt = conn
                .prepare(
                    "SELECT s.id, s.grade, s.class_num, s.number, s.name FROM Student s
                     JOIN AreaStudent x ON x.student_id = s.id WHERE x.area_id = ?1
                     ORDER BY s.grade, s.class_num, s.number, s.id",
                )
                .map_err(err)?;
            let mut rec_stmt = conn
                .prepare(
                    "SELECT ar.activity_id, ar.student_id, ar.content FROM ActivityRecord ar
                     JOIN AreaActivity aa ON aa.activity_id = ar.activity_id
                     JOIN AreaStudent x ON x.student_id = ar.student_id AND x.area_id = aa.area_id
                     WHERE aa.area_id = ?1 AND ar.content != ''",
                )
                .map_err(err)?;
            for (area_id, area_name) in areas.into_iter().filter(|(id, _)| wanted(*id)) {
                let mut acts: Vec<(i64, String)> = act_stmt
                    .query_map([area_id], |r| Ok((r.get(0)?, r.get(1)?)))
                    .map_err(err)?
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                sort_by_name(&mut acts, |a| (a.1.as_str(), a.0));
                let stus: Vec<(i64, i64, i64, i64, String)> = stu_stmt
                    .query_map([area_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
                    .map_err(err)?
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                let mut recs: HashMap<(i64, i64), String> = HashMap::new();
                let rows: Vec<(i64, i64, String)> = rec_stmt
                    .query_map([area_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .map_err(err)?
                    .collect::<Result<_, _>>()
                    .map_err(err)?;
                for (a, s, c) in rows {
                    recs.insert((a, s), maybe_decrypt(c, key)?);
                }
                let mut students = Vec::new();
                let mut docs = Vec::new();
                for (id, grade, class_num, number, name) in stus {
                    let parts: Vec<DocPart> = acts
                        .iter()
                        .filter_map(|(aid, aname)| {
                            recs.get(&(*aid, id)).filter(|t| !is_blank(t)).map(|t| DocPart {
                                activity_id: *aid,
                                activity_name: aname.clone(),
                                text: t.clone(),
                            })
                        })
                        .collect();
                    if parts.is_empty() {
                        continue;
                    }
                    students.push(SimStudent {
                        id,
                        grade,
                        class_num,
                        number,
                        name: maybe_decrypt(name, key)?,
                        areas: vec![AreaRef { id: area_id, name: area_name.clone() }],
                    });
                    docs.push(Doc { student_id: id, parts });
                }
                out.push(ScopeInput { id: area_id, name: area_name, areas: vec![], students, docs });
            }
        }
    }
    if pooled && unit == SimilarityUnit::Activity {
        let mut merged = ScopeInput {
            id: 0,
            name: POOLED_SCOPE_NAME.to_string(),
            areas: vec![],
            students: vec![],
            docs: vec![],
        };
        for s in out {
            merged.students.extend(s.students);
            merged.docs.extend(s.docs);
        }
        return Ok(vec![merged]);
    }
    Ok(out)
}

fn to_parts(parts: Vec<MarkedPart>) -> Vec<SimPart> {
    parts
        .into_iter()
        .map(|p| SimPart {
            activity_id: p.activity_id,
            activity_name: p.activity_name,
            segs: p.segs.into_iter().map(|s| SimSeg { text: s.text, cluster: s.cluster }).collect(),
        })
        .collect()
}

/// 읽어 온 범위들을 분석해 보고서로 만든다(DB 없이 돌므로 잠금 밖에서 부른다).
pub fn analyze_scopes(inputs: Vec<ScopeInput>) -> SimilarityReport {
    let mut scopes = Vec::new();
    let mut record_count = 0;
    let mut pair_count = 0;
    let mut student_ids = std::collections::HashSet::new();
    let mut analyzed: Vec<_> = inputs
        .into_iter()
        .filter(|input| !input.docs.is_empty())
        .map(|input| {
            let a = analyze_scope(&input.docs);
            (input, a)
        })
        .collect();
    // 상한은 범위 순서가 아니라 전체에서 비슷한 정도가 높은 그룹부터 채운다. 범위 안 순서는 그대로다.
    let mut order: Vec<(u32, usize, usize)> = analyzed
        .iter()
        .enumerate()
        .flat_map(|(s, (_, a))| a.groups.iter().enumerate().map(move |(g, group)| (group.rank(), s, g)))
        .collect();
    order.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let truncated = order.len() > MAX_GROUPS_TOTAL;
    let mut keep = vec![0usize; analyzed.len()];
    for &(_, s, _) in order.iter().take(MAX_GROUPS_TOTAL) {
        keep[s] += 1;
    }
    // 범위 안의 그룹은 이미 rank 순이라 앞에서 keep개를 남기면 된다.
    for ((_, a), n) in analyzed.iter_mut().zip(keep) {
        a.groups.truncate(n);
    }
    for (input, a) in analyzed {
        record_count += input.docs.len();
        student_ids.extend(input.students.iter().map(|s| s.id));
        pair_count += a.pair_count;
        let groups = a.groups;
        let st = |i: usize| input.students[i].clone();
        let groups = groups
            .into_iter()
            .map(|g| SimGroup {
                rep: SimEntry { student: st(g.rep), best_pct: g.rep_best.pct, best_run: g.rep_best.run, parts: to_parts(g.rep_parts) },
                members: g
                    .members
                    .into_iter()
                    .map(|m| SimMember {
                        student: st(m.doc),
                        best_pct: m.best.pct,
                        best_run: m.best.run,
                        parts: to_parts(m.parts),
                        overlap: m.overlap,
                        cosine: m.cosine,
                        run: m.run,
                        overlap_chars: m.overlap_chars,
                        guest: m.guest,
                        host_pct: m.host.map(|h| h.pct),
                        host_run: m.host.map(|h| h.run),
                    })
                    .collect(),
            })
            .collect();
        let phrases = a
            .phrases
            .into_iter()
            .map(|p| SimPhrase {
                text: p.text,
                records: p.records.into_iter().map(|(d, parts)| SimEntry { student: st(d), best_pct: 0, best_run: 0, parts: to_parts(parts) }).collect(),
                variants: p
                    .variants
                    .into_iter()
                    .map(|(d, parts, variant)| SimVariant { student: st(d), parts: to_parts(parts), variant })
                    .collect(),
            })
            .collect();
        scopes.push(SimScope {
            id: input.id,
            name: input.name,
            areas: input.areas,
            record_count: input.docs.len(),
            groups,
            phrases,
        });
    }
    SimilarityReport { scopes, record_count, student_count: student_ids.len(), pair_count, truncated }
}

/// 읽기와 계산을 한 번에 하는 테스트용 진입점. 커맨드는 잠금을 짧게 쥐려고 둘을 나눠 부른다.
#[cfg(test)]
pub fn check_similarity_impl(
    conn: &Connection,
    unit: SimilarityUnit,
    scope_ids: Option<&[i64]>,
    pooled: bool,
    key: Option<[u8; 32]>,
) -> Result<SimilarityReport, String> {
    Ok(analyze_scopes(load_scopes(conn, unit, scope_ids, pooled, key)?))
}

/// 유사도 검증. 읽기는 DB 잠금 안에서, 계산은 잠금을 놓고 별도 스레드에서 한다 —
/// 한 학년 규모면 수 초가 걸릴 수 있어 그동안 다른 커맨드(저장 등)와 화면을 막지 않기 위해서다.
#[tauri::command]
pub async fn check_similarity(
    unit: SimilarityUnit,
    scope_ids: Option<Vec<i64>>,
    pooled: bool,
    state: State<'_, DbState>,
    crypto: State<'_, CryptoStateHandle>,
) -> Result<SimilarityReport, String> {
    let inputs = {
        let guard = state.0.lock().map_err(|e| e.to_string())?;
        let conn = guard.as_ref().ok_or_else(|| "DB가 열려있지 않습니다.".to_string())?;
        let key = resolve_data_key(conn, &crypto)?;
        load_scopes(conn, unit, scope_ids.as_deref(), pooled, key)?
    };
    tauri::async_runtime::spawn_blocking(move || analyze_scopes(inputs))
        .await
        .map_err(|e| format!("유사도 계산 중 오류가 발생했습니다: {e}"))
}

pub fn diff_records_impl(a: &str, b: &str) -> Vec<SimDiffSeg> {
    diff_texts(a, b)
        .into_iter()
        .map(|(k, text)| SimDiffSeg {
            kind: match k {
                DiffKind::Same => "same",
                DiffKind::OnlyA => "a",
                DiffKind::OnlyB => "b",
            },
            text,
        })
        .collect()
}

/// 두 기록 대조. DB를 읽지 않는 순수 계산이다.
#[tauri::command]
pub fn diff_records(a: String, b: String) -> Vec<SimDiffSeg> {
    diff_records_impl(&a, &b)
}
