//! 치환 규칙·유의어 일괄 추가(#76) — 계획 §8.
use super::setup_test_db;
use crate::commands::rule_import::{
    format_row_label, import_replace_rules_impl, PRIORITY_MAX, import_synonyms_impl,
    preview_replace_rule_import_impl, preview_synonym_import_impl,
};
use crate::types::{ImportResult, ImportSummary, RuleImportItem, RuleImportRow, SynonymImportItem, SynonymImportRow};
use rusqlite::Connection;

// ── 도우미 ───────────────────────────────────────────────────────

fn rr(row: i64, old: &str, new: &str, re: &str, en: &str, pr: &str) -> RuleImportRow {
    RuleImportRow {
        row,
        old_text: old.into(),
        new_text: new.into(),
        is_regex: re.into(),
        enabled: en.into(),
        priority: pr.into(),
    }
}

fn sr(row: i64, group: &str, word: &str) -> SynonymImportRow {
    SynonymImportRow { row, group: group.into(), word: word.into() }
}

fn rule(conn: &Connection, old: &str, new: &str, re: bool, en: bool, pr: i64) -> i64 {
    conn.execute(
        "INSERT INTO ReplaceRule (old_text, new_text, is_regex, enabled, priority) VALUES (?1, ?2, ?3, ?4, ?5)",
        rusqlite::params![old, new, re as i64, en as i64, pr],
    )
    .unwrap();
    conn.last_insert_rowid()
}

fn group(conn: &Connection, name: &str, words: &[&str]) -> i64 {
    conn.execute("INSERT INTO SynonymGroup (name) VALUES (?1)", [name]).unwrap();
    let id = conn.last_insert_rowid();
    for w in words {
        conn.execute("INSERT INTO SynonymItem (group_id, word) VALUES (?1, ?2)", rusqlite::params![id, w]).unwrap();
    }
    id
}

fn rules_in_db(conn: &Connection) -> Vec<(String, String, bool, bool, i64)> {
    let mut st = conn
        .prepare("SELECT old_text, new_text, is_regex, enabled, priority FROM ReplaceRule ORDER BY old_text, new_text")
        .unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get::<_, i64>(2)? != 0, r.get::<_, i64>(3)? != 0, r.get(4)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn groups_in_db(conn: &Connection) -> Vec<(String, Vec<String>)> {
    let mut st = conn.prepare("SELECT id, name FROM SynonymGroup ORDER BY id").unwrap();
    let gs: Vec<(i64, String)> = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().collect::<Result<_, _>>().unwrap();
    gs.into_iter()
        .map(|(id, name)| {
            let mut st = conn.prepare("SELECT word FROM SynonymItem WHERE group_id = ?1 ORDER BY word").unwrap();
            let ws = st.query_map([id], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap();
            (name, ws)
        })
        .collect()
}

fn preview_rules(conn: &Connection, rows: &[RuleImportRow]) -> (Vec<RuleImportItem>, ImportSummary) {
    let p = preview_replace_rule_import_impl(conn, rows).unwrap();
    (p.items, p.summary)
}

fn preview_syn(conn: &Connection, rows: &[SynonymImportRow]) -> (Vec<SynonymImportItem>, ImportSummary) {
    let p = preview_synonym_import_impl(conn, rows).unwrap();
    (p.items, p.summary)
}

fn statuses(items: &[RuleImportItem]) -> Vec<&'static str> {
    items.iter().map(|i| i.status).collect()
}

fn sum(add: usize, update: usize, same: usize, error: usize, blank: usize) -> ImportSummary {
    ImportSummary { add, update, same, error, blank }
}

/// 미리보기 요약과 저장 결과가 같은지 확인하고 결과를 돌려준다(계획 §8 마지막 항목).
fn import_rules_checked(conn: &mut Connection, rows: &[RuleImportRow]) -> ImportResult {
    let (_, s) = preview_rules(conn, rows);
    let r = import_replace_rules_impl(conn, rows).unwrap();
    assert_eq!((r.added, r.updated, r.same, r.skipped, r.blank), (s.add, s.update, s.same, s.error, s.blank));
    r
}

// ── 값 해석 ──────────────────────────────────────────────────────

#[test]
fn 참거짓은_대소문자와_앞뒤_공백을_무시한다() {
    let conn = setup_test_db();
    let (items, s) = preview_rules(&conn, &[
        rr(2, "a", "b", "TRUE", "false", ""),
        rr(3, "c", "d", " True ", "FALSE", ""),
        rr(4, "e", "f", "true", "", ""),
    ]);
    assert_eq!(s, sum(3, 0, 0, 0, 0));
    assert_eq!(items.iter().map(|i| (i.is_regex, i.enabled)).collect::<Vec<_>>(), vec![
        (Some(true), Some(false)), (Some(true), Some(false)), (Some(true), Some(true)),
    ]);
}

#[test]
fn 알_수_없는_참거짓은_행_오류이고_원문을_알린다() {
    let conn = setup_test_db();
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "b", "네", "1", "")]);
    assert_eq!(s, sum(0, 0, 0, 1, 0));
    let it = &items[0];
    assert_eq!(it.status, "error");
    assert_eq!((it.is_regex, it.enabled), (None, None));
    let msg = it.message.as_deref().unwrap();
    assert!(msg.contains("\"네\"") && msg.contains("\"1\""), "{msg}");
}

