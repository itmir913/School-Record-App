//! 공백뿐인 기록 판정과 영역·활동 이름 순서(`text.rs`), 그리고 그 규칙을 쓰는 조회·저장 경로.

use super::{insert_activity, insert_area, insert_record, insert_student, setup_test_db};
use crate::commands::activity::get_activities_impl;
use crate::commands::area::get_areas_impl;
use crate::commands::record::{
    bulk_import_records_impl, bulk_quick_replace_impl, get_activity_records_impl,
    get_area_grid_impl, get_student_overview_impl, preview_import_records_impl,
    upsert_record_impl,
};
use crate::commands::replace::{apply_replace_impl, preview_replace_impl};
use crate::commands::similarity::{load_scopes, SimilarityUnit};
use crate::commands::synonym::get_all_records_for_inspect_impl;
use crate::crypto::{encrypt, maybe_decrypt};
use crate::state::ReplaceCache;
use crate::text::{blank_to_empty, compare_names, is_blank};
use crate::types::ImportRecordInput;
use rusqlite::Connection;
use std::cmp::Ordering;

const KEY: [u8; 32] = [7u8; 32];

fn cache() -> ReplaceCache {
    ReplaceCache { ruleset_version: 0, entries: std::collections::HashMap::new() }
}

fn link(conn: &Connection, area_id: i64, activity_id: i64) {
    conn.execute(
        "INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, activity_id],
    )
    .unwrap();
}

fn assign(conn: &Connection, area_id: i64, student_id: i64) {
    conn.execute(
        "INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)",
        rusqlite::params![area_id, student_id],
    )
    .unwrap();
}

fn stored(conn: &Connection, activity_id: i64, student_id: i64) -> String {
    conn.query_row(
        "SELECT content FROM ActivityRecord WHERE activity_id = ?1 AND student_id = ?2",
        rusqlite::params![activity_id, student_id],
        |r| r.get(0),
    )
    .unwrap()
}

fn history_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM ActivityRecordHistory", [], |r| r.get(0)).unwrap()
}

/// 이름 목록을 비교 함수로 정렬해 이름만 돌려준다(id는 넣은 순서).
fn sorted(names: &[&str]) -> Vec<String> {
    let mut v: Vec<(String, i64)> = names.iter().enumerate().map(|(i, n)| (n.to_string(), i as i64)).collect();
    v.sort_by(|a, b| compare_names((&a.0, a.1), (&b.0, b.1)));
    v.into_iter().map(|x| x.0).collect()
}

// ── is_blank / blank_to_empty ────────────────────────────────

#[test]
fn is_blank_matches_frontend_set() {
    // recordText.test.ts의 isBlankText와 같은 입력
    for s in ["", " ", "\n", "\r\n", "\t", "\u{3000}", "\u{00A0}", "\u{FEFF}", "\u{0085}", " \u{0085}\n", "\u{2028}\u{205F}"] {
        assert!(is_blank(s), "공백뿐: {s:?}");
    }
    for s in [" a ", "\u{0085}가", "\u{200B}"] {
        assert!(!is_blank(s), "글 있음: {s:?}");
    }
}

#[test]
fn blank_to_empty_keeps_text() {
    assert_eq!(blank_to_empty(" \n\t"), "");
    assert_eq!(blank_to_empty("\u{0085}"), "");
    assert_eq!(blank_to_empty(" 가 "), " 가 ");
}

// ── compare_names ────────────────────────────────────────────

#[test]
fn names_digits_then_hangul_then_latin() {
    assert_eq!(sorted(&["AI 수학", "인공지능 기초", "2학년 자율"]), ["2학년 자율", "인공지능 기초", "AI 수학"]);
}

#[test]
fn names_symbols_come_first() {
    assert_eq!(sorted(&["가", "(공통) 가", " 가", "1"]), [" 가", "(공통) 가", "1", "가"]);
}

#[test]
fn names_natural_number_order() {
    assert_eq!(sorted(&["10반", "2반", "1반"]), ["1반", "2반", "10반"]);
    // 정수로 바꾸지 않으므로 아주 긴 숫자도 넘치지 않는다.
    assert_eq!(
        sorted(&["99999999999999999999999", "100000000000000000000000", "3"]),
        ["3", "99999999999999999999999", "100000000000000000000000"]
    );
}

