//! 유사도 검증(#59): 계산 엔진(`crate::similarity`)과 DB 읽기(`commands::similarity`) 테스트.

use super::{insert_activity, insert_area, insert_record, insert_student, setup_test_db};
use crate::commands::record::upsert_record_impl;
use crate::commands::similarity::{check_similarity_impl, diff_records_impl, load_scopes, SimPart, SimilarityUnit};
use crate::commands::student::create_student_impl;
use crate::crypto::derive_key;
use crate::similarity::{
    analyze_scope, diff_texts, longest_shared_runs, overlap_cosine, prepare, DiffKind, Doc, DocPart, MarkedPart, FLOOR_PCT,
};
use rusqlite::Connection;
use textdistance::{Algorithm, Cosine, Overlap};

// ── 도우미 ─────────────────────────────────────────────

fn next_student() -> i64 {
    static NEXT: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// 호출마다 다른 학생의 기록으로 만든다(같은 학생이 필요하면 `doc_of`).
fn doc1(text: &str) -> Doc {
    doc_of(next_student(), 1, text)
}

fn doc_of(student_id: i64, activity_id: i64, text: &str) -> Doc {
    Doc { student_id, parts: vec![DocPart { activity_id, activity_name: "활동".into(), text: text.into() }] }
}

fn doc_parts(parts: &[(i64, &str, &str)]) -> Doc {
    Doc {
        student_id: next_student(),
        parts: parts
            .iter()
            .map(|&(id, name, text)| DocPart { activity_id: id, activity_name: name.into(), text: text.into() })
            .collect(),
    }
}

/// 결정적인 의사 난수(테스트 재현용).
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// `alphabet`의 글자만으로 만든 다섯 글자 어절 `n`개. 알파벳이 서로 겹치지 않으면 2-gram도 겹치지 않는다.
fn filler(alphabet: &str, n: usize, seed: u64) -> String {
    let cs: Vec<char> = alphabet.chars().collect();
    let mut rng = Lcg(seed);
    (0..n)
        .map(|_| (0..5).map(|_| cs[rng.below(cs.len())]).collect::<String>())
        .collect::<Vec<_>>()
        .join(" ")
}

fn part_text(p: &MarkedPart) -> String {
    p.segs.iter().map(|s| s.text.as_str()).collect()
}

fn sim_part_text(p: &SimPart) -> String {
    p.segs.iter().map(|s| s.text.as_str()).collect()
}


fn engine_pct(a: &str, b: &str) -> (u32, u32) {
    overlap_cosine(&prepare(&doc1(a)).bigrams, &prepare(&doc1(b)).bigrams)
}

const COPIED: &str = "학급 회장으로서 친구들의 의견을 경청하고 갈등을 조정하며 학급 규칙을 함께 만들었음";

// ── 지표 ───────────────────────────────────────────────

#[test]
fn test_overlap_cosine_empty_side_is_zero() {
    // textdistance는 둘 다 비면 1을 주지만, 비교할 글이 없는 쌍은 닮은 것이 아니므로 0이다.
    assert_eq!(engine_pct("", "가나다라"), (0, 0));
    assert_eq!(engine_pct("", ""), (0, 0));
    assert_eq!(engine_pct("가나다라", "가나다라"), (100, 100));
    assert_eq!(engine_pct("가나다라", ""), (0, 0));
    // 글자가 하나뿐이면 2-gram이 없어 빈 것과 같다.
    assert_eq!(engine_pct("가", "가나다라"), (0, 0));
}

// ── 연속 일치(run) ─────────────────────────────────────

#[test]
fn test_run_found_in_long_records_with_low_percent() {
    let a = format!("{} {} {}", filler("abcdefghijkl", 40, 1), COPIED, filler("abcdefghijkl", 10, 2));
    let b = format!("{} {}", filler("nopqrstuvwxy", 45, 3), COPIED);
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    assert_eq!(r.groups.len(), 1, "복사한 문장 하나로 그룹이 만들어져야 한다");
    let m = &r.groups[0].members[0];
    assert!(m.run >= 8, "run={}", m.run);
    assert!(m.overlap.max(m.cosine) < FLOOR_PCT, "퍼센트는 낮아야 한다: {} {}", m.overlap, m.cosine);
    assert!(m.overlap_chars > 0);
}

#[test]
fn test_unrelated_texts_have_no_edge() {
    let a = filler("abcdefghijkl", 30, 11);
    let b = filler("nopqrstuvwxy", 30, 12);
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    assert!(r.groups.is_empty());
    assert_eq!(r.pair_count, 1);
}

#[test]
fn test_run_ignores_punctuation_and_case() {
    let a = format!("{} 학급 회장으로서, 친구들의 의견을! 경청하고 \"갈등을\" 조정함. {}", filler("abcdefghijkl", 20, 4), "끝");
    let b = format!("{} 학급 회장으로서 친구들의 의견을 경청하고 갈등을 조정함 {}", filler("nopqrstuvwxy", 20, 5), "마침");
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    assert_eq!(r.groups.len(), 1);
    assert!(r.groups[0].members[0].run >= 6);
}

#[test]
fn test_fewer_than_two_docs_is_empty() {
    let r = analyze_scope(&[doc1("혼자")]);
    assert!(r.groups.is_empty() && r.phrases.is_empty());
    assert_eq!(r.pair_count, 0);
    assert!(analyze_scope(&[]).groups.is_empty());
}

// ── 그룹 ───────────────────────────────────────────────

/// d1 = X+Y, d0 = X+F0, d2 = Y+F2, d3 = 남. d0·d2는 겹치는 글자가 없다 → d1이 이웃 둘로 대표.
fn chain_docs() -> Vec<Doc> {
    let x = filler("abcdefghij", 20, 21);
    let y = filler("klmnopqrst", 20, 22);
    let f0 = filler("uvw", 20, 23);
    let f2 = filler("xyz", 20, 24);
    let other = filler("ABCDEFGHIJ", 40, 25);
    vec![
        doc1(&format!("{x} {f0}")),
        doc1(&format!("{x} {y}")),
        doc1(&format!("{y} {f2}")),
        doc1(&other),
    ]
}

#[test]
fn test_group_rep_is_doc_with_most_neighbors() {
    let docs = chain_docs();
    let r = analyze_scope(&docs);
    assert_eq!(r.groups.len(), 1);
    let g = &r.groups[0];
    assert_eq!(g.rep, 1);
    let mut ms: Vec<usize> = g.members.iter().map(|m| m.doc).collect();
    ms.sort();
    assert_eq!(ms, vec![0, 2]);
}

#[test]
fn test_group_member_scores_are_against_rep() {
    let docs = chain_docs();
    let r = analyze_scope(&docs);
    let g = &r.groups[0];
    let rep_b = prepare(&docs[g.rep]).bigrams;
    for m in &g.members {
        let (o, c) = overlap_cosine(&rep_b, &prepare(&docs[m.doc]).bigrams);
        assert_eq!((m.overlap, m.cosine), (o, c), "doc {}", m.doc);
    }
}

#[test]
fn test_group_members_sorted_by_similarity_desc() {
    let x = filler("abcdefghij", 30, 31);
    let mk = |keep: usize, seed: u64| {
        let words: Vec<&str> = x.split(' ').take(keep).collect();
        doc1(&format!("{} {}", words.join(" "), filler("uvwxyz", 30 - keep, seed)))
    };
    // 대표(0)와 많이 겹치는 순서와 입력 순서를 일부러 다르게 둔다.
    let docs = vec![doc1(&x), mk(15, 32), mk(28, 33), mk(22, 34)];
    let r = analyze_scope(&docs);
    assert_eq!(r.groups.len(), 1);
    let g = &r.groups[0];
    let ranks: Vec<u32> = g.members.iter().map(|m| m.overlap.max(m.cosine)).collect();
    assert!(ranks.windows(2).all(|w| w[0] >= w[1]), "내림차순이 아님: {ranks:?}");
    assert_eq!(g.members.len(), 3);
}

#[test]
fn test_no_doc_in_two_groups() {
    // 조각을 돌려 쓰는 기록 여럿 — 한 기록이 두 그룹에 들어가면 안 된다.
    let pieces: Vec<String> = (0..6).map(|i| filler("abcdefghij", 12, 40 + i)).collect();
    let mut docs = Vec::new();
    for i in 0..10usize {
        let text = format!(
            "{} {} {}",
            pieces[i % 6],
            pieces[(i + 1) % 6],
            filler("uvwxyz", 6, 100 + i as u64)
        );
        docs.push(doc1(&text));
    }
    let r = analyze_scope(&docs);
    assert!(!r.groups.is_empty());
    let mut seen = std::collections::HashSet::new();
    for g in &r.groups {
        assert!(seen.insert(g.rep), "대표 {} 중복", g.rep);
        for m in &g.members {
            assert!(seen.insert(m.doc), "그룹원 {} 중복", m.doc);
        }
    }
}

// ── 강조(segs) ─────────────────────────────────────────

fn assert_parts_roundtrip(doc: &Doc, parts: &[MarkedPart]) {
    assert_eq!(parts.len(), doc.parts.len());
    for (p, orig) in parts.iter().zip(&doc.parts) {
        assert_eq!(part_text(p), orig.text, "조각 {}", orig.activity_name);
        assert_eq!(p.activity_id, orig.activity_id);
        assert!(p.segs.iter().all(|s| !s.text.is_empty()), "빈 seg가 있다");
    }
}

#[test]
fn test_segs_concatenate_to_original_text() {
    let shared = "학급  회장으로서, 친구들의\n의견을 경청하고   갈등을 조정하며 \"학급\" 규칙을 함께 만들었음.";
    let d0 = doc_parts(&[
        (1, "가활동", &format!("  {}\n\n{} {}  ", filler("abcdefghij", 8, 51), shared, filler("abcdefghij", 5, 52))),
        (2, "나활동", &format!("{}\t{}", filler("abcdefghij", 6, 53), shared)),
    ]);
    let d1 = doc_parts(&[
        (1, "가활동", &format!("{} {} 끝!", shared, filler("nopqrstuvw", 8, 54))),
        (2, "나활동", &filler("nopqrstuvw", 6, 55)),
    ]);
    let d2 = doc_parts(&[(1, "가활동", &format!("{}...{}", filler("klmnopqrst", 3, 56), shared))]);
    let docs = vec![d0, d1, d2];
    let r = analyze_scope(&docs);
    assert!(!r.groups.is_empty());
    for g in &r.groups {
        assert_parts_roundtrip(&docs[g.rep], &g.rep_parts);
        for m in &g.members {
            assert_parts_roundtrip(&docs[m.doc], &m.parts);
        }
    }
    for ph in &r.phrases {
        for (d, parts) in &ph.records {
            assert_parts_roundtrip(&docs[*d], parts);
        }
    }
}

#[test]
fn test_shared_span_has_same_cluster_in_rep_and_member() {
    let a = format!("{} {} {}", filler("abcdefghijkl", 10, 61), COPIED, filler("abcdefghijkl", 5, 62));
    let b = format!("{} {}", filler("nopqrstuvwxy", 10, 63), COPIED);
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    let g = &r.groups[0];
    let marked = |parts: &[MarkedPart]| -> Vec<(String, u32)> {
        parts[0].segs.iter().filter_map(|s| s.cluster.map(|c| (s.text.clone(), c))).collect()
    };
    let (rm, mm) = (marked(&g.rep_parts), marked(&g.members[0].parts));
    assert_eq!(rm.len(), 1, "{rm:?}");
    assert_eq!(mm.len(), 1, "{mm:?}");
    assert_eq!(rm[0].0, COPIED);
    assert_eq!(mm[0].0, COPIED);
    assert_eq!(rm[0].1, mm[0].1);
}

#[test]
fn test_two_copied_spans_get_distinct_clusters() {
    let c2 = "발표 자료를 꼼꼼히 준비하여 모둠 친구들에게 차분하게 설명해 주었음";
    let a = format!("{} {} {} {}", COPIED, filler("abcdefghijkl", 6, 71), c2, filler("abcdefghijkl", 4, 72));
    let b = format!("{} {} {} {}", filler("nopqrstuvwxy", 4, 73), c2, filler("nopqrstuvwxy", 6, 74), COPIED);
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    let g = &r.groups[0];
    let clusters: Vec<u32> = g.rep_parts[0].segs.iter().filter_map(|s| s.cluster).collect();
    assert_eq!(clusters.len(), 2);
    assert_ne!(clusters[0], clusters[1]);
    // 그룹원 쪽에서는 순서가 바뀌어도 같은 문장이 같은 번호를 가진다.
    let by_text = |parts: &[MarkedPart]| -> std::collections::HashMap<String, u32> {
        parts[0].segs.iter().filter_map(|s| s.cluster.map(|c| (s.text.clone(), c))).collect()
    };
    assert_eq!(by_text(&g.rep_parts), by_text(&g.members[0].parts));
}

// ── 반복 표현 ──────────────────────────────────────────

const PHRASE: &str = "모둠 친구들과 함께 협력하여 교실 환경을 개선하는 프로젝트를 진행함";

#[test]
fn test_phrase_used_by_three_students_is_found_once() {
    let docs = vec![
        doc1(&format!("{} {} {}", filler("abcdefghij", 6, 81), PHRASE, filler("abcdefghij", 6, 82))),
        doc1(&format!("{} {}", filler("klmnopqrst", 6, 83), PHRASE)),
        doc1(&format!("{} {}", PHRASE, filler("uvwxyz", 6, 84))),
        doc1(&filler("ABCDEFGHIJ", 12, 85)),
    ];
    let r = analyze_scope(&docs);
    let hits: Vec<_> = r.phrases.iter().filter(|p| p.text == PHRASE).collect();
    assert_eq!(hits.len(), 1, "표현: {:?}", r.phrases.iter().map(|p| &p.text).collect::<Vec<_>>());
    let ids: Vec<usize> = hits[0].records.iter().map(|(d, _)| *d).collect();
    assert_eq!(ids, vec![0, 1, 2]);
    // 그 안에 든 짧은 부분 표현은 따로 올라오지 않는다.
    for p in &r.phrases {
        if p.text != PHRASE {
            assert!(!PHRASE.contains(p.text.as_str()), "부분 표현이 중복됨: {}", p.text);
        }
    }
    // 칠해진 구간은 표현 전체이고 번호는 0이다.
    for (_, parts) in &hits[0].records {
        let marked: Vec<_> = parts[0].segs.iter().filter(|s| s.cluster.is_some()).collect();
        assert_eq!(marked.len(), 1);
        assert_eq!(marked[0].text, PHRASE);
        assert_eq!(marked[0].cluster, Some(0));
    }
}

#[test]
fn test_phrase_used_by_two_students_is_listed() {
    let docs = vec![
        doc1(&format!("{} {}", filler("abcdefghij", 6, 91), PHRASE)),
        doc1(&format!("{} {}", PHRASE, filler("klmnopqrst", 6, 92))),
        doc1(&filler("uvwxyz", 12, 93)),
    ];
    let r = analyze_scope(&docs);
    let hits: Vec<_> = r.phrases.iter().filter(|p| p.text == PHRASE).collect();
    assert_eq!(hits.len(), 1, "{:?}", r.phrases.iter().map(|p| &p.text).collect::<Vec<_>>());
    assert_eq!(hits[0].records.iter().map(|(d, _)| *d).collect::<Vec<_>>(), vec![0, 1]);
}

#[test]
fn test_phrase_used_by_one_student_is_not_listed() {
    // 한 기록 안에서 되풀이해도 학생 한 명이다.
    let docs = vec![
        doc1(&format!("{} {} {}", PHRASE, filler("abcdefghij", 6, 94), PHRASE)),
        doc1(&filler("klmnopqrst", 12, 95)),
        doc1(&filler("uvwxyz", 12, 96)),
    ];
    let r = analyze_scope(&docs);
    assert!(r.phrases.is_empty(), "{:?}", r.phrases.iter().map(|p| &p.text).collect::<Vec<_>>());
}

#[test]
fn test_phrase_shorter_than_four_words_is_not_listed() {
    let short = "함께 협력하여 개선함";
    let docs: Vec<Doc> = (0..4u64)
        .map(|i| doc1(&format!("{} {}", filler("abcdefghijklmnopqrstuvwxyz", 6, 200 + i), short)))
        .collect();
    assert!(analyze_scope(&docs).phrases.is_empty());
}

// ── 두 기록 대조 ───────────────────────────────────────

#[test]
fn test_diff_texts_reconstruct_both_sides() {
    let pairs = [
        ("나는 학교에서 열심히 공부했다.", "나는 집에서 열심히 공부하였다."),
        ("  앞뒤  공백\n줄바꿈 포함 ", "앞뒤 공백 줄바꿈  포함"),
        ("", "새로 쓴 글"),
        ("지운 글", ""),
        ("같은 글", "같은 글"),
        ("전혀 다름", "아무 상관 없는 문장"),
    ];
    for (a, b) in pairs {
        let d = diff_texts(a, b);
        let left: String = d.iter().filter(|(k, _)| *k != DiffKind::OnlyB).map(|(_, t)| t.as_str()).collect();
        let right: String = d.iter().filter(|(k, _)| *k != DiffKind::OnlyA).map(|(_, t)| t.as_str()).collect();
        assert_eq!(left, a);
        assert_eq!(right, b);
        assert!(d.windows(2).all(|w| w[0].0 != w[1].0), "같은 종류가 이어지면 합쳐야 한다");
    }
    assert!(diff_texts("같은 글", "같은 글").iter().all(|(k, _)| *k == DiffKind::Same));
}

#[test]
fn test_diff_records_impl_kinds() {
    let d = diff_records_impl("가 나 다", "가 라 다");
    let kinds: Vec<&str> = d.iter().map(|s| s.kind).collect();
    assert!(kinds.contains(&"same") && kinds.contains(&"a") && kinds.contains(&"b"), "{kinds:?}");
}

// ── DB 읽기 ────────────────────────────────────────────

fn link_area_activity(conn: &Connection, area: i64, act: i64) {
    conn.execute("INSERT INTO AreaActivity (area_id, activity_id) VALUES (?1, ?2)", rusqlite::params![area, act]).unwrap();
}

fn link_area_student(conn: &Connection, area: i64, stu: i64) {
    conn.execute("INSERT INTO AreaStudent (area_id, student_id) VALUES (?1, ?2)", rusqlite::params![area, stu]).unwrap();
}

fn base_text(seed: u64) -> String {
    format!("{} {}", COPIED, filler("abcdefghijkl", 5, seed))
}

#[test]
fn test_activity_unit_includes_unassigned_activity_and_skips_empty_records() {
    let conn = setup_test_db();
    let area_b = insert_area(&conn, "나영역", 500);
    let area_a = insert_area(&conn, "가영역", 500);
    let act_in = insert_activity(&conn, "가활동");
    let act_free = insert_activity(&conn, "나활동");
    let act_single = insert_activity(&conn, "다활동");
    link_area_activity(&conn, area_b, act_in);
    link_area_activity(&conn, area_a, act_in);
    let s1 = insert_student(&conn, 1, 1, 1, "김하나");
    let s2 = insert_student(&conn, 1, 1, 2, "이둘");
    let s3 = insert_student(&conn, 1, 2, 1, "박셋");
    for (act, seed) in [(act_in, 1u64), (act_free, 2)] {
        insert_record(&conn, act, s1, &base_text(seed));
        insert_record(&conn, act, s2, &base_text(seed + 10));
    }
    for a in conn
        .prepare("SELECT id FROM Area")
        .unwrap()
        .query_map([], |r| r.get::<_, i64>(0))
        .unwrap()
        .map(Result::unwrap)
        .collect::<Vec<_>>()
    {
        link_area_student(&conn, a, s1);
    }
    insert_record(&conn, act_in, s3, "");
    insert_record(&conn, act_free, s3, "   \n ");
    insert_record(&conn, act_single, s1, &base_text(3));
    insert_record(&conn, act_single, s2, "");

    let rep = check_similarity_impl(&conn, SimilarityUnit::Activity, None, false, None).unwrap();
    let names: Vec<&str> = rep.scopes.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["가활동", "나활동", "다활동"], "기록이 하나뿐인 범위도 범위로 남는다");
    assert_eq!(rep.scopes[0].areas, vec!["가영역", "나영역"]);
    assert!(rep.scopes[1].areas.is_empty(), "영역이 없는 활동도 들어간다");
    assert_eq!(rep.scopes[0].record_count, 2);
    assert_eq!(rep.record_count, 5);
    assert!(rep.scopes[2].groups.is_empty() && rep.scopes[2].record_count == 1);
    assert_eq!(rep.student_count, 2);
    assert_eq!(rep.pair_count, 2);
    assert!(!rep.truncated);
    assert_eq!(rep.scopes[0].groups.len(), 1);
    let g = &rep.scopes[0].groups[0];
    let who = [g.rep.student.name.as_str(), g.members[0].student.name.as_str()];
    assert!(who.contains(&"김하나") && who.contains(&"이둘"));
    assert_eq!(g.rep.student.grade, 1);
    assert_eq!(g.rep.parts[0].activity_name, "가활동");
}