#[test]
fn 우선순위는_0_이상_정수만() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[
        rr(2, "a", "b", "", "", "0"),
        rr(3, "c", "d", "", "", " 7 "),
        rr(4, "e", "f", "", "", "2.5"),
        rr(5, "g", "h", "", "", "-1"),
        rr(6, "i", "j", "", "", "열"),
        rr(7, "k", "l", "", "", "99999999999999999999"),
        rr(8, "m", "n", "", "", "+3"),
        rr(9, "o", "p", "", "", &PRIORITY_MAX.to_string()),
        rr(10, "q", "r", "", "", &(PRIORITY_MAX + 1).to_string()), // 화면(JS)이 정확히 못 받는 값
    ]);
    assert_eq!(statuses(&items), vec!["add", "add", "error", "error", "error", "error", "error", "add", "error"]);
    assert_eq!(items[0].priority, Some(0));
    assert_eq!(items[1].priority, Some(7));
}

#[test]
fn 찾을_바꿀_텍스트는_trim하지_않고_앞뒤_공백이면_경고한다() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[rr(2, " 했음", " ", "", "", "")]);
    assert_eq!(items[0].status, "add");
    assert_eq!(items[0].old_text, " 했음");
    assert_eq!(items[0].new_text, " ");
    assert_eq!(items[0].warnings.len(), 1);
}

// ── 빈 칸 ────────────────────────────────────────────────────────

#[test]
fn 새_규칙의_빈_칸은_기본값이다() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[rr(2, "a", "b", "", "", "")]);
    assert_eq!((items[0].is_regex, items[0].enabled, items[0].priority), (Some(false), Some(true), Some(0)));
}

#[test]
fn 갱신의_빈_칸은_세_칸_모두_지금_값을_유지한다() {
    let conn = setup_test_db();
    rule(&conn, "a", "b", true, false, 5);
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "b", "", "", "")]);
    assert_eq!(s, sum(0, 0, 1, 0, 0));
    assert_eq!((items[0].is_regex, items[0].enabled, items[0].priority), (Some(true), Some(false), Some(5)));
}

// ── 판정 ─────────────────────────────────────────────────────────

#[test]
fn 추가_갱신_변경없음과_바뀌는_항목() {
    let conn = setup_test_db();
    rule(&conn, "x", "y", false, true, 0);
    rule(&conn, "p", "q", false, true, 1);
    let (items, s) = preview_rules(&conn, &[
        rr(2, "new", "n", "", "", ""),
        rr(3, "x", "y", "", "", ""),
        rr(4, "p", "q2", "TRUE", "FALSE", "4"),
    ]);
    assert_eq!(statuses(&items), vec!["add", "same", "update"]);
    assert_eq!(s, sum(1, 1, 1, 0, 0));
    assert_eq!(items[2].changes, vec![
        "바꿀 텍스트 \"q\" → \"q2\"".to_string(),
        "정규식 사용 FALSE → TRUE".to_string(),
        "활성화 TRUE → FALSE".to_string(),
        "우선순위 1 → 4".to_string(),
    ]);
}

#[test]
fn 파일에서_정규식을_끄면_기존_규칙의_정규식이_꺼진다() {
    let mut conn = setup_test_db();
    rule(&conn, "a+", "$1", true, true, 0);
    let (items, _) = preview_rules(&conn, &[rr(2, "a+", "$1", "FALSE", "", "")]);
    assert_eq!(items[0].status, "update");
    assert!(items[0].warnings.iter().any(|w| w.contains('$')));
    import_rules_checked(&mut conn, &[rr(2, "a+", "$1", "FALSE", "", "")]);
    assert_eq!(rules_in_db(&conn), vec![("a+".into(), "$1".into(), false, true, 0)]);
}

