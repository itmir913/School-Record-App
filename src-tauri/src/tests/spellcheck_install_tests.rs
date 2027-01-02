#[cfg(any(windows, target_os = "macos"))]
use crate::commands::spellcheck_install::download_mb;
use crate::commands::spellcheck_install::{tool_state, ToolState, remove_impl, install_impl, pack, PackFile};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;

/// 요청 경로의 이름에 맞는 본문을 주는 작은 HTTP 서버. 없는 이름은 404.
fn serve(bodies: &'static [(&'static str, &'static [u8])]) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let request = lines.next().unwrap().unwrap();
            while lines.next().unwrap().unwrap() != "" {}
            let name = request.split(' ').nth(1).unwrap().trim_start_matches('/').to_string();
            let found = bodies.iter().find(|(n, _)| *n == name);
            let (status, body): (&str, &[u8]) = match found {
                Some((_, body)) => ("200 OK", body),
                None => ("404 Not Found", b""),
            };
            write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).unwrap();
            stream.write_all(body).unwrap();
        }
    });
    base
}

const ABC_SHA: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn file(base: &str, path: &'static str, name: &str, sha256: &'static str) -> PackFile {
    PackFile { path, url: Box::leak(format!("{base}/{name}").into_boxed_str()), sha256 }
}

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("spell-install-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn install(dir: &std::path::Path, files: &[PackFile]) -> (Result<(), String>, Vec<(u64, u64)>) {
    let (result, seen, _) = install_counting(dir, files);
    (result, seen)
}

/// 마지막 값은 "파일을 바꾸기 직전" 알림이 불린 횟수다. 캐시를 여기서 지운다.
fn install_counting(dir: &std::path::Path, files: &[PackFile]) -> (Result<(), String>, Vec<(u64, u64)>, u32) {
    let (mut seen, mut replaced) = (Vec::new(), 0);
    let progress = |p: crate::commands::spellcheck_install::InstallProgress| seen.push((p.received, p.total));
    let result = tauri::async_runtime::block_on(install_impl(dir, files, progress, || replaced += 1));
    (result, seen, replaced)
}

#[test]
fn installs_verified_files_and_reports_progress() {
    let base = serve(&[("abc", b"abc")]);
    let dir = temp("ok");
    let files = [file(&base, "kecco/config.json", "abc", ABC_SHA), file(&base, "model", "abc", ABC_SHA)];

    let (result, seen) = install(&dir, &files);

    result.unwrap();
    assert_eq!(std::fs::read(dir.join("kecco/config.json")).unwrap(), b"abc");
    assert_eq!(std::fs::read(dir.join("model")).unwrap(), b"abc");
    assert!(!dir.join(".download").exists());
    assert_eq!(seen.last(), Some(&(100, 100)));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn installs_nothing_when_any_file_fails_and_reuses_verified_ones() {
    let base = serve(&[("abc", b"abc"), ("bad", b"abd")]);
    let dir = temp("bad");
    let good = file(&base, "first", "abc", ABC_SHA);

    // 받는 중인 파일은 남으므로 경우마다 다른 자리에 받는다.
    for (path, name) in [("a", "bad"), ("d", "missing")] {
        let (result, _, replaced) = install_counting(&dir, &[good, file(&base, path, name, ABC_SHA)]);
        assert!(result.is_err(), "{name}");
        assert_eq!(replaced, 0, "받지 못했으면 바꾸지 않는다");
        assert!(!dir.join("first").exists());
        assert!(!dir.join(path).exists());
    }

    // 이미 확인한 파일은 다시 받지 않는다(주소가 없어져도 설치된다).
    let gone = PackFile { url: "http://127.0.0.1:1/gone", ..good };
    let (result, _, replaced) = install_counting(&dir, &[gone]);
    result.unwrap();
    assert_eq!(replaced, 1);
    assert_eq!(std::fs::read(dir.join("first")).unwrap(), b"abc");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn refuses_while_another_window_is_downloading() {
    let dir = temp("locked");
    std::fs::create_dir_all(&dir).unwrap();
    let other = std::fs::File::create(dir.with_extension("lock")).unwrap();
    other.lock().unwrap();
    let files = [file("http://127.0.0.1:1", "model", "abc", ABC_SHA)];

    assert_eq!(install(&dir, &files).0, Err("다른 창에서 다운로드하고 있습니다.".to_string()));
    assert!(!dir.join("model").exists());
    // 삭제도 같은 잠금을 잡는다. 받는 중인 폴더를 지우지 않는다.
    let mut removing = 0;
    assert!(remove_impl(&dir, || removing += 1).is_err());
    assert_eq!(removing, 0, "잠금을 얻기 전에는 지우지 않는다");
    assert!(dir.exists());
    drop(other);
    remove_impl(&dir, || removing += 1).unwrap();
    assert_eq!(removing, 1);
    assert!(!dir.exists());
    std::fs::remove_file(dir.with_extension("lock")).unwrap();
}

#[test]
fn keeps_intact_installed_files() {
    let dir = temp("keep");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("model"), "abc").unwrap();

    install(&dir, &[file("http://127.0.0.1:1", "model", "abc", ABC_SHA)]).0.unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn pinned_pack_is_complete() {
    let files = pack();
    if cfg!(any(windows, target_os = "macos")) {
        for name in ["neospike.safetensors", "check_patterns.tsv", "kecco/config.json", "kecco/tokenizer.json", "kecco-q8.gguf"] {
            assert!(files.iter().any(|f| f.path == name), "{name}");
        }
        assert_eq!(files.last().map(|f| f.path), Some(crate::commands::spellcheck::ENGINE));
    } else {
        assert!(files.is_empty());
    }
    for f in files {
        assert!(f.url.starts_with("https://github.com/itmir913/korean-spellcheck-rs/releases/download/"), "{}", f.url);
        assert!(f.sha256.len() == 64 && f.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "{}", f.path);
    }
}

#[test]
fn 설치한_버전으로_업데이트_여부를_정한다() {
    let dir = temp("state");
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(tool_state(&dir, false), ToolState::Missing);
    // 버전 파일이 없는 설치는 엔진 0.1.0이다. 최소 버전보다 낮다.
    assert_eq!(tool_state(&dir, true), ToolState::Required);
    let write = |engine: &str, models: &str| {
        let text = format!("{{\"engine\":\"{engine}\",\"models\":\"{models}\"}}");
        std::fs::write(dir.join("versions.json"), text).unwrap();
    };
    write("0.3.0", "1.0.0");
    assert_eq!(tool_state(&dir, true), ToolState::Ready);
    write("0.10.0", "2.0.0");
    assert_eq!(tool_state(&dir, true), ToolState::Ready);
    std::fs::remove_dir_all(dir).unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
#[test]
fn 받을_용량은_옛_묶음의_어림_크기를_더한다() {
    let dir = temp("size");
    std::fs::create_dir_all(dir.join("kecco")).unwrap();
    let full = download_mb(&dir);
    for file in pack() {
        std::fs::write(dir.join(file.path), "").unwrap();
    }
    let size = |engine: &str, models: &str| {
        let text = serde_json::json!({"engine": engine, "models": models}).to_string();
        std::fs::write(dir.join("versions.json"), text).unwrap();
        download_mb(&dir)
    };
    let (engine, models) = (size("0.1.0", "1.0.0"), size("0.3.0", "0.9.0"));
    assert!(engine > 0 && models > engine);
    assert_eq!(size("0.1.0", "0.9.0"), engine + models);
    assert_eq!(full, engine + models);
    assert_eq!(size("0.3.0", "1.0.0"), 0);
    std::fs::remove_dir_all(dir).unwrap();
}