#[test]
fn test_student_areas_are_every_assigned_area_containing_activity() {
    let conn = setup_test_db();
    let area_b = insert_area(&conn, "나영역", 500);
    let area_a = insert_area(&conn, "가영역", 500);
    let area_other = insert_area(&conn, "다영역", 500);
    let act = insert_activity(&conn, "활동");
    link_area_activity(&conn, area_a, act);
    link_area_activity(&conn, area_b, act);
    let both = insert_student(&conn, 1, 1, 1, "둘다");
    let only_b = insert_student(&conn, 1, 1, 2, "나만");
    let none = insert_student(&conn, 1, 1, 3, "미배정");
    link_area_student(&conn, area_a, both);
    link_area_student(&conn, area_b, both);
    link_area_student(&conn, area_b, only_b);
    link_area_student(&conn, area_other, none); // 활동이 없는 영역에만 배정
    for (s, seed) in [(both, 1u64), (only_b, 2), (none, 3)] {
        insert_record(&conn, act, s, &base_text(seed));
    }
    let inputs = load_scopes(&conn, SimilarityUnit::Activity, None, false, None).unwrap();
    let areas = |s: &crate::commands::similarity::SimStudent| s.areas.iter().map(|a| (a.id, a.name.clone())).collect::<Vec<_>>();
    let ga = (area_a, "가영역".to_string());
    let na = (area_b, "나영역".to_string());
    assert_eq!(inputs[0].students.iter().map(|s| s.id).collect::<Vec<_>>(), vec![both, only_b, none]);
    assert_eq!(inputs[0].students.iter().map(areas).collect::<Vec<_>>(), vec![vec![ga, na.clone()], vec![na.clone()], vec![]]);
    assert_eq!(inputs[0].areas, vec!["가영역", "나영역"]);

    // 빈 기록 학생만 배정된 영역은 범위 제목에서 빠진다.
    let empty = insert_student(&conn, 1, 1, 4, "빈칸");
    let area_empty = insert_area(&conn, "라영역", 500);
    link_area_activity(&conn, area_empty, act);
    link_area_student(&conn, area_empty, empty);
    insert_record(&conn, act, empty, " ");
    let again = load_scopes(&conn, SimilarityUnit::Activity, None, false, None).unwrap();
    assert_eq!(again[0].areas, vec!["가영역", "나영역"]);

    // 영역 단위는 그 범위의 영역 하나다. 학생이 다른 영역에도 배정돼 있어도 넣지 않는다.
    let a = load_scopes(&conn, SimilarityUnit::Area, Some(&[area_b]), false, None).unwrap();
    assert!(a[0].students.iter().all(|s| areas(s) == vec![na.clone()]));
}