#[test]
fn 쌍_일치가_찾을_텍스트보다_먼저다() {
    let conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    rule(&conn, "a", "c", false, true, 1);
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "c", "", "", ""), rr(3, "a", "b", "", "", "")]);
    assert_eq!(statuses(&items), vec!["same", "same"]);
    assert_eq!(s, sum(0, 0, 2, 0, 0));
}

#[test]
fn 찾을_텍스트가_같은_후보가_여럿이면_오류() {
    let conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    rule(&conn, "a", "c", false, true, 1);
    let (items, _) = preview_rules(&conn, &[rr(2, "a", "d", "", "", "")]);
    assert_eq!(items[0].status, "error");
    assert!(items[0].message.as_deref().unwrap().contains("여럿"));
}

#[test]
fn 찾을_텍스트가_같은_후보가_하나면_바꿀_텍스트를_갱신한다() {
    let mut conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    import_rules_checked(&mut conn, &[rr(2, "a", "z", "", "", "")]);
    assert_eq!(rules_in_db(&conn), vec![("a".into(), "z".into(), false, true, 0)]);
}

#[test]
fn 파일_안_같은_쌍은_뒤_행이_오류() {
    let conn = setup_test_db();
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "b", "", "", ""), rr(5, "a", "b", "", "", "")]);
    assert_eq!(statuses(&items), vec!["add", "error"]);
    assert_eq!(items[1].row_label, "5");
    assert!(items[1].message.as_deref().unwrap().contains("2행"));
    assert_eq!(s, sum(1, 0, 0, 1, 0));
}

#[test]
fn 같은_기존_규칙을_찾을_텍스트로_두_행이_잡으면_뒤_행이_오류() {
    let conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    let (items, _) = preview_rules(&conn, &[rr(2, "a", "c", "", "", ""), rr(3, "a", "d", "", "", "")]);
    assert_eq!(statuses(&items), vec!["update", "error"]);
}

#[test]
fn 판정은_파일_순서와_무관하다() {
    // DB a→b, 파일 a→c·a→b: a→b는 same, a→c는 add — 순서를 바꿔도 같다.
    for rows in [
        vec![rr(2, "a", "c", "", "", ""), rr(3, "a", "b", "", "", "")],
        vec![rr(2, "a", "b", "", "", ""), rr(3, "a", "c", "", "", "")],
    ] {
        let conn = setup_test_db();
        rule(&conn, "a", "b", false, true, 0);
        let (items, s) = preview_rules(&conn, &rows);
        let by_new: Vec<(&str, &str)> = items.iter().map(|i| (i.new_text.as_str(), i.status)).collect();
        assert!(by_new.contains(&("b", "same")) && by_new.contains(&("c", "add")), "{by_new:?}");
        assert_eq!(s, sum(1, 0, 1, 0, 0));
    }
}

#[test]
fn 꺼진_규칙의_깨진_정규식은_허용하고_켜진_것은_오류() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[
        rr(2, "(", "x", "TRUE", "FALSE", ""),
        rr(3, "[", "x", "TRUE", "TRUE", ""),
    ]);
    assert_eq!(statuses(&items), vec!["add", "error"]);
}

#[test]
fn 지금_검증에_걸리는_기존_규칙을_왕복하면_오류로_보고되고_db는_그대로다() {
    let mut conn = setup_test_db();
    rule(&conn, "(", "x", true, true, 0); // 켜진 채 깨진 정규식
    rule(&conn, "same", "same", false, true, 1); // 찾을 == 바꿀
    let rows = [rr(2, "(", "x", "TRUE", "TRUE", "0"), rr(3, "same", "same", "FALSE", "TRUE", "1")];
    let (items, _) = preview_rules(&conn, &rows);
    assert_eq!(statuses(&items), vec!["error", "error"]);
    let before = rules_in_db(&conn);
    let r = import_rules_checked(&mut conn, &rows);
    assert_eq!(r.skipped, 2);
    assert_eq!(rules_in_db(&conn), before);
}