#[test]
fn names_leading_zero_is_deterministic() {
    // 값이 같으면 (대소문자, 원문) 사전식 비교로 갈린다 — 넣은 순서와 무관하게 늘 같다.
    assert_eq!(sorted(&["2", "02"]), ["2", "02"]);
    assert_eq!(sorted(&["02", "2"]), ["2", "02"]);
    assert_eq!(sorted(&["2반", "02반", "10반"]), ["2반", "02반", "10반"]);
}

#[test]
fn names_latin_ignores_case_lowercase_first() {
    assert_eq!(sorted(&["b", "A", "a", "B"]), ["a", "A", "b", "B"]);
    // 이진 순서라면 대문자 영문이 먼저다
    assert_eq!(sorted(&["Zeta", "alpha"]), ["alpha", "Zeta"]);
}

#[test]
fn names_nfd_hangul_sorts_like_nfc() {
    let nfd_ga = "\u{1100}\u{1161}"; // 가 (NFD)
    let nfd_gak = "\u{1100}\u{1161}\u{11A8}"; // 각 (NFD)
    assert_eq!(compare_names((nfd_ga, 1), ("나", 2)), Ordering::Less);
    assert_eq!(compare_names(("가", 1), (nfd_gak, 2)), Ordering::Less);
    assert_eq!(compare_names((nfd_gak, 1), ("갂", 2)), Ordering::Less);
    // 같은 글자는 원문으로만 갈린다(어느 쪽이든 전순서)
    assert_ne!(compare_names((nfd_ga, 1), ("가", 1)), Ordering::Equal);
}

#[test]
fn names_middle_dot_variants_are_symbols() {
    // 'ㆍ'(U+318D)는 한글 자모 블록이지만 가운뎃점으로 본다 — '·'와 같은 자리.
    assert_eq!(sorted(&["자율ㆍ자치", "자율가", "자율·자치"]), ["자율·자치", "자율ㆍ자치", "자율가"]);
}

#[test]
fn names_others_after_latin() {
    // 그 밖(é·한자·전각 숫자)끼리는 코드 순서
    assert_eq!(sorted(&["漢字", "é", "z", "가", "１"]), ["가", "z", "é", "漢字", "１"]);
}

#[test]
fn names_same_name_by_id() {
    assert_eq!(compare_names(("가", 1), ("가", 2)), Ordering::Less);
    assert_eq!(compare_names(("가", 2), ("가", 1)), Ordering::Greater);
    assert_eq!(compare_names(("가", 1), ("가", 1)), Ordering::Equal);
}

#[test]
fn names_order_is_total() {
    let names = ["b", "B", "02", "2", "가", "\u{1100}\u{1161}", "ㆍ", "·", " ", "a1", "a01", "A1", "é", ""];
    for a in names {
        for b in names {
            let ab = compare_names((a, 1), (b, 1));
            let ba = compare_names((b, 1), (a, 1));
            assert_eq!(ab, ba.reverse(), "{a:?} vs {b:?}");
            assert_eq!(ab == Ordering::Equal, a == b, "{a:?} vs {b:?}");
        }
    }
}

// ── 조회 순서 (id순·이진 순서와 결과가 다른 이름) ──────────────
// 만든 순서: 'Zeta', '10반', 'alpha', '2반', '가나' → 기대: '2반', '10반', '가나', 'alpha', 'Zeta'

const MADE: [&str; 5] = ["Zeta", "10반", "alpha", "2반", "가나"];
const EXPECTED: [&str; 5] = ["2반", "10반", "가나", "alpha", "Zeta"];

struct Fixture {
    conn: Connection,
    area_ids: Vec<i64>,
    act_ids: Vec<i64>,
    student: i64,
}

/// 영역 다섯·활동 다섯(이름은 MADE 순서로 만든다). 모든 활동이 모든 영역에, 학생 하나가 모든 영역에.
fn fixture(key: Option<[u8; 32]>) -> Fixture {
    let conn = setup_test_db();
    let area_ids: Vec<i64> = MADE.iter().map(|n| insert_area(&conn, n, 500)).collect();
    let act_ids: Vec<i64> = MADE.iter().map(|n| insert_activity(&conn, n)).collect();
    let student = insert_student(&conn, 1, 1, 2, "학생");
    for &a in &area_ids {
        assign(&conn, a, student);
        for &act in &act_ids {
            link(&conn, a, act);
        }
    }
    for &act in &act_ids {
        upsert_record_impl(&conn, act, student, "내용", key).unwrap();
    }
    Fixture { conn, area_ids, act_ids, student }
}