#[test]
fn test_scope_ids_filter() {
    let conn = setup_test_db();
    let a1 = insert_activity(&conn, "가");
    let a2 = insert_activity(&conn, "나");
    let s1 = insert_student(&conn, 1, 1, 1, "갑");
    let s2 = insert_student(&conn, 1, 1, 2, "을");
    for a in [a1, a2] {
        insert_record(&conn, a, s1, &base_text(5));
        insert_record(&conn, a, s2, &base_text(6));
    }
    let only = check_similarity_impl(&conn, SimilarityUnit::Activity, Some(&[a2]), false, None).unwrap();
    assert_eq!(only.scopes.len(), 1);
    assert_eq!(only.scopes[0].id, a2);
    let none = check_similarity_impl(&conn, SimilarityUnit::Activity, Some(&[]), false, None).unwrap();
    assert!(none.scopes.is_empty());
    let all = check_similarity_impl(&conn, SimilarityUnit::Activity, None, false, None).unwrap();
    assert_eq!(all.scopes.len(), 2);
}

#[test]
fn test_area_unit_joins_assigned_students_and_activities_in_name_order() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "국어", 500);
    let area_alone = insert_area(&conn, "혼자영역", 500);
    let act_na = insert_activity(&conn, "나활동");
    let act_ga = insert_activity(&conn, "가활동");
    let act_outside = insert_activity(&conn, "영역밖활동");
    link_area_activity(&conn, area, act_na);
    link_area_activity(&conn, area, act_ga);
    link_area_activity(&conn, area_alone, act_ga);
    let s1 = insert_student(&conn, 1, 1, 1, "김하나");
    let s2 = insert_student(&conn, 1, 1, 2, "이둘");
    let s3 = insert_student(&conn, 1, 1, 3, "박셋(미배정)");
    let s4 = insert_student(&conn, 1, 1, 4, "최넷(영역밖 기록만)");
    for s in [s1, s2, s4] {
        link_area_student(&conn, area, s);
    }
    link_area_student(&conn, area_alone, s1);
    insert_record(&conn, act_na, s1, &format!("나-{}", base_text(1)));
    insert_record(&conn, act_ga, s1, &format!("가-{}", base_text(2)));
    insert_record(&conn, act_na, s2, &base_text(3));
    insert_record(&conn, act_ga, s2, "");
    insert_record(&conn, act_ga, s3, &base_text(4)); // 영역에 배정되지 않은 학생
    insert_record(&conn, act_outside, s4, &base_text(5)); // 영역 활동이 아닌 기록

    let inputs = load_scopes(&conn, SimilarityUnit::Area, None, false, None).unwrap();
    let scope = inputs.iter().find(|i| i.id == area).unwrap();
    assert_eq!(scope.students.iter().map(|s| s.id).collect::<Vec<_>>(), vec![s1, s2]);
    let names: Vec<&str> = scope.docs[0].parts.iter().map(|p| p.activity_name.as_str()).collect();
    assert_eq!(names, vec!["가활동", "나활동"]);
    assert_eq!(scope.docs[1].parts.len(), 1);
    assert!(scope.areas.is_empty());

    let rep = check_similarity_impl(&conn, SimilarityUnit::Area, None, false, None).unwrap();
    assert_eq!(rep.scopes.len(), 2, "기록이 하나뿐인 영역도 범위로 남고 그룹만 비다");
    assert!(rep.scopes[1].groups.is_empty());
    assert_eq!(rep.scopes[0].name, "국어");
    assert_eq!(rep.student_count, 2);
    let g = &rep.scopes[0].groups[0];
    let two_parts = [&g.rep.parts, &g.members[0].parts].into_iter().find(|p| p.len() == 2).unwrap();
    assert_eq!(two_parts[0].activity_name, "가활동");
    assert!(sim_part_text(&two_parts[0]).starts_with("가-"));
}