#[test]
fn 빈_찾을_텍스트는_오류() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[rr(2, "  ", "x", "", "", "")]);
    assert_eq!(items[0].status, "error");
}

// ── 우선순위 ─────────────────────────────────────────────────────

#[test]
fn 빈_우선순위_새_규칙은_db와_파일의_최대값_다음부터_파일_순서대로() {
    let conn = setup_test_db();
    rule(&conn, "old", "o", false, true, 3);
    let (items, _) = preview_rules(&conn, &[
        rr(2, "a", "1", "", "", ""),
        rr(3, "b", "2", "", "", "10"),
        rr(4, "c", "3", "", "", ""),
        rr(5, "d", "4", "", "", "x"), // 오류 행의 값은 기준에 들지 않는다
    ]);
    assert_eq!(items.iter().map(|i| i.priority).collect::<Vec<_>>(), vec![Some(11), Some(10), Some(12), None]);
}

#[test]
fn 갱신_행에_적힌_우선순위도_기준에_든다() {
    let conn = setup_test_db();
    rule(&conn, "old", "o", false, true, 1);
    let (items, _) = preview_rules(&conn, &[rr(2, "old", "o", "", "", "20"), rr(3, "new", "n", "", "", "")]);
    assert_eq!(items[1].priority, Some(21));
}

#[test]
fn 기준값이_없으면_0부터() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[rr(2, "a", "1", "", "", ""), rr(3, "b", "2", "", "", "")]);
    assert_eq!(items.iter().map(|i| i.priority).collect::<Vec<_>>(), vec![Some(0), Some(1)]);
}

#[test]
fn 우선순위_넘침은_그_행만_오류() {
    let conn = setup_test_db();
    let max = PRIORITY_MAX.to_string();
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "1", "", "", &max), rr(3, "b", "2", "", "", "")]);
    assert_eq!(statuses(&items), vec!["add", "error"]);
    assert_eq!(s.error, 1);
}

// ── 빈 행 ────────────────────────────────────────────────────────

#[test]
fn 빈_행은_blank로_세고_오류가_아니다() {
    let conn = setup_test_db();
    let (items, s) = preview_rules(&conn, &[rr(2, "a", "b", "", "", ""), rr(3, " ", "", "  ", "", ""), rr(4, "", "x", "", "", "")]);
    assert_eq!(s, sum(1, 0, 0, 1, 1));
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].row_label, "4");
}

// ── 저장 ─────────────────────────────────────────────────────────

#[test]
fn 저장은_오류_행을_건너뛰고_나머지를_쓴다() {
    let mut conn = setup_test_db();
    rule(&conn, "keep", "k", false, true, 0);
    let rows = [
        rr(2, "a", "b", "TRUE", "FALSE", "5"),
        rr(3, "bad", "x", "몰라", "", ""),
        rr(4, "keep", "k2", "", "", ""),
    ];
    let r = import_rules_checked(&mut conn, &rows);
    assert_eq!(r, ImportResult { added: 1, updated: 1, same: 0, skipped: 1, blank: 0 });
    assert_eq!(rules_in_db(&conn), vec![
        ("a".into(), "b".into(), true, false, 5),
        ("keep".into(), "k2".into(), false, true, 0),
    ]);
}

#[test]
fn 다시_넣으면_전부_변경_없음() {
    let mut conn = setup_test_db();
    let rows = [rr(2, "a", "b", "", "", ""), rr(3, "c", "d", "TRUE", "FALSE", "")];
    import_rules_checked(&mut conn, &rows);
    let (_, s) = preview_rules(&conn, &rows);
    assert_eq!(s, sum(0, 0, 2, 0, 0));
}

#[test]
fn 내보내기_모양_그대로_넣으면_전부_same() {
    let mut conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    rule(&conn, "a", "c", false, true, 0);
    rule(&conn, "(", "x", true, false, 2); // 꺼진 깨진 정규식
    rule(&conn, "\\s{2,}", " ", true, true, 1); // 공백 하나 바꿀 텍스트
    // 내보내기는 TRUE/FALSE·숫자를 모두 쓴다(엑셀 참거짓은 "true"/"false"로 읽힌다).
    let rows: Vec<RuleImportRow> = rules_in_db(&conn)
        .into_iter()
        .enumerate()
        .map(|(i, (o, n, re, en, p))| rr(i as i64 + 2, &o, &n, &re.to_string(), &en.to_string(), &p.to_string()))
        .collect();
    let (items, s) = preview_rules(&conn, &rows);
    assert_eq!(s, sum(0, 0, 4, 0, 0), "{items:?}");
    let before = rules_in_db(&conn);
    import_rules_checked(&mut conn, &rows);
    assert_eq!(rules_in_db(&conn), before);
}

