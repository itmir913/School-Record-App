use crate::commands::file::{paths_exist_impl, PATHS_EXIST_MAX};

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "school_record_paths_exist_{}_{}_{}",
        tag,
        std::process::id(),
        nanos
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn paths_exist_reports_each_path_in_order() {
    let dir = temp_dir("order");
    let present = dir.join("있음.db");
    std::fs::write(&present, b"x").unwrap();
    let missing = dir.join("없음.db");

    let got = paths_exist_impl(&[
        missing.to_string_lossy().into_owned(),
        present.to_string_lossy().into_owned(),
    ])
    .unwrap();
    assert_eq!(got, vec![false, true]);

    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn paths_exist_treats_directory_and_empty_as_missing() {
    let dir = temp_dir("dir");
    let got = paths_exist_impl(&[dir.to_string_lossy().into_owned(), String::new()]).unwrap();
    assert_eq!(got, vec![false, false]);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn paths_exist_does_not_create_anything() {
    let dir = temp_dir("nocreate");
    let missing = dir.join("만들면안됨.db");
    paths_exist_impl(&[missing.to_string_lossy().into_owned()]).unwrap();
    assert!(!missing.exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn paths_exist_rejects_too_many_paths() {
    let paths = vec!["a".to_string(); PATHS_EXIST_MAX + 1];
    assert!(paths_exist_impl(&paths).is_err());
    let ok = vec!["a".to_string(); PATHS_EXIST_MAX];
    assert_eq!(paths_exist_impl(&ok).unwrap().len(), PATHS_EXIST_MAX);
}