#[test]
fn order_get_areas_and_their_activities() {
    let f = fixture(None);
    let areas = get_areas_impl(&f.conn).unwrap();
    assert_eq!(areas.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    for a in &areas {
        assert_eq!(a.activities.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    }
}

#[test]
fn order_get_activities_and_their_areas() {
    let f = fixture(None);
    let acts = get_activities_impl(&f.conn, None).unwrap();
    assert_eq!(acts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    for a in &acts {
        assert_eq!(a.areas.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    }
}

#[test]
fn order_area_grid_columns() {
    let f = fixture(None);
    let grid = get_area_grid_impl(&f.conn, f.area_ids[0], None).unwrap();
    assert_eq!(grid.activities.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), EXPECTED);
}

#[test]
fn order_student_overview() {
    let f = fixture(None);
    let unassigned_ids: Vec<i64> = MADE.iter().map(|n| insert_activity(&f.conn, &format!("{n} 미배정"))).collect();
    for &id in &unassigned_ids {
        upsert_record_impl(&f.conn, id, f.student, "글", None).unwrap();
    }
    let ov = get_student_overview_impl(&f.conn, f.student, None).unwrap();
    assert_eq!(ov.areas.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    for a in &ov.areas {
        assert_eq!(a.activities.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    }
    let expected_unassigned: Vec<String> = EXPECTED.iter().map(|n| format!("{n} 미배정")).collect();
    assert_eq!(ov.unassigned.iter().map(|a| a.name.clone()).collect::<Vec<_>>(), expected_unassigned);
}

#[test]
fn order_similarity_scopes_and_open_area() {
    let f = fixture(None);
    let acts = load_scopes(&f.conn, SimilarityUnit::Activity, None, false, None).unwrap();
    assert_eq!(acts.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    assert_eq!(acts[0].areas, EXPECTED);
    // "기록에서 열기" 단추의 영역도 이름순이다('2반' = MADE[3]이 맨 앞)
    assert_eq!(acts[0].students[0].areas[0].id, f.area_ids[3]);
    let pooled = load_scopes(&f.conn, SimilarityUnit::Activity, None, true, None).unwrap();
    let order: Vec<&str> = pooled[0].docs.iter().map(|d| d.parts[0].activity_name.as_str()).collect();
    assert_eq!(order, EXPECTED);
    let areas = load_scopes(&f.conn, SimilarityUnit::Area, None, false, None).unwrap();
    assert_eq!(areas.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), EXPECTED);
    let parts: Vec<&str> = areas[0].docs[0].parts.iter().map(|p| p.activity_name.as_str()).collect();
    assert_eq!(parts, EXPECTED);
}

#[test]
fn order_inspect_all_joins_area_names_by_name() {
    let f = fixture(None);
    let recs = get_all_records_for_inspect_impl(&f.conn, "all", vec![], None).unwrap();
    assert_eq!(recs.iter().map(|r| r.activity_name.as_str()).collect::<Vec<_>>(), EXPECTED);
    assert_eq!(recs[0].area_name, EXPECTED.join(","));
}

#[test]
fn order_inspect_all_puts_records_without_area_first() {
    let f = fixture(None);
    let lone = insert_activity(&f.conn, "영역 없음");
    upsert_record_impl(&f.conn, lone, f.student, "글", None).unwrap();
    let recs = get_all_records_for_inspect_impl(&f.conn, "all", vec![], None).unwrap();
    assert_eq!(recs[0].activity_name, "영역 없음");
    assert_eq!(recs[0].area_name, "");
}

#[test]
fn order_inspect_areas_lists_every_picked_area_by_name() {
    let f = fixture(None);
    let recs = get_all_records_for_inspect_impl(&f.conn, "areas", f.area_ids.clone(), None).unwrap();
    assert_eq!(recs.iter().map(|r| r.activity_name.as_str()).collect::<Vec<_>>(), EXPECTED);
    assert!(recs.iter().all(|r| r.area_name == EXPECTED.join(",")), "고른 영역 모두, 이름순");
}

#[test]
fn order_inspect_keeps_student_order_within_activity() {
    let f = fixture(None);
    let s2 = insert_student(&f.conn, 1, 1, 3, "셋");
    let s0 = insert_student(&f.conn, 1, 1, 1, "영");
    for s in [s2, s0] {
        for &a in &f.area_ids {
            assign(&f.conn, a, s);
        }
        upsert_record_impl(&f.conn, f.act_ids[3], s, "글", None).unwrap();
    }
    let recs = get_all_records_for_inspect_impl(&f.conn, "all", vec![], None).unwrap();
    let first: Vec<i64> = recs.iter().filter(|r| r.activity_name == "2반").map(|r| r.number).collect();
    assert_eq!(first, [1, 2, 3]);
}

#[test]
fn order_replace_preview_by_activity_then_student() {
    let f = fixture(None);
    let s0 = insert_student(&f.conn, 1, 1, 1, "영");
    assign(&f.conn, f.area_ids[0], s0);
    upsert_record_impl(&f.conn, f.act_ids[3], s0, "내용", None).unwrap();
    f.conn
        .execute("INSERT INTO ReplaceRule (old_text, new_text, is_regex, priority) VALUES ('내용', '바뀜', 0, 0)", [])
        .unwrap();
    let items = preview_replace_impl(&f.conn, "all", &[], None, &mut cache()).unwrap();
    let got: Vec<(String, String)> = items.iter().map(|i| (i.activity_name.clone(), i.student_name.clone())).collect();
    assert_eq!(got[0], ("2반".to_string(), "영".to_string()));
    assert_eq!(got[1], ("2반".to_string(), "학생".to_string()));
    let acts: Vec<&str> = items.iter().map(|i| i.activity_name.as_str()).collect();
    assert_eq!(acts, ["2반", "2반", "10반", "가나", "alpha", "Zeta"]);
}

// ── 공백뿐인 기록: 쓰기 ──────────────────────────────────────

fn import_input(activity_id: i64, content: &str) -> ImportRecordInput {
    ImportRecordInput {
        grade: 1,
        class_num: 1,
        number: 1,
        name: Some("학생".to_string()),
        activity_id,
        content: content.to_string(),
        rows: vec![2],
        activity_name: None,
    }
}

fn write_paths_store_empty(key: Option<[u8; 32]>) {
    let mut conn = setup_test_db();
    let area = insert_area(&conn, "영역", 500);
    let a1 = insert_activity(&conn, "셀");
    let a2 = insert_activity(&conn, "가져오기");
    let a3 = insert_activity(&conn, "치환");
    let a4 = insert_activity(&conn, "빠른");
    for a in [a1, a2, a3, a4] {
        link(&conn, area, a);
    }
    let s = insert_student(&conn, 1, 1, 1, &crate::crypto::maybe_encrypt("학생", key).unwrap());
    assign(&conn, area, s);

    // 셀 저장: 히스토리를 만들지 않는다
    upsert_record_impl(&conn, a1, s, " \u{0085}\n", key).unwrap();
    assert_eq!(stored(&conn, a1, s), "");
    assert_eq!(history_count(&conn), 0);

    // 가져오기: 빈 기록으로 저장, "import" 히스토리도 만들지 않는다
    bulk_import_records_impl(&conn, &[import_input(a2, "\u{3000}\t")], &[], key).unwrap();
    assert_eq!(stored(&conn, a2, s), "");
    assert_eq!(history_count(&conn), 0);

    // 치환 결과가 공백뿐이면 빈 기록
    upsert_record_impl(&conn, a3, s, "지움", key).unwrap();
    conn.execute("INSERT INTO ReplaceRule (old_text, new_text, is_regex, priority) VALUES ('지움', '  ', 0, 0)", [])
        .unwrap();
    let preview = preview_replace_impl(&conn, "all", &[], key, &mut cache()).unwrap();
    assert_eq!(preview.len(), 1);
    assert_eq!(preview[0].result, "", "미리보기와 적용이 같다");
    apply_replace_impl(&mut conn, "all", &[], key, &mut cache()).unwrap();
    assert_eq!(stored(&conn, a3, s), "");

    // 빠른 교체
    conn.execute("DELETE FROM ReplaceRule", []).unwrap();
    upsert_record_impl(&conn, a4, s, "없앰", key).unwrap();
    bulk_quick_replace_impl(&conn, area, "없앰", "\n", key).unwrap();
    assert_eq!(stored(&conn, a4, s), "");
}

#[test]
fn write_paths_store_empty_plain() {
    write_paths_store_empty(None);
}

#[test]
fn write_paths_store_empty_encrypted() {
    write_paths_store_empty(Some(KEY));
}

#[test]
fn import_preview_treats_blank_as_empty() {
    let conn = setup_test_db();
    let act = insert_activity(&conn, "활동");
    let s = insert_student(&conn, 1, 1, 1, "학생");
    insert_record(&conn, act, s, "  \n");
    let r = preview_import_records_impl(&conn, &[import_input(act, "\u{0085}")], &[], None).unwrap();
    assert_eq!(r.items[0].existing_content, "");
    assert_eq!(r.items[0].new_content, "");
}

// ── 공백뿐인 기존 기록: 읽기 ─────────────────────────────────

/// 공백뿐인 값이 이미 저장된 파일(마이그레이션하지 않는다). 영역 하나·활동 하나·학생 둘(하나만 공백).
fn legacy_blank(key: Option<[u8; 32]>) -> (Connection, i64, i64, i64, i64) {
    let conn = setup_test_db();
    let area = insert_area(&conn, "영역", 500);
    let act = insert_activity(&conn, "활동");
    link(&conn, area, act);
    let raw = |s: &str| match key {
        Some(k) => encrypt(s, &k).unwrap(),
        None => s.to_string(),
    };
    let blank = insert_student(&conn, 1, 1, 1, &raw("공백"));
    let written = insert_student(&conn, 1, 1, 2, &raw("작성"));
    assign(&conn, area, blank);
    assign(&conn, area, written);
    insert_record(&conn, act, blank, &raw(" \n\u{0085}"));
    insert_record(&conn, act, written, &raw("글"));
    (conn, area, act, blank, written)
}

fn legacy_blank_is_excluded(key: Option<[u8; 32]>) {
    let (mut conn, area, act, blank, _) = legacy_blank(key);

    let acts = get_activities_impl(&conn, key).unwrap();
    assert_eq!(acts[0].record_count, 1, "건수");

    let recs = get_activity_records_impl(&conn, act, key).unwrap();
    assert_eq!(recs.iter().map(|r| r.number).collect::<Vec<_>>(), [2], "활동 기록");

    for scope in ["all", "areas"] {
        let ins = get_all_records_for_inspect_impl(&conn, scope, vec![area], key).unwrap();
        assert_eq!(ins.iter().map(|r| r.number).collect::<Vec<_>>(), [2], "점검 {scope}");
    }

    conn.execute("INSERT INTO ReplaceRule (old_text, new_text, is_regex, priority) VALUES ('\\s+', ' ', 1, 0)", [])
        .unwrap();
    assert!(preview_replace_impl(&conn, "all", &[], key, &mut cache()).unwrap().is_empty(), "치환 미리보기");
    let applied = apply_replace_impl(&mut conn, "areas", &[area], key, &mut cache()).unwrap();
    assert_eq!((applied.changed_count, applied.total_count), (0, 1), "치환 대상·전체 건수");

    let scopes = load_scopes(&conn, SimilarityUnit::Activity, None, false, key).unwrap();
    assert_eq!(scopes[0].students.len(), 1, "유사도(활동)");
    let scopes = load_scopes(&conn, SimilarityUnit::Area, None, false, key).unwrap();
    assert_eq!(scopes[0].students.len(), 1, "유사도(영역)");

    // 개요의 미배정 기록: 영역에서 뺀 활동의 공백뿐 기록은 보이지 않는다
    conn.execute("DELETE FROM AreaActivity", []).unwrap();
    let ov = get_student_overview_impl(&conn, blank, key).unwrap();
    assert!(ov.unassigned.is_empty(), "개요 미배정");

    // 저장된 값은 그대로다(읽을 때만 판정)
    let raw: String = conn
        .query_row("SELECT content FROM ActivityRecord WHERE student_id = ?1", [blank], |r| r.get(0))
        .unwrap();
    assert_eq!(maybe_decrypt(raw, key).unwrap(), " \n\u{0085}");
}

#[test]
fn legacy_blank_is_excluded_plain() {
    legacy_blank_is_excluded(None);
}

#[test]
fn legacy_blank_is_excluded_encrypted() {
    legacy_blank_is_excluded(Some(KEY));
}

#[test]
fn activity_list_opens_with_corrupt_ciphertext() {
    let conn = setup_test_db();
    let act = insert_activity(&conn, "활동");
    let s = insert_student(&conn, 1, 1, 1, "학생");
    insert_record(&conn, act, s, "손상된-암호문");
    let acts = get_activities_impl(&conn, Some(KEY)).unwrap();
    assert_eq!(acts[0].record_count, 1, "풀리지 않는 암호문은 작성으로 센다");
}
