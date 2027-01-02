#[cfg(unix)]
use crate::commands::project::{close_with_spellcheck, new_project_impl, switching_file};
use crate::commands::spellcheck::SpellEngine;
use crate::commands::spellcheck_cache::*;
#[cfg(unix)]
use crate::state::{CryptoState, CryptoStateHandle, DbPathState, DbState, ReplaceCache, ReplaceCacheState};
#[cfg(unix)]
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(unix)]
use std::sync::Mutex;

#[test]
fn 항목이_넘치면_오래_쓰지_않은_것부터_버린다() {
    let mut cache = SpellCache::default();
    let hash = |n: usize| {
        let mut h = [0u8; 32];
        h[..8].copy_from_slice(&(n as u64).to_le_bytes());
        h
    };
    for n in 0..MAX_ENTRIES {
        cache.insert(hash(n), Vec::new());
    }
    assert!(cache.get(&hash(0)).is_some());
    cache.insert(hash(MAX_ENTRIES), Vec::new());
    assert!(cache.len() <= MAX_ENTRIES);
    assert!(cache.get(&hash(0)).is_some(), "방금 쓴 것은 남는다");
    assert!(cache.get(&hash(MAX_ENTRIES)).is_some());
    assert!(cache.get(&hash(1)).is_none());
}

