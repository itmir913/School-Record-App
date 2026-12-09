use crate::commands::update::is_installed_build;
use tauri::utils::config::BundleType;

#[test]
fn test_nsis_with_uninstaller_is_installed() {
    assert!(is_installed_build(Some(BundleType::Nsis), true));
}

#[test]
fn test_portable_exe_is_not_installed() {
    // `--no-bundle` 포터블: 표식이 그대로 남아 None이고 옆에 uninstall.exe도 없다.
    assert!(!is_installed_build(None, false));
}

#[test]
fn test_installed_exe_copied_elsewhere_is_not_installed() {
    // 설치된 exe를 복사하면 표식은 Nsis로 남지만 옆에 uninstall.exe가 없다.
    assert!(!is_installed_build(Some(BundleType::Nsis), false));
}

#[test]
fn test_portable_exe_in_another_install_dir_is_not_installed() {
    // 무설치 exe를 다른 앱의 설치 폴더에 둔 경우.
    assert!(!is_installed_build(None, true));
}

#[test]
fn test_other_bundle_types_are_not_installed() {
    for b in [BundleType::Msi, BundleType::App, BundleType::Dmg, BundleType::Deb] {
        assert!(!is_installed_build(Some(b), true));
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
