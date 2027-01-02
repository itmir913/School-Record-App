use crate::commands::spellcheck::*;

/// `tempfile`의 기본 폴더는 install_dir 테스트가 바꾸므로 쓰지 않는다.
fn rules_file(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("spellcheck-test-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("rules.json")
}

fn pairs(original: &str, fixed: &str) -> Vec<(String, String)> {
    suggestions(original, fixed, 0).into_iter().map(|s| (s.from, s.to)).collect()
}

fn own(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

#[test]
fn 어절마다_밑줄을_나눈다() {
    assert_eq!(pairs("맡은 역활을 성실이 함.", "맡은 역할을 성실히 함."), own(&[("역활을", "역할을"), ("성실이", "성실히")]));
    assert_eq!(pairs("조건부확률을 발표함.", "조건부 확률을 발표함."), own(&[("조건부확률을", "조건부 확률을")]));
    assert_eq!(pairs("지역 아동센터 방문", "지역아동센터 방문"), own(&[("지역 아동센터", "지역아동센터")]));
    assert!(pairs("그대로임.", "그대로임.").is_empty());
}

#[test]
fn 어절이_생기거나_사라지면_이웃을_함께_보여준다() {
    assert_eq!(pairs("발표를 함 함.", "발표를 함."), own(&[("발표를 함", "발표를")]));
    assert_eq!(pairs("수 있음", "할 수 있음"), own(&[("수", "할 수")]));
}

#[test]
fn 위치는_글자_단위이고_시작_위치를_더한다() {
    let list = suggestions("가 역활 나", "가 역할 나", 10);
    assert_eq!(list, vec![Suggestion { start: 12, end: 14, from: "역활".into(), to: "역할".into() }]);
}

#[test]
fn 기각하면_조사가_달라도_묻지_않고_되살릴_수_있다() {
    let file = rules_file("dismiss");
    assert!(read_rules(&file).unwrap().is_empty());
    dismiss_rule(&file, "조건부확률을", "조건부 확률을").unwrap();
    let rules = read_rules(&file).unwrap();
    let list = suggestions("조건부확률의 뜻과 역활", "조건부 확률의 뜻과 역할", 0);
    assert_eq!(not_dismissed(list, &rules).len(), 1);
    restore_rule(&file, &rules[0].from, &rules[0].to).unwrap();
    assert!(read_rules(&file).unwrap().is_empty());
}

#[test]
fn 깨진_기각_목록은_덮어쓰지_않는다() {
    let file = rules_file("broken");
    std::fs::write(&file, "{깨짐").unwrap();
    assert!(dismiss_rule(&file, "a", "b").is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{깨짐");
}

fn db_with_record(content: &str) -> rusqlite::Connection {
    let conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(include_str!("../schema.sql")).unwrap();
    conn.execute("INSERT INTO Student (id, grade, class_num, number, name) VALUES (1, 1, 1, 1, '가')", []).unwrap();
    conn.execute("INSERT INTO Activity (id, name) VALUES (1, '활동')", []).unwrap();
    conn.execute("INSERT INTO ActivityRecord (activity_id, student_id, content) VALUES (1, 1, ?1)", [content]).unwrap();
    conn
}

fn value(conn: &rusqlite::Connection, sql: &str) -> String {
    conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn 수락하면_바꾸고_전_내용을_남기고_뒤_밑줄을_옮긴다() {
    let before = "조건부확률을 정리햇음.";
    let mut conn = db_with_record(before);
    let mut list = suggestions(before, "조건부 확률을 정리했음.", 0);
    let first = list.remove(0);
    let applied = apply_suggestion_impl(&mut conn, 1, 1, before, &first, list, true, None).unwrap();
    assert_eq!(applied.content, "조건부 확률을 정리햇음.");
    assert_eq!(value(&conn, "SELECT content FROM ActivityRecord"), applied.content);
    assert_eq!(value(&conn, "SELECT content FROM ActivityRecordHistory"), before);
    let second = &applied.rest[0];
    let chars: Vec<char> = applied.content.chars().collect();
    assert_eq!(chars[second.start..second.end].iter().collect::<String>(), second.from);
}

#[test]
fn 검사한_뒤_바뀐_글에는_적용하지_않는다() {
    let mut conn = db_with_record("새로 고친 글");
    let target = Suggestion { start: 0, end: 2, from: "역활".into(), to: "역할".into() };
    assert!(apply_suggestion_impl(&mut conn, 1, 1, "역활 수행", &target, vec![], true, None).is_err());
    assert_eq!(value(&conn, "SELECT content FROM ActivityRecord"), "새로 고친 글");
}

#[test]
fn 밑줄_구간은_겹치지_않는다() {
    let words = ["가나", "역할", "함.", "나"];
    let texts: Vec<String> = (0..words.len().pow(4))
        .map(|n| (0..4).map(|k| words[n / words.len().pow(k) % words.len()]).collect::<Vec<_>>())
        .flat_map(|w| [w[..2].join(" "), w[1..].join(" "), w.join(" ")])
        .collect();
    for (a, b) in texts.iter().zip(texts.iter().rev().skip(7)) {
        let list = suggestions(a, b, 0);
        assert!(list.windows(2).all(|w| w[0].end <= w[1].start), "{a} -> {b}: {list:?}");
    }
}

#[test]
fn 중지_전에_맡긴_검사는_검사기를_띄우지_않는다() {
    let engine = SpellEngine::default();
    let session = engine.session();
    engine.stop().unwrap();
    let error = engine.check(std::path::Path::new("/없는 폴더"), session, "글", |_, _, _| Ok(())).unwrap_err();
    assert!(error.contains("중지"), "{error}");
}

#[test]
fn 검사_대상을_단위와_id로_거른다() {
    let conn = crate::tests::setup_test_db();
    conn.execute_batch(
        "INSERT INTO Student (id, grade, class_num, number, name) VALUES (1, 1, 1, 1, '가'), (2, 1, 1, 2, '나');
         INSERT INTO Area (id, name, byte_limit) VALUES (1, '영역', 1500);
         INSERT INTO Activity (id, name) VALUES (1, '하나'), (2, '둘');
         INSERT INTO AreaActivity (area_id, activity_id) VALUES (1, 1);
         INSERT INTO AreaStudent (area_id, student_id) VALUES (1, 1);
         INSERT INTO ActivityRecord (activity_id, student_id, content) VALUES (1, 1, '글 하나'), (2, 1, '글 둘'), (1, 2, '미배정 글');",
    )
    .unwrap();
    let ids = |unit: &str, pick: Option<Vec<i64>>| -> Vec<i64> {
        let mut out: Vec<i64> =
            spellcheck_records_impl(&conn, unit, pick, None).unwrap().iter().map(|r| r.activity_id).collect();
        out.sort();
        out
    };
    // 전체 영역은 영역에 속한 기록만이라 영역을 모두 선택한 것과 같다. 학생 2는 영역에 배정되지 않았다.
    assert_eq!(ids("area", None), vec![1]);
    assert_eq!(ids("activity", None), vec![1, 1, 2]);
    assert_eq!(ids("area", Some(vec![1])), vec![1]);
    assert_eq!(ids("activity", Some(vec![2])), vec![2]);
    assert!(ids("activity", Some(vec![])).is_empty());
    assert!(spellcheck_records_impl(&conn, "반", None, None).is_err());
}

/// 가짜 검사기(셸 스크립트)로 프로세스가 실제로 끝나는지 본다. 끝난 프로세스의 메모리는 OS가 거둔다.
#[cfg(unix)]
#[test]
fn 검사_중에_중지하면_검사기_프로세스가_끝난다() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("spell-stop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join(crate::commands::spellcheck::ENGINE);
    // 준비됐다고 알리고, 자기 번호를 남긴 뒤, 답하지 않고 머문다.
    std::fs::write(&script, "#!/bin/sh\necho $$ > \"$(dirname \"$0\")/pid\"\necho '{\"ready\":true}'\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let engine = SpellEngine::default();
    let session = engine.session();
    let (worker, checking) = (engine.clone(), dir.clone());
    let check = std::thread::spawn(move || worker.check(&checking, session, "글", |_, _, _| Ok(())));
    let started = std::time::Instant::now();
    let pid = loop {
        assert!(started.elapsed().as_secs() < 10, "가짜 검사기가 뜨지 않았다");
        match std::fs::read_to_string(dir.join("pid")) {
            Ok(text) if text.ends_with('\n') => break text.trim().to_string(),
            _ => std::thread::sleep(std::time::Duration::from_millis(10)),
        }
    };
    let alive = || std::process::Command::new("kill").args(["-0", &pid]).stderr(std::process::Stdio::null()).status().unwrap().success();
    assert!(alive());

    engine.stop().unwrap();

    assert!(!alive());
    assert!(check.join().unwrap().is_err());
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(unix)]
#[test]
fn 같은_글은_검사기_없이_다시_돌려주고_비우면_잊는다() {
    use std::os::unix::fs::PermissionsExt;
    let dir = std::env::temp_dir().join(format!("spell-cache-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join(crate::commands::spellcheck::ENGINE);
    std::fs::write(
        &script,
        "#!/bin/sh\necho '{\"ready\":true}'\nread line\necho '{\"id\":1,\"start\":0,\"original\":\"됬다\",\"fixed\":\"됐다\"}'\necho '{\"id\":1,\"done\":true}'\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let engine = SpellEngine::default();
    let run = |engine: &SpellEngine| {
        let mut out = Vec::new();
        engine.check_cached(&dir, engine.session(), "됬다", |list| {
            out.extend(list);
            Ok(())
        })?;
        Ok::<_, String>(out)
    };
    let first = run(&engine).unwrap();
    assert_eq!(first.len(), 1);

    // 검사기가 없어도 같은 결과가 나온다.
    engine.stop().unwrap();
    std::fs::remove_file(&script).unwrap();
    assert_eq!(run(&engine).unwrap(), first);

    engine.forget().unwrap();
    assert!(run(&engine).is_err());
    std::fs::remove_dir_all(dir).unwrap();
}
