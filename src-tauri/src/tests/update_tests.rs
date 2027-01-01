use crate::commands::update::is_installed_build;
use tauri::utils::config::BundleType;

#[test]
fn test_nsis_is_installed() {
    assert!(is_installed_build(Some(BundleType::Nsis)));
}

#[test]
fn test_portable_exe_is_not_installed() {
    // `--no-bundle` 포터블: 번들러가 표식을 박지 않아 None이다.
    assert!(!is_installed_build(None));
}

#[test]
fn test_other_bundle_types_are_not_installed() {
    for b in [BundleType::Msi, BundleType::App, BundleType::Dmg, BundleType::Deb] {
        assert!(!is_installed_build(Some(b)));
    }
}

// 화면(updateStore.js)이 {event, data:{contentLength|chunkLength}}로 읽는다. 모양이 바뀌면 진행률이 멈춘다.
#[test]
fn test_download_event_shape_matches_frontend() {
    use crate::commands::update::DownloadEvent;
    let s = |e| serde_json::to_string(&e).unwrap();
    assert_eq!(s(DownloadEvent::Started { content_length: Some(10) }), r#"{"event":"started","data":{"contentLength":10}}"#);
    assert_eq!(s(DownloadEvent::Progress { chunk_length: 3 }), r#"{"event":"progress","data":{"chunkLength":3}}"#);
    assert_eq!(s(DownloadEvent::Finished), r#"{"event":"finished"}"#);
}

// 주소 차례 돌리기: 시도마다 다른 주소가 맨 앞에 서고, 주소는 하나도 버리지 않는다.
#[test]
fn test_rotate_puts_each_address_first_once() {
    use crate::commands::update::rotate;
    use std::net::SocketAddr;
    let addrs: Vec<SocketAddr> = (1..=4).map(|i| format!("185.199.108.{i}:443").parse().unwrap()).collect();
    let firsts: Vec<SocketAddr> = (0..4).map(|o| rotate(addrs.clone(), o)[0]).collect();
    assert_eq!(firsts, addrs);
    assert_eq!(rotate(addrs.clone(), 5), rotate(addrs.clone(), 1));
    let mut all = rotate(addrs.clone(), 2);
    all.sort();
    assert_eq!(all, addrs);
    assert!(rotate(Vec::new(), 3).is_empty());
}

#[test]
fn macos에서_읽기_전용이면_이동하라고_안내한다() {
    use crate::commands::update::install_error_message;
    let cause = "Read-only file system (os error 30) at path \"/Volumes/x\"";
    assert!(install_error_message(cause, true).contains("Applications"));
    assert!(!install_error_message(cause, false).contains("Applications"));
    assert!(!install_error_message("서명 불일치", true).contains("Applications"));
}

#[test]
fn 실행_경로가_app_묶음_안일_때만_묶음으로_본다() {
    use crate::commands::update::is_in_app_bundle;
    use std::path::Path;
    assert!(is_in_app_bundle(Path::new("/Applications/이름 있는 앱.app/Contents/MacOS/school-record-app")));
    assert!(!is_in_app_bundle(Path::new("/repo/src-tauri/target/release/school-record-app")));
    assert!(!is_in_app_bundle(Path::new("/Applications/a.app/Contents/Resources/x")));
}