#[test]
fn 미리보기_뒤_db가_바뀌면_저장_시점으로_판정한다() {
    let mut conn = setup_test_db();
    let rows = [rr(2, "a", "b", "", "", "")];
    let (_, s) = preview_rules(&conn, &rows);
    assert_eq!(s.add, 1);
    rule(&conn, "a", "b", false, true, 0); // 그사이 다른 경로로 생김
    let r = import_replace_rules_impl(&mut conn, &rows).unwrap();
    assert_eq!((r.added, r.same), (0, 1));
}

#[test]
fn 행_라벨은_연속_구간을_줄인다() {
    assert_eq!(format_row_label(&[2, 3, 4]), "2–4");
    assert_eq!(format_row_label(&[5, 2]), "2, 5");
    assert_eq!(format_row_label(&[2, 3, 4, 7, 9, 10]), "2–4, 7, 9–10");
}

// ── 유의어 ───────────────────────────────────────────────────────

#[test]
fn 유의어_입력은_trim해서_저장하고_행을_그룹으로_모은다() {
    let mut conn = setup_test_db();
    let rows = [sr(2, " 성실 ", " 근면 "), sr(3, "적극", "능동"), sr(4, "성실", "꾸준")];
    let (items, s) = preview_syn(&conn, &rows);
    assert_eq!(s, sum(2, 0, 0, 0, 0));
    assert_eq!(items[0].group, "성실");
    assert_eq!(items[0].row_label, "2, 4");
    assert_eq!(items[0].added, vec!["근면", "꾸준"]);
    import_synonyms_impl(&mut conn, &rows).unwrap();
    assert_eq!(groups_in_db(&conn), vec![
        ("성실".into(), vec!["근면".into(), "꾸준".into()]),
        ("적극".into(), vec!["능동".into()]),
    ]);
}

#[test]
fn 공백_붙은_기존_그룹_단어와_trim해서_비교한다() {
    let mut conn = setup_test_db();
    group(&conn, " 성실 ", &[" 근면 "]);
    let (items, s) = preview_syn(&conn, &[sr(2, "성실", "근면"), sr(3, "성실", "꾸준")]);
    assert_eq!(s, sum(0, 1, 0, 0, 0));
    assert_eq!(items[0].added, vec!["꾸준"]);
    import_synonyms_impl(&mut conn, &[sr(2, "성실", "근면"), sr(3, "성실", "꾸준")]).unwrap();
    // DB 값은 고치지 않는다 — 기존 그룹 이름·단어는 그대로
    assert_eq!(groups_in_db(&conn), vec![(" 성실 ".into(), vec![" 근면 ".into(), "꾸준".into()])]);
}

#[test]
fn trim하면_같은_그룹이_여럿이면_하나로_보고_새_단어는_trim된_이름의_그룹에() {
    let mut conn = setup_test_db();
    group(&conn, " 성실 ", &["근면"]);
    let trimmed = group(&conn, "성실", &["꾸준"]);
    // 두 그룹을 내보낸 그대로 다시 넣으면 same
    let (items, s) = preview_syn(&conn, &[sr(2, " 성실 ", "근면"), sr(3, "성실", "꾸준")]);
    assert_eq!(s, sum(0, 0, 1, 0, 0));
    assert_eq!(items[0].warnings.len(), 1);
    import_synonyms_impl(&mut conn, &[sr(2, "성실", "새말")]).unwrap();
    let n: i64 = conn
        .query_row("SELECT COUNT(*) FROM SynonymItem WHERE group_id = ?1 AND word = '새말'", [trimmed], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn trim된_이름의_그룹이_없으면_id가_가장_작은_그룹에() {
    let mut conn = setup_test_db();
    let first = group(&conn, " 성실", &[]);
    group(&conn, "성실 ", &[]);
    import_synonyms_impl(&mut conn, &[sr(2, "성실", "새말")]).unwrap();
    let gid: i64 = conn.query_row("SELECT group_id FROM SynonymItem WHERE word = '새말'", [], |r| r.get(0)).unwrap();
    assert_eq!(gid, first);
}

#[test]
fn 그룹_이름이_비면_그_행만_오류() {
    let conn = setup_test_db();
    let (items, s) = preview_syn(&conn, &[sr(2, "성실", "근면"), sr(3, "  ", "꾸준"), sr(4, "성실", "끈기")]);
    assert_eq!(s, sum(1, 0, 0, 1, 0));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].row_label, "2, 4");
    assert_eq!((items[1].status, items[1].row_label.as_str()), ("error", "3"));
}