#[test]
fn test_encrypted_db_is_decrypted_for_comparison() {
    let conn = setup_test_db();
    let key = derive_key("password", &[7u8; 16]);
    let act = insert_activity(&conn, "독서");
    let s1 = create_student_impl(&conn, 1, 1, 1, "김철수", Some(key)).unwrap();
    let s2 = create_student_impl(&conn, 1, 1, 2, "이영희", Some(key)).unwrap();
    upsert_record_impl(&conn, act, s1, &base_text(1), Some(key)).unwrap();
    upsert_record_impl(&conn, act, s2, &base_text(2), Some(key)).unwrap();

    let rep = check_similarity_impl(&conn, SimilarityUnit::Activity, None, false, Some(key)).unwrap();
    assert_eq!(rep.scopes.len(), 1);
    let g = &rep.scopes[0].groups[0];
    let names = [g.rep.student.name.as_str(), g.members[0].student.name.as_str()];
    assert!(names.contains(&"김철수") && names.contains(&"이영희"), "{names:?}");
    assert!(sim_part_text(&g.rep.parts[0]).contains("학급 회장으로서"));
}

// ── 성능 ───────────────────────────────────────────────

fn syllable_word(rng: &mut Lcg) -> String {
    const SYL: [char; 20] = ['가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하', '고', '노', '도', '로', '모', '보'];
    (0..3).map(|_| SYL[rng.below(SYL.len())]).collect()
}