#[test]
fn 오래_쓰지_않은_캐시만_지운다() {
    let dir = folder("unused");
    std::fs::write(dir.join("a.cache"), "x").unwrap();
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    remove_unused(&dir, std::time::SystemTime::now() + day * 179);
    assert!(dir.join("a.cache").exists());
    remove_unused(&dir, std::time::SystemTime::now() + day * 181);
    assert!(!dir.join("a.cache").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn 실패한_작업의_오류에는_경고를_붙인다() {
    assert_eq!(with_warning(Ok(()), Some("경고".into())), Ok(Some("경고".into())));
    assert_eq!(with_warning(Err("닫기".into()), Some("경고".into())), Err("닫기\n경고".into()));
}

#[test]
fn 중지_전에_맡긴_검사의_결과는_담지_않는다() {
    let engine = SpellEngine::default();
    let session = engine.session();
    engine.remember(session, "앞", &[]).unwrap();
    engine.stop().unwrap();
    engine.remember(session, "뒤", &[]).unwrap();
    assert_eq!(engine.cache().unwrap().len(), 1);
}

fn folder(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("spell-cache-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// 실제 파일을 연 상태와 가짜 검사기.
#[cfg(unix)]
struct Open {
    root: PathBuf,
    state: DbState,
    path: DbPathState,
    crypto: CryptoStateHandle,
    replace: ReplaceCacheState,
    places: Places,
}

#[cfg(unix)]
impl Open {
    const TEXT: &'static str = "첫 문장. 됬다";

    fn new(tag: &str) -> Self {
        let root = folder(&format!("root-{tag}"));
        let tool = crate::tests::spellcheck_tests::fake_engine(&format!("cache-{tag}"), 2);
        let open = Open {
            places: Places { tool, cache: root.join("cache") },
            root,
            state: DbState::new(None),
            path: DbPathState(Mutex::new(None)),
            crypto: CryptoStateHandle::new(CryptoState::empty()),
            replace: Mutex::new(ReplaceCache { ruleset_version: 0, entries: HashMap::new() }),
        };
        open.create("a.db");
        open
    }

    fn create(&self, name: &str) {
        let file = self.root.join(name);
        new_project_impl(file.to_str().unwrap(), "0.0.0", &self.state, &self.path, &self.crypto, &self.replace).unwrap();
    }

    fn encrypt(&self) {
        let mut guard = self.state.0.lock().unwrap();
        crate::commands::crypto::enable_encryption_impl(guard.as_mut().unwrap(), &self.crypto, &self.path, "pass1234").unwrap();
    }

    fn adopt(&self, engine: &SpellEngine) -> Option<String> {
        adopt(engine, &self.state, &self.path, &self.crypto, &self.places)
    }

    fn save(&self, engine: &SpellEngine) -> Option<String> {
        save(engine, &self.state, &self.path, &self.crypto, &self.places)
    }

    fn check(&self, engine: &SpellEngine) {
        engine.check(&self.places.tool, engine.session(), Self::TEXT, |_| Ok(())).unwrap();
    }

    /// 새 엔진(앱을 다시 켠 것)이 다시 검사해야 하는가. 아니면 밑줄도 나와야 한다.
    fn pending_after_restart(&self) -> bool {
        let engine = SpellEngine::default();
        assert_eq!(self.adopt(&engine), None);
        let (known, pending) = engine.prepare(&self.places.tool, engine.session(), Self::TEXT).unwrap();
        assert_eq!(known.is_empty(), pending);
        engine.stop().unwrap();
        pending
    }

    fn files(&self) -> Vec<PathBuf> {
        std::fs::read_dir(&self.places.cache)
            .map(|d| d.map(|e| e.unwrap().path()).collect())
            .unwrap_or_default()
    }

    /// 검사 한 번을 마치고 저장한 암호화 파일.
    fn saved(tag: &str) -> Self {
        let open = Self::new(tag);
        open.encrypt();
        let engine = SpellEngine::default();
        assert_eq!(open.adopt(&engine), None);
        open.check(&engine);
        assert_eq!(open.save(&engine), None);
        engine.stop().unwrap();
        assert_eq!(open.files().len(), 1);
        open
    }

    fn end(self) {
        drop(self.state);
        std::fs::remove_dir_all(self.root).unwrap();
        std::fs::remove_dir_all(self.places.tool).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn 암호화한_파일은_다시_켜도_검사_결과가_남고_평문은_적지_않는다() {
    let open = Open::saved("restore");
    assert!(!open.pending_after_restart());
    let bytes = std::fs::read(&open.files()[0]).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    for plain in ["됬다", "됐다", "entries", "version"] {
        assert!(!text.contains(plain), "{plain}");
    }
    // 본문 전체가 암호문 하나다. 문장 해시도 드러나지 않는다.
    let (nonce, body) = text.split_once(':').unwrap();
    assert!(nonce.chars().chain(body.chars()).all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c)));
    open.end();
}

#[cfg(unix)]
#[test]
fn 암호화하지_않은_파일은_캐시_파일을_만들지_않는다() {
    let open = Open::new("plain");
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    assert_eq!(open.save(&engine), None);
    assert!(!open.places.cache.exists());
    engine.stop().unwrap();
    open.end();
}

#[cfg(unix)]
#[test]
fn 닫지_않고_다른_파일을_열어도_앞_결과는_저장되지_않는다() {
    let open = Open::new("switch");
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    open.create("b.db");
    open.encrypt();
    // 새 파일의 prepare 전에 저장이 불려도, 그 뒤에 불려도 남지 않는다.
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    assert_eq!(open.adopt(&engine), None);
    assert!(engine.prepare(&open.places.tool, engine.session(), Open::TEXT).unwrap().1);
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    engine.stop().unwrap();
    open.end();
}

#[cfg(unix)]
#[test]
fn 소유_표시_전에_검사한_것은_저장하지_않는다() {
    let open = Open::new("unowned");
    open.encrypt();
    let engine = SpellEngine::default();
    open.check(&engine);
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    engine.stop().unwrap();
    open.end();
}

#[cfg(unix)]
#[test]
fn 검사_도중_도구_버전이_바뀌면_옛_결과를_저장하지_않는다() {
    let open = Open::new("version");
    open.encrypt();
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    std::fs::write(open.places.tool.join("versions.json"), r#"{"engine":"9.0.0","models":"9.0.0"}"#).unwrap();
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    engine.stop().unwrap();
    open.end();
}

#[cfg(unix)]
#[test]
fn 다른_버전과_손상된_캐시는_읽지_않는다() {
    let open = Open::saved("stale");
    std::fs::write(open.places.tool.join("versions.json"), r#"{"engine":"9.0.0","models":"9.0.0"}"#).unwrap();
    assert!(open.pending_after_restart());
    std::fs::remove_file(open.places.tool.join("versions.json")).unwrap();
    assert!(!open.pending_after_restart());
    std::fs::write(&open.files()[0], "깨짐").unwrap();
    assert!(open.pending_after_restart());
    assert!(open.files().is_empty(), "손상된 파일은 지운다");
    open.end();
}

#[cfg(unix)]
#[test]
fn 비밀번호를_바꾸거나_암호화를_끄면_옛_캐시가_남지_않는다() {
    use crate::commands::crypto::{change_encryption_password_impl, disable_encryption_impl};
    let open = Open::saved("rekey");
    {
        let mut guard = open.state.0.lock().unwrap();
        let (_, warning) = discarding_old(guard.as_mut().unwrap(), Ok(open.places.cache.clone()), |conn| {
            change_encryption_password_impl(conn, &open.crypto, &open.path, "pass1234", "pass5678")
        })
        .unwrap();
        assert_eq!(warning, None);
    }
    assert!(open.files().is_empty());

    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    assert_eq!(open.save(&engine), None);
    engine.stop().unwrap();
    assert_eq!(open.files().len(), 1);
    {
        let mut guard = open.state.0.lock().unwrap();
        discarding_old(guard.as_mut().unwrap(), Ok(open.places.cache.clone()), |conn| {
            disable_encryption_impl(conn, &open.crypto, &open.path)
        })
        .unwrap();
    }
    assert!(open.files().is_empty());
    open.end();
}

#[cfg(unix)]
#[test]
fn 검사_도구를_지우면_캐시_폴더도_지운다() {
    let open = Open::saved("remove");
    assert_eq!(remove_all(&open.places.cache), None);
    assert!(!open.places.cache.exists());
    assert_eq!(remove_all(&open.places.cache), None);
    open.end();
}

#[cfg(unix)]
#[test]
fn 저장에_실패하면_경고하고_다음에_다시_쓴다() {
    let open = Open::new("retry");
    open.encrypt();
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    // 폴더 자리에 파일이 있으면 쓸 수 없다.
    std::fs::write(&open.places.cache, "").unwrap();
    assert!(open.save(&engine).unwrap().contains("보관하지 못했습니다"));
    std::fs::remove_file(&open.places.cache).unwrap();
    assert_eq!(open.save(&engine), None);
    engine.stop().unwrap();
    assert!(!open.pending_after_restart());
    open.end();
}

#[cfg(unix)]
#[test]
fn 중지한_뒤_늦게_끝난_검사는_저장되지_않는다() {
    let open = Open::new("late");
    open.encrypt();
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    let session = engine.session();
    // 첫 문장을 넘긴 뒤 중지하고 비운다. 남은 문장의 결과는 담기지 않아야 한다.
    let stopper = engine.clone();
    let result = engine.check(&open.places.tool, session, Open::TEXT, |_| {
        stopper.forget();
        stopper.stop()
    });
    assert!(result.is_err());
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    open.end();
}

#[cfg(unix)]
#[test]
fn 저장본을_못_읽으면_덮어쓰지_않고_나중에_합친다() {
    let open = Open::saved("unread");
    let file = open.files()[0].clone();
    let aside = open.root.join("aside");
    std::fs::rename(&file, &aside).unwrap();
    // 폴더가 그 자리에 있으면 읽지 못한다.
    std::fs::create_dir(&file).unwrap();
    let engine = SpellEngine::default();
    assert!(open.adopt(&engine).unwrap().contains("읽지 못했습니다"));
    engine.remember(engine.session(), "다른 문장.", &[]).unwrap();
    assert!(open.save(&engine).is_some(), "못 읽었으면 쓰지 않는다");
    std::fs::remove_dir(&file).unwrap();
    std::fs::rename(&aside, &file).unwrap();
    assert_eq!(open.save(&engine), None);
    assert_eq!(engine.cache().unwrap().len(), 3);
    assert!(!open.pending_after_restart());
    open.end();
}

#[cfg(unix)]
#[test]
fn 소유_파일이_바뀌면_읽기_전에_비운다() {
    let open = Open::new("reown");
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    open.check(&engine);
    open.create("b.db");
    open.encrypt();
    assert_eq!(open.adopt(&engine), None);
    assert_eq!(engine.cache().unwrap().len(), 0);
    engine.stop().unwrap();
    open.end();
}

#[cfg(unix)]
#[test]
fn 평문_파일을_검사하는_중에_암호화_파일을_열어도_앞_결과는_남지_않는다() {
    let open = Open::new("midway");
    open.create("b.db");
    open.encrypt();
    let secret = open.root.join("b.db");
    open.create("plain.db");
    let engine = SpellEngine::default();
    assert_eq!(open.adopt(&engine), None);
    let checking = engine.clone();
    let result = checking.check(&open.places.tool, checking.session(), Open::TEXT, |_| {
        switching_file(&engine, || {
            crate::commands::project::open_project_impl(
                secret.to_str().unwrap(),
                &open.state,
                &open.path,
                &open.crypto,
                &open.replace,
            )?;
            crate::commands::crypto::unlock_encryption_impl(
                open.state.0.lock()?.as_ref().unwrap(),
                &open.crypto,
                "pass1234",
            )
        })?;
        assert_eq!(open.adopt(&engine), None);
        Ok(())
    });
    assert!(result.is_err());
    assert_eq!(engine.cache().unwrap().len(), 0);
    assert_eq!(open.save(&engine), None);
    assert!(open.files().is_empty());
    open.end();
}

#[cfg(unix)]
#[test]
fn 닫으면_남기고_비우며_저장_실패는_닫기를_막지_않는다() {
    for (tag, blocked) in [("close", false), ("close-blocked", true)] {
        let open = Open::new(tag);
        open.encrypt();
        let engine = SpellEngine::default();
        assert_eq!(open.adopt(&engine), None);
        open.check(&engine);
        if blocked {
            std::fs::write(&open.places.cache, "").unwrap();
        }
        let places = Places { tool: open.places.tool.clone(), cache: open.places.cache.clone() };
        let warning =
            close_with_spellcheck(&engine, &open.state, &open.path, &open.crypto, &open.replace, Ok(places)).unwrap();
        assert_eq!(warning.is_some(), blocked);
        assert!(open.state.0.lock().unwrap().is_none());
        assert_eq!(engine.cache().unwrap().len(), 0);
        assert_eq!(open.files().len(), usize::from(!blocked));
        open.end();
    }
}

#[cfg(unix)]
#[test]
fn 형식_번호가_다른_저장본은_읽지_않는다() {
    let open = Open::saved("format");
    let file = open.files()[0].clone();
    let key = crate::state::current_crypto_key(&open.crypto).unwrap().unwrap();
    let text = crate::crypto::decrypt(&std::fs::read_to_string(&file).unwrap(), &key).unwrap();
    let other = text.replacen("\"format\":1", "\"format\":999", 1);
    assert_ne!(text, other);
    std::fs::write(&file, crate::crypto::encrypt(&other, &key).unwrap()).unwrap();
    assert!(open.pending_after_restart());
    open.end();
}