#[test]
fn 단어_칸이_비면_그룹만_보장한다() {
    let mut conn = setup_test_db();
    group(&conn, "있음", &["a"]);
    let rows = [sr(2, "새 그룹", ""), sr(3, "있음", "   ")];
    let (items, s) = preview_syn(&conn, &rows);
    assert_eq!(s, sum(1, 0, 1, 0, 0));
    assert_eq!(items[1].words, vec!["a"]);
    import_synonyms_impl(&mut conn, &rows).unwrap();
    assert_eq!(groups_in_db(&conn), vec![("있음".into(), vec!["a".into()]), ("새 그룹".into(), vec![])]);
}

#[test]
fn 중복_단어는_무시하고_기존_단어는_지우지_않는다() {
    let mut conn = setup_test_db();
    group(&conn, "성실", &["근면", "꾸준"]);
    let rows = [sr(2, "성실", "근면"), sr(3, "성실", "끈기"), sr(4, "성실", "끈기")];
    let (items, s) = preview_syn(&conn, &rows);
    assert_eq!(s, sum(0, 1, 0, 0, 0));
    assert_eq!(items[0].added, vec!["끈기"]);
    import_synonyms_impl(&mut conn, &rows).unwrap();
    assert_eq!(groups_in_db(&conn), vec![("성실".into(), vec!["근면".into(), "꾸준".into(), "끈기".into()])]);
}

#[test]
fn 유의어_빈_행은_blank() {
    let conn = setup_test_db();
    let (_, s) = preview_syn(&conn, &[sr(2, "", ""), sr(3, "  ", " "), sr(4, "a", "")]);
    assert_eq!(s, sum(1, 0, 0, 0, 2));
}

#[test]
fn 유의어_왕복은_전부_same() {
    let mut conn = setup_test_db();
    group(&conn, "성실", &["근면", "꾸준"]);
    group(&conn, "빈 그룹", &[]);
    // 내보내기 모양: 한 행에 단어 하나, 빈 그룹은 단어 칸이 빈 한 행
    let rows = [sr(2, "성실", "근면"), sr(3, "성실", "꾸준"), sr(4, "빈 그룹", "")];
    let (_, s) = preview_syn(&conn, &rows);
    assert_eq!(s, sum(0, 0, 2, 0, 0));
    let r = import_synonyms_impl(&mut conn, &rows).unwrap();
    assert_eq!(r, ImportResult { added: 0, updated: 0, same: 2, skipped: 0, blank: 0 });
}

#[test]
fn 값_해석에_실패한_행도_자기_쌍을_잡아_기존_규칙을_지킨다() {
    // DB a→b, 파일 2행 a→b(정규식 값 오타), 3행 a→c: 3행이 a→b를 a→c로 바꾸면 안 된다.
    let mut conn = setup_test_db();
    rule(&conn, "a", "b", false, true, 0);
    let rows = [rr(2, "a", "b", "네", "", ""), rr(3, "a", "c", "", "", "")];
    let (items, _) = preview_rules(&conn, &rows);
    assert_eq!(statuses(&items), vec!["error", "add"]);
    import_rules_checked(&mut conn, &rows);
    assert_eq!(rules_in_db(&conn), vec![
        ("a".into(), "b".into(), false, true, 0),
        ("a".into(), "c".into(), false, true, 1),
    ]);
}

// ── 없는 캡처 그룹 참조 (#103) ───────────────────────────────────

#[test]
fn 켜진_정규식_규칙의_없는_그룹_참조는_오류이고_꺼진_것은_허용() {
    let conn = setup_test_db();
    let (items, _) = preview_rules(&conn, &[
        rr(2, "(a)", "$2", "TRUE", "TRUE", ""),
        rr(3, "(b)", "$2", "TRUE", "FALSE", ""),
        rr(4, "(c)", "${1}x", "TRUE", "TRUE", ""),
    ]);
    assert_eq!(statuses(&items), vec!["error", "add", "add"]);
}