#[test]
fn test_perf_300_docs_random_vocabulary() {
    // 어휘가 좁아 쌍마다 2-gram이 많이 겹치는 최악에 가까운 입력.
    let mut rng = Lcg(2026);
    let pool: Vec<String> = (0..80).map(|_| syllable_word(&mut rng)).collect();
    let docs: Vec<Doc> = (0..300)
        .map(|_| doc1(&(0..100).map(|_| pool[rng.below(pool.len())].as_str()).collect::<Vec<_>>().join(" ")))
        .collect();
    assert!(docs[0].parts[0].text.chars().count() >= 350);
    let t = std::time::Instant::now();
    let r = analyze_scope(&docs);
    let el = t.elapsed();
    eprintln!("perf random vocabulary: {:?}, groups={}, phrases={}", el, r.groups.len(), r.phrases.len());
    assert!(el.as_secs() < 30, "너무 느리다: {el:?}");
}

#[test]
fn test_perf_300_docs_shared_template_sentences() {
    // 모두가 몇 개의 상투 문장을 돌려 쓰는 입력 — 연속 일치 후보와 반복 표현이 가장 많이 나온다.
    let mut rng = Lcg(77);
    let templates: Vec<String> = (0..12).map(|i| filler("abcdefghijklmnopqrstuvwxyz", 14, 500 + i)).collect();
    let docs: Vec<Doc> = (0..300)
        .map(|i| {
            let mut s = Vec::new();
            for _ in 0..3 {
                s.push(templates[rng.below(templates.len())].clone());
            }
            s.push(filler("가나다라마바사아자차", 12, 1000 + i));
            doc1(&s.join(" "))
        })
        .collect();
    let t = std::time::Instant::now();
    let r = analyze_scope(&docs);
    let el = t.elapsed();
    eprintln!("perf shared templates: {:?}, groups={}, phrases={}", el, r.groups.len(), r.phrases.len());
    assert!(el.as_secs() < 30, "너무 느리다: {el:?}");
    assert!(!r.phrases.is_empty());
}

// ── 활동 단위 모아 비교(pooled) ─────────────────────────

#[test]
fn test_pooled_compares_across_activities_and_same_student() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "국어", 500);
    let a1 = insert_activity(&conn, "가활동");
    let a2 = insert_activity(&conn, "나활동");
    let a3 = insert_activity(&conn, "다활동(고르지 않음)");
    link_area_activity(&conn, area, a1);
    let s1 = insert_student(&conn, 1, 1, 1, "김하나");
    let s2 = insert_student(&conn, 1, 1, 2, "이둘");
    insert_record(&conn, a1, s1, &base_text(1)); // 같은 학생이 다른 활동에 같은 글
    insert_record(&conn, a2, s1, &base_text(2));
    insert_record(&conn, a2, s2, &base_text(3));
    insert_record(&conn, a3, s2, &base_text(4));
    insert_record(&conn, a3, s1, &base_text(5));
    link_area_student(&conn, area, s1);
    link_area_student(&conn, area, s2);

    let sel = [a1, a2];
    let pooled = check_similarity_impl(&conn, SimilarityUnit::Activity, Some(&sel), true, None).unwrap();
    assert_eq!(pooled.scopes.len(), 1);
    let sc = &pooled.scopes[0];
    assert_eq!((sc.id, sc.name.as_str()), (0, "선택한 활동 전체"));
    assert!(sc.areas.is_empty());
    assert_eq!(sc.record_count, 3);
    assert_eq!(pooled.record_count, 3);
    assert_eq!(pooled.student_count, 2, "학생은 중복 없이 센다");
    assert_eq!(sc.groups.len(), 1);
    let g = &sc.groups[0];
    let mut entries: Vec<(i64, i64)> = vec![(g.rep.student.id, g.rep.parts[0].activity_id)];
    entries.extend(g.members.iter().map(|m| (m.student.id, m.parts[0].activity_id)));
    entries.sort();
    assert_eq!(entries, vec![(s1, a1), (s1, a2), (s2, a2)]);
    for e in std::iter::once((&g.rep.student, &g.rep.parts)).chain(g.members.iter().map(|m| (&m.student, &m.parts))) {
        let expected: Vec<&str> = if e.1[0].activity_id == a1 { vec!["국어"] } else { vec![] };
        assert_eq!(e.0.areas.iter().map(|a| a.name.clone()).collect::<Vec<_>>(), expected);
    }

    // 모으지 않으면 활동마다 따로다.
    let separate = check_similarity_impl(&conn, SimilarityUnit::Activity, Some(&sel), false, None).unwrap();
    assert_eq!(separate.scopes.len(), 2);
    assert_eq!(separate.scopes[0].record_count, 1);
    assert_eq!(separate.scopes[0].groups.len(), 0);
    assert_eq!(separate.scopes[1].groups.len(), 1);

    // 선택이 없으면 전체 활동을 모은다.
    let all = check_similarity_impl(&conn, SimilarityUnit::Activity, None, true, None).unwrap();
    assert_eq!(all.scopes[0].record_count, 5);
}

#[test]
fn test_pooled_is_ignored_in_area_unit() {
    let conn = setup_test_db();
    let area = insert_area(&conn, "국어", 500);
    let a1 = insert_activity(&conn, "가활동");
    link_area_activity(&conn, area, a1);
    let s1 = insert_student(&conn, 1, 1, 1, "갑");
    let s2 = insert_student(&conn, 1, 1, 2, "을");
    for s in [s1, s2] {
        link_area_student(&conn, area, s);
        insert_record(&conn, a1, s, &base_text(s as u64));
    }
    let r = check_similarity_impl(&conn, SimilarityUnit::Area, None, true, None).unwrap();
    assert_eq!(r.scopes[0].id, area);
}

#[test]
fn test_perf_pooled_several_activities() {
    // 활동 6개 × 학생 60명 = 360개 기록을 한 범위로 모은다. 활동마다 상투 문장 몇 개를 돌려 쓴다.
    let mut rng = Lcg(5);
    let templates: Vec<String> = (0..10).map(|i| filler("abcdefghijklmnopqrstuvwxyz", 14, 900 + i)).collect();
    let docs: Vec<Doc> = (0..360usize)
        .map(|i| {
            let mut s = vec![templates[rng.below(templates.len())].clone(), templates[rng.below(templates.len())].clone()];
            s.push(filler("가나다라마바사아자차", 20, 3000 + i as u64));
            doc_parts(&[((i % 6) as i64 + 1, "활동", &s.join(" "))])
        })
        .collect();
    let t = std::time::Instant::now();
    let r = analyze_scope(&docs);
    let el = t.elapsed();
    eprintln!("perf pooled: {:?}, groups={}, phrases={}", el, r.groups.len(), r.phrases.len());
    assert!(el.as_secs() < 30, "너무 느리다: {el:?}");
}

// ── 점검 반영: 기준 크레이트 대조, 이동한 문장, 학생 수 ───────────

/// textdistance가 같은 2-gram 열(공백 제외)에 주는 값(%).
fn reference_pct(a: &str, b: &str) -> (u32, u32) {
    let grams = |t: &str| -> Vec<(char, char)> {
        let cs: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
        cs.windows(2).map(|w| (w[0], w[1])).collect()
    };
    let (ga, gb) = (grams(a), grams(b));
    let pct = |x: f64| (x * 100.0).round() as u32;
    (pct(Overlap::default().for_vec(&ga, &gb).nval()), pct(Cosine::default().for_vec(&ga, &gb).nval()))
}

#[test]
fn test_overlap_cosine_property_matches_textdistance() {
    // 정의가 textdistance와 같다는 것을 무작위 입력으로 지킨다: ASCII·한글·공백·빈 입력.
    let alphabet: Vec<char> = "abcab가나다라가나 \t\n".chars().collect();
    let mut rng = Lcg(2027);
    let gen = |rng: &mut Lcg| -> String {
        let n = rng.below(60);
        (0..n).map(|_| alphabet[rng.below(alphabet.len())]).collect()
    };
    for _ in 0..400 {
        let (a, b) = (gen(&mut rng), gen(&mut rng));
        let empty = |t: &str| t.chars().filter(|c| !c.is_whitespace()).count() < 2;
        if empty(&a) || empty(&b) {
            // 둘 다 비면 textdistance는 1이지만 엔진은 0이다. 한쪽만 비면 둘 다 0.
            assert_eq!(engine_pct(&a, &b), (0, 0), "a={a:?} b={b:?}");
            if !(empty(&a) && empty(&b)) {
                assert_eq!(reference_pct(&a, &b), (0, 0));
            }
        } else {
            assert_eq!(engine_pct(&a, &b), reference_pct(&a, &b), "a={a:?} b={b:?}");
        }
    }
}

#[test]
fn test_run_found_when_sentence_moved_among_reordered_content() {
    let six = "학급 회장으로서 친구들의 의견을 경청하고 갈등을";
    let (p, q, r) = (filler("abcdefghij", 8, 301), filler("klmnopqrst", 8, 302), filler("uvwxyz", 8, 303));
    let a = format!("{p} {six} {q} {r}");
    let b = format!("{r} {q} {six} {p}"); // 내용 순서를 뒤집고 문장은 다른 자리에
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    assert_eq!(r.groups.len(), 1);
    assert!(r.groups[0].members[0].run >= 6, "run={}", r.groups[0].members[0].run);
}

#[test]
fn test_moved_sentence_is_highlighted_on_both_sides() {
    let c2 = "발표 자료를 꼼꼼히 준비하여 모둠 친구들에게 차분하게 설명해 주었음";
    let a = format!("{} {} {}", COPIED, filler("abcdefghijkl", 6, 311), c2);
    let b = format!("{} {} {}", c2, filler("nopqrstuvwxy", 6, 312), COPIED); // 순서가 바뀌었다
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    let g = &r.groups[0];
    let marked = |parts: &[MarkedPart]| -> Vec<String> {
        parts[0].segs.iter().filter(|s| s.cluster.is_some()).map(|s| s.text.clone()).collect()
    };
    let mut rep = marked(&g.rep_parts);
    let mut mem = marked(&g.members[0].parts);
    rep.sort();
    mem.sort();
    assert_eq!(rep, mem);
    assert_eq!(rep.len(), 2, "{rep:?}");
}

#[test]
fn test_marks_per_member_are_capped() {
    // 서로 다른 3어절 구간이 수십 개 겹쳐도 칠하는 구간은 상한을 넘지 않는다.
    let triples: Vec<String> = (0..40).map(|i| filler("abcdefghijklmnopqrstuvwxyz", 3, 400 + i)).collect();
    let a = triples.join(" 가 ");
    let b = triples.join(" 나 ");
    let r = analyze_scope(&[doc1(&a), doc1(&b)]);
    let g = &r.groups[0];
    let n = g.members[0].parts[0].segs.iter().filter(|s| s.cluster.is_some()).count();
    assert!(n <= crate::similarity::MAX_MARKS_PER_MEMBER, "n={n}");
    assert!(n > 0);
}

#[test]
fn test_phrase_needs_two_distinct_students_not_two_records() {
    // 모아 비교: 한 학생이 두 활동에 같은 표현을 써도 한 명이다.
    let one = vec![
        doc_of(1, 1, &format!("{} {}", filler("abcdefghij", 6, 321), PHRASE)),
        doc_of(1, 2, &format!("{} {}", PHRASE, filler("klmnopqrst", 6, 322))),
        doc_of(2, 1, &filler("uvwxyz", 12, 323)),
    ];
    assert!(analyze_scope(&one).phrases.is_empty());

    let two = vec![
        doc_of(1, 1, &format!("{} {}", filler("abcdefghij", 6, 321), PHRASE)),
        doc_of(1, 2, &format!("{} {}", PHRASE, filler("klmnopqrst", 6, 322))),
        doc_of(2, 1, &format!("{} {}", PHRASE, filler("uvwxyz", 6, 323))),
    ];
    let r = analyze_scope(&two);
    let hit = r.phrases.iter().find(|p| p.text == PHRASE).expect("두 학생이 쓴 표현");
    assert_eq!(hit.records.len(), 3);
}

#[test]
fn test_phrase_is_one_row_not_overlapping_slices() {
    // 7어절 문장 하나를 세 학생이 같이 쓰면, 4어절 조각들이 아니라 그 문장 하나로 나온다.
    let s = "체육 대회 준비 과정에서 역할을 고르게 분담함";
    let docs = vec![
        doc_of(1, 1, &format!("{} {}", filler("abcdefghij", 6, 401), s)),
        doc_of(2, 1, &format!("{} {}", s, filler("klmnopqrst", 6, 402))),
        doc_of(3, 1, &format!("{} {} {}", filler("uvwxyz", 3, 403), s, filler("abcxyz", 3, 404))),
    ];
    let r = analyze_scope(&docs);
    let texts: Vec<&str> = r.phrases.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, vec![s]);
    assert_eq!(r.phrases[0].records.len(), 3);
}

#[test]
fn test_phrase_variant_attached_to_its_phrase() {
    // 가운데 한 어절만 바꿔 쓴 기록은 4어절 조각을 하나도 그대로 나누지 않지만, 글자로는 거의 같아 변형으로 묶인다.
    let s = "체육 대회 준비 과정에서 역할을 고르게 분담함";
    let v = "체육 대회 준비 과정에서도 역할을 고르게 분담함";
    let docs = vec![
        doc_of(1, 1, &format!("{} {}", filler("abcdefghij", 6, 501), s)),
        doc_of(2, 1, &format!("{} {}", s, filler("klmnopqrst", 6, 502))),
        doc_of(3, 1, &format!("{} {}", filler("uvwxyz", 6, 503), v)),
        doc_of(4, 1, &format!("{} 체육 대회 날 반 친구들과 응원가를 만들어 부름", filler("abcxyz", 6, 504))),
    ];
    let r = analyze_scope(&docs);
    let p = r.phrases.iter().find(|p| p.text == s).expect("그대로 쓴 표현");
    assert_eq!(p.records.len(), 2);
    assert_eq!(p.variants.len(), 1, "다른 문장은 변형이 아니다");
    let (d, parts, text) = &p.variants[0];
    assert_eq!((*d, text.as_str()), (2, v));
    let marked: String = parts.iter().flat_map(|q| &q.segs).filter(|g| g.cluster == Some(1)).map(|g| g.text.as_str()).collect();
    assert_eq!(marked, v);
}

#[test]
fn test_variant_used_by_two_students_is_not_its_own_row() {
    // 변형을 두 학생이 같이 써도 따로 한 행이 되지 않고, 많이 쓴 원 표현의 변형으로 묶인다.
    let s = "체육 대회 준비 과정에서 역할을 고르게 분담함";
    let v = "체육 대회 준비 과정에서도 역할을 고르게 분담함";
    let docs = vec![
        doc_of(1, 1, &format!("{} {}", filler("abcdefghij", 6, 601), s)),
        doc_of(2, 1, &format!("{} {}", s, filler("klmnopqrst", 6, 602))),
        doc_of(3, 1, &format!("{} {}", s, filler("abcxyz", 6, 605))),
        doc_of(4, 1, &format!("{} {}", filler("uvwxyz", 6, 603), v)),
        doc_of(5, 1, &format!("{} {}", v, filler("qrstuv", 6, 604))),
    ];
    let r = analyze_scope(&docs);
    let texts: Vec<&str> = r.phrases.iter().map(|p| p.text.as_str()).collect();
    assert_eq!(texts, vec![s]);
    assert_eq!(r.phrases[0].records.len(), 3);
    assert_eq!(r.phrases[0].variants.iter().map(|(d, _, _)| *d).collect::<Vec<_>>(), vec![3, 4]);
}

// ── 거르기 기준(#133 F1·F2) ────────────────────────────

/// 같은 8어절 문장에 기록마다 다른 글을 붙인다.
fn template_docs(n: usize) -> Vec<Doc> {
    let shared = filler("abcdefghij", 8, 7);
    (0..n).map(|i| doc1(&format!("{shared} {}", filler("klmnopqrst", 60, 1000 + i as u64)))).collect()
}

#[test]
fn test_sentence_shared_by_more_than_posting_limit_stays_one_group() {
    for n in [201, 250] {
        let r = analyze_scope(&template_docs(n));
        assert_eq!(r.groups.len(), 1, "{n}명");
        assert_eq!(r.groups[0].members.len(), n - 1);
        assert!(r.groups[0].members.iter().all(|m| m.best.run >= 8));
    }
}

#[test]
fn test_member_run_is_measured_when_representative_is_not_the_posting_hub() {
    // 첫 기록만 길면 대표가 다른 기록이 된다. 대표–그룹원의 연속 일치도 실제 값이어야 한다.
    let mut docs = template_docs(260);
    let shared = filler("abcdefghij", 8, 7);
    docs[0] = doc1(&format!("{shared} {}", filler("uvwxyz", 300, 5)));
    let r = analyze_scope(&docs);
    for g in &r.groups {
        assert!(g.members.iter().all(|m| m.run >= 8), "{:?}", g.members.iter().filter(|m| m.run < 8).count());
    }
}

#[test]
fn test_longest_shared_run_is_exact_beyond_slider_range() {
    let w: Vec<String> = filler("abcdefghij", 30, 3).split(' ').map(String::from).collect();
    let d0 = format!("{} {}", w[..12].join(" "), filler("klmnop", 5, 4));
    let full = w.join(" ");
    let keys: Vec<Vec<u64>> = [d0.as_str(), full.as_str(), full.as_str()]
        .iter()
        .map(|t| t.split(' ').map(|s| s.bytes().fold(0u64, |h, b| h.wrapping_mul(131).wrapping_add(b as u64))).collect())
        .collect();
    let best = longest_shared_runs(&keys);
    assert_eq!(best[1], Some((2, 30)));
    assert_eq!(best[2], Some((1, 30)));
    assert_eq!(best[0].unwrap().1, 12);
}

/// 작은 어휘의 무작위 입력에서 접미사 배열의 값이 전수 계산과 같은지 본다.
#[test]
fn test_longest_shared_runs_matches_brute_force() {
    let brute = |a: &[u64], b: &[u64]| {
        let mut best = 0;
        for i in 0..a.len() {
            for j in 0..b.len() {
                let len = a[i..].iter().zip(&b[j..]).take_while(|(x, y)| x == y).count();
                best = best.max(len as u32);
            }
        }
        best
    };
    let mut rng = Lcg(11);
    for _ in 0..500 {
        let n = 2 + rng.below(6);
        let keys: Vec<Vec<u64>> =
            (0..n).map(|_| (0..rng.below(15)).map(|_| rng.below(3) as u64).collect()).collect();
        let got = longest_shared_runs(&keys);
        for d in 0..n {
            let want = (0..n).filter(|&o| o != d).map(|o| brute(&keys[d], &keys[o])).max().unwrap_or(0);
            assert_eq!(got[d].map_or(0, |b| b.1), want, "{keys:?} {d}");
            if let Some((p, len)) = got[d] {
                assert_ne!(p, d);
                assert_eq!(brute(&keys[d], &keys[p]), len);
            }
        }
    }
}

/// 비슷한 상대가 있는 기록은 어느 그룹에든 들어 있고, 거르기 값이 모든 상대 중 최고다.
#[test]
fn test_every_doc_with_a_neighbor_is_grouped_with_its_best_values() {
    let mut rng = Lcg(21);
    let pieces: Vec<String> = (0..6).map(|i| filler("abcdefghij", 5, 60 + i)).collect();
    for round in 0..60 {
        let docs: Vec<Doc> = (0..3 + rng.below(10))
            .map(|i| {
                let mut t: Vec<String> = (0..rng.below(3)).map(|_| pieces[rng.below(6)].clone()).collect();
                t.push(filler("klmnopqrst", 1 + rng.below(8), (round * 100 + i) as u64));
                doc1(&t.join(" "))
            })
            .collect();
        let r = analyze_scope(&docs);
        let mut shown = std::collections::HashMap::new();
        for g in &r.groups {
            shown.insert(g.rep, g.rep_best);
            for m in &g.members {
                shown.insert(m.doc, m.best);
            }
        }
        for i in 0..docs.len() {
            let (mut pct, mut run) = (0, 0);
            for j in (0..docs.len()).filter(|&j| j != i) {
                // 둘만 분석하면 그 쌍의 값이 나온다(바닥 아래면 그룹이 없다).
                if let Some(g) = analyze_scope(&[docs[i].clone(), docs[j].clone()]).groups.first() {
                    pct = pct.max(g.members[0].overlap.max(g.members[0].cosine));
                    run = run.max(g.members[0].run);
                }
            }
            if pct >= FLOOR_PCT || run >= 4 {
                let b = shown.get(&i).unwrap_or_else(|| panic!("{round}: 기록 {i}가 안 보인다"));
                assert_eq!((b.pct, b.run), (pct, run), "{round}: 기록 {i}");
            }
        }
    }
}

/// 대표의 상대가 다른 그룹에 있으면 그 그룹에 손님으로 올라가, 걸러져도 사라지지 않는다.
#[test]
fn every_rep_with_outside_partner_is_a_guest_there() {
    let pool = ["확률과 통계의 원리를 탐구하여 발표함", "과학 실험 결과를 분석하고 보고서를 작성함", "모둠원과 협력하여 과제를 완성함", "수업에 성실하게 꾸준히 참여함", "역사 자료를 비교하며 자신의 견해를 밝힘", "알고리즘의 효율을 직접 측정해 설명함"];
    let mut rng = Lcg(7);
    let mut guests = 0;
    for _ in 0..200 {
        let docs: Vec<Doc> = (0..25).map(|_| doc1(&(0..2 + rng.below(3)).map(|_| pool[rng.below(pool.len())]).collect::<Vec<_>>().join(" "))).collect();
        let a = analyze_scope(&docs);
        for (i, home) in a.groups.iter().enumerate() {
            let best = home.rep_best;
            let in_own = home.members.iter().filter(|m| !m.guest).any(|m| m.best.pct >= best.pct);
            let hosted = a.groups.iter().enumerate().any(|(j, g)| j != i && g.members.iter().any(|m| m.guest && m.doc == home.rep));
            assert!(in_own || hosted, "대표 {}의 상대가 어디에도 없다", home.rep);
        }
        guests += a.groups.iter().flat_map(|g| &g.members).filter(|m| m.guest).count();
    }
    assert!(guests > 0, "손님이 생기는 입력이 아니다");
}

/// 더 많이 쓴 상투구로 끝나는 긴 문장도 반복 표현에 남는다.
#[test]
fn long_sentence_ending_in_common_phrase_is_kept() {
    let common = "탐구 활동에 적극적으로 참여함";
    let long = format!("신재생 에너지의 효율을 여러 조건에서 비교하는 {common}");
    let mut docs: Vec<Doc> = ["가나 다라 마바", "사아 자차 카타", "파하 거너 더러", "머버 서어 저처"].iter().map(|h| doc1(&format!("{h} {common}"))).collect();
    docs.extend((0..3).map(|_| doc1(&long)));
    let phrases = analyze_scope(&docs).phrases;
    assert!(phrases.iter().any(|p| p.text.contains("신재생")), "{:?}", phrases.iter().map(|p| &p.text).collect::<Vec<_>>());
}

/// 짧은 글은 무관한 기록을 끌어모으지 않고, 똑같은 글끼리만 묶인다.
#[test]
fn short_text_only_groups_with_identical_text() {
    let long = "신재생 에너지의 효율을 여러 조건에서 비교하는 탐구 활동에 참여함";
    assert!(analyze_scope(&[doc1("참여함."), doc1(long)]).groups.is_empty());
    let groups = analyze_scope(&[doc1("활동에 참여함."), doc1("활동에 참여함"), doc1(long)]).groups;
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].members.len(), 1);
}
