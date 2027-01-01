//! 자동 업데이트(#80). `tauri-plugin-updater` 공식 문서의 Rust 사용법을 그대로 따른다.
//!
//! 1. [`fetch_app_update`] — 업데이터로 새 버전을 확인하고, 찾은 `Update`를 [`PendingUpdate`]에 둔다.
//! 2. [`install_app_update`] — 둔 `Update`를 꺼내 내려받고(진행률은 `Channel`로 보낸다) 설치한 뒤 재시작한다.
//!    설치 파일은 앱 전용 폴더에 풀고, 다음에 켤 때 지운다([`install_dir`]).
//!
//! 서명 검증(minisign)·HTTPS 강제·버전 비교·서명에 묶인 버전 확인(`requireSignedVersion`)은
//! 플러그인이 한다. 여기서는 그것을 끄거나 우회하는 옵션을 쓰지 않는다. 더하는 것은
//! 주소를 돌려 다시 시도하는 것 하나다(아래 「TLS를 삼키는 주소」).
//!
//! **설치형만 자동으로 설치한다.** 설치형은 Windows의 NSIS 설치본과 macOS의 `.app` 묶음이다. 무설치(포터블) exe에서 업데이터를 돌리면 새 NSIS 설치
//! 파일이 실행되어 기존 exe는 그대로 남고 설치형이 따로 하나 더 깔린다. 판정이 확실하지
//! 않으면 업데이터를 쓰지 않고, 화면은 지금처럼 GitHub 조회로 알림만 한다.
//!
//! Windows의 판정은 `bundle_type()`이 `Nsis`인지 하나로 한다. 빌드 때 번들러가 exe에 박은 값이라
//! 무설치(`--no-bundle`) exe에는 없다. 설치된 exe를 다른 곳에 복사해도 값이 남아 설치형으로
//! 보지만, 그렇게 쓸 이유가 없으므로 따로 가려내지 않는다(소유자 결정).
//!
//! 두 명령 모두 판정을 스스로 확인한다. 화면이 단추를 숨기는 것만으로는 막지 않는다.
//!
//! ## TLS를 삼키는 주소
//!
//! GitHub의 자산 호스트(`release-assets.githubusercontent.com`)는 주소를 여럿 물고 있고,
//! 어떤 망에서는 그중 하나가 **TCP는 받아 주고 TLS를 삼킨다**(같은 저자의 다른 앱에서
//! 2026-11-23 실측). reqwest(hyper-util)는 TCP가 붙는 순간 그 주소로 확정하므로, 뒤에서
//! TLS가 매달려도 남은 주소로 넘어가지 않는다 — 확인은 시간 제한을 다 쓰고 실패하고,
//! 사용자는 멀쩡한 망에서 "인터넷을 확인하라"는 말을 본다.
//!
//! 그래서 해석한 주소의 차례를 **시도마다 한 칸씩 돌리고**([`RotatingResolver`]),
//! 붙는 데서 막힌 실패만([`retryable`]) [`CONNECT_ATTEMPTS`]번까지 다시 시도한다.
//! 답이 온 뒤의 실패(404, 서명 불일치)는 주소를 바꿔도 같으므로 다시 시도하지 않는다.

use crate::install_dir;
use serde::Serialize;
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tauri::utils::config::BundleType;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

/// 확인 요청의 총 시간. 학교 망의 응답 없는 프록시 때문에 필수다(GitHub 조회와 같은 값).
const CHECK_TIMEOUT: Duration = Duration::from_secs(10);

/// 붙는 데(TCP+TLS)까지의 상한. 총 시간과 따로 둬야 삼키는 주소 하나에 총 시간을 다 쓰지 않는다.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// 붙는 데서 막혔을 때 주소를 바꿔 시도하는 횟수. GitHub 자산 호스트가 주소를 넷 물고
/// 있어 넷이다 — 넷이면 모든 주소가 한 번씩 맨 앞에 선다.
const CONNECT_ATTEMPTS: usize = 4;

const NOT_INSTALLED: &str = "설치형이 아니라 자동 설치를 할 수 없습니다. GitHub에서 다운로드해 주세요.";

/// 확인에서 찾은 업데이트와, 그 업데이트의 클라이언트가 읽는 주소 차례(offset).
/// 설치는 이것만 설치한다 — 사용자가 화면에서 본 버전과 설치되는 버전이 어긋나지 않게
/// 확인을 다시 하지 않는다. `Update`는 확인 때 지은 클라이언트 설정(해석기 포함)으로
/// 다운로드하므로, 다운로드를 다시 시도할 때는 함께 둔 offset만 올린다.
#[derive(Default)]
pub struct PendingUpdate(pub Mutex<Option<(Update, Arc<AtomicUsize>)>>);

/// 판정의 순수한 부분. 입력을 받아 묶음 종류별로 테스트한다.
pub fn is_installed_build(bundle: Option<BundleType>) -> bool {
    matches!(bundle, Some(BundleType::Nsis))
}

fn detect_installed() -> bool {
    if debug_switch::force_installed() {
        return true;
    }
    is_installed_build(tauri::utils::platform::bundle_type()) || is_mac_app_bundle()
}

/// macOS의 `bundle_type()`은 묶지 않은 실행 파일에도 `App`을 주므로, 실행 경로가 `.app` 안인지 본다.
fn is_mac_app_bundle() -> bool {
    cfg!(target_os = "macos")
        && !tauri::is_dev()
        && std::env::current_exe().is_ok_and(|exe| is_in_app_bundle(&exe))
}

/// `…/이름.app/Contents/MacOS/실행파일` 모양인가.
pub fn is_in_app_bundle(exe: &std::path::Path) -> bool {
    let mut up = exe.ancestors().skip(1);
    let macos = up.next().and_then(|p| p.file_name()).is_some_and(|n| n == "MacOS");
    let contents = up.next().and_then(|p| p.file_name()).is_some_and(|n| n == "Contents");
    let app = up.next().and_then(|p| p.extension()).is_some_and(|e| e == "app");
    macos && contents && app
}

/// 주소를 왼쪽으로 `offset` 칸 돌린다. 주소를 버리지 않으므로 차례가 틀려도 잃는 것은 없다.
pub fn rotate(mut addrs: Vec<SocketAddr>, offset: usize) -> Vec<SocketAddr> {
    if !addrs.is_empty() {
        let by = offset % addrs.len();
        addrs.rotate_left(by);
    }
    addrs
}

/// 해석한 주소를 `offset` 칸 돌려 내놓는 해석기.
///
/// `offset`은 공유 값이라 **요청을 낼 때마다 그 순간의 값**을 읽는다. 다운로드는 확인 때
/// 지은 `Update`가 같은 클라이언트 설정을 그대로 쓰므로, 다시 시도할 때 이 값만 올리면
/// 새 차례로 붙는다.
struct RotatingResolver {
    offset: Arc<AtomicUsize>,
}

impl reqwest::dns::Resolve for RotatingResolver {
    fn resolve(&self, name: reqwest::dns::Name) -> reqwest::dns::Resolving {
        let offset = self.offset.load(Ordering::Relaxed);
        let host = name.as_str().to_string();
        Box::pin(async move {
            // 시스템 해석은 막는 호출이라 async 실행기 밖에서 한다.
            let addrs = tauri::async_runtime::spawn_blocking(move || {
                (host.as_str(), 0u16).to_socket_addrs().map(|it| it.collect::<Vec<_>>())
            })
            .await
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)??;
            Ok(Box::new(rotate(addrs, offset).into_iter()) as reqwest::dns::Addrs)
        })
    }
}

/// 주소를 바꿔 다시 시도할 만한 실패인가: 붙는 데서 막혔거나, **붙는 상한 안에서** 끝난
/// 시간 초과. 뒤의 조건이 있어야 느린 망에서 본문을 받다 끊긴 다운로드를 처음부터 다시 받지 않는다.
fn retryable(e: &tauri_plugin_updater::Error, elapsed: Duration) -> bool {
    match e {
        tauri_plugin_updater::Error::Reqwest(e) => {
            e.is_connect() || (e.is_timeout() && elapsed <= CONNECT_TIMEOUT * 2)
        }
        _ => false,
    }
}

fn build_updater(app: &AppHandle, offset: Arc<AtomicUsize>) -> Result<Updater, String> {
    let mut builder = app.updater_builder();
    if let Some(url) = debug_switch::endpoint() {
        builder = builder
            .endpoints(vec![url])
            .map_err(|e| format!("업데이트 주소가 잘못됐습니다: {e}"))?;
    }
    builder
        .timeout(CHECK_TIMEOUT)
        .configure_client(move |client| {
            client
                .connect_timeout(CONNECT_TIMEOUT)
                .dns_resolver(Arc::new(RotatingResolver { offset: offset.clone() }))
        })
        .build()
        .map_err(|e| format!("업데이트를 준비하지 못했습니다: {e}"))
}

/// 화면이 업데이터를 쓸지(설치형) GitHub 조회로 알림만 할지(그 밖) 정한다.
#[tauri::command]
pub fn can_auto_update() -> bool {
    detect_installed()
}

#[derive(Serialize)]
pub struct UpdateMetadata {
    pub version: String,
    pub current_version: String,
}

/// 새 버전을 확인한다. 없으면 `None`. 찾은 업데이트는 설치할 때까지 보관한다.
#[tauri::command]
pub async fn fetch_app_update(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
) -> Result<Option<UpdateMetadata>, String> {
    if !detect_installed() {
        return Err(NOT_INSTALLED.into());
    }
    let offset = Arc::new(AtomicUsize::new(0));
    let updater = build_updater(&app, offset.clone())?;

    let mut attempt = 0;
    let update = loop {
        let started = Instant::now();
        match updater.check().await {
            Ok(update) => break update,
            Err(e) if attempt + 1 < CONNECT_ATTEMPTS && retryable(&e, started.elapsed()) => {
                attempt += 1;
                offset.store(attempt, Ordering::Relaxed);
            }
            Err(e) => return Err(format!("새 버전 정보를 받지 못했습니다: {e}")),
        }
    };

    let metadata = update.as_ref().map(|u| UpdateMetadata {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
    });
    *pending
        .0
        .lock()
        .map_err(|_| "업데이트 상태를 읽지 못했습니다.".to_string())? = update.map(|u| (u, offset));
    Ok(metadata)
}

/// 화면에 보내는 진행 상황. 공식 문서의 `DownloadEvent`와 같은 모양이다.
/// 다시 시도하면 `started`가 다시 온다 — 화면은 받은 양을 거기서 0으로 돌린다.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase", tag = "event", content = "data")]
pub enum DownloadEvent {
    #[serde(rename_all = "camelCase")]
    Started { content_length: Option<u64> },
    #[serde(rename_all = "camelCase")]
    Progress { chunk_length: usize },
    Finished,
}

/// [`fetch_app_update`]가 찾은 업데이트를 내려받아 설치하고 재시작한다.
///
/// 사용자 동의는 화면의 확인 대화상자에서 받는다 — 이 명령은 동의 뒤에만 불린다.
/// Windows에서는 설치 단계에서 NSIS 설치 파일이 실행되며 앱이 종료되고, 설치 파일이
/// 끝나면 새 버전을 띄운다. 그 밖의 플랫폼을 위해 문서대로 `restart()`를 부른다.
/// 종료에는 저장 가드가 돌지 않는다. 화면이 부르기 전에 맡긴 저장을 기다리고, 내려받고 설치하는 동안
/// 작업 화면의 입력과 이동을 막아(updateStore의 `installing`) 종료로 잃는 것이 없게 한다(#133 E1).
#[tauri::command]
pub async fn install_app_update(
    app: AppHandle,
    pending: State<'_, PendingUpdate>,
    on_event: Channel<DownloadEvent>,
) -> Result<(), String> {
    if !detect_installed() {
        return Err(NOT_INSTALLED.into());
    }
    let (mut update, offset) = pending
        .0
        .lock()
        .map_err(|_| "업데이트 상태를 읽지 못했습니다.".to_string())?
        .take()
        .ok_or_else(|| "설치할 업데이트가 없습니다. 다시 확인해 주세요.".to_string())?;
    // 확인 때 건 총 시간 제한은 요청 전체에 걸리므로 그대로 두면 느린 망에서 다운로드가 끊긴다.
    // 다운로드는 진행률이 보이고 사용자가 기다리기로 한 작업이라 총 시간은 풀고, 붙는 상한
    // (CONNECT_TIMEOUT, 클라이언트 설정에 남는다)만 둔다.
    update.timeout = None;
    // 확인이 붙은 차례부터 시작한다. 그 주소는 방금 붙었다.
    let first = offset.load(Ordering::Relaxed);

    // 진행 상황 전송 실패(화면이 닫힘 등)는 설치를 막지 않는다. 표시용이라 버린다.
    let mut attempt = 0;
    let bytes = loop {
        offset.store(first + attempt, Ordering::Relaxed);
        let started = Instant::now();
        let mut announced = false;
        let result = update
            .download(
                |chunk_length, content_length| {
                    if !announced {
                        let _ = on_event.send(DownloadEvent::Started { content_length });
                        announced = true;
                    }
                    let _ = on_event.send(DownloadEvent::Progress { chunk_length });
                },
                || {
                    let _ = on_event.send(DownloadEvent::Finished);
                },
            )
            .await;
        match result {
            Ok(bytes) => break bytes,
            Err(e) if attempt + 1 < CONNECT_ATTEMPTS && retryable(&e, started.elapsed()) => attempt += 1,
            Err(e) => return Err(format!("업데이트를 내려받지 못했습니다: {e}")),
        }
    };

    let install = || update.install(&bytes).map_err(|e| e.to_string());
    // 설치 파일이 임시 폴더에 남는 것은 Windows뿐이다(install_dir).
    let installed = if cfg!(windows) {
        let local_data = app
            .path()
            .app_local_data_dir()
            .map_err(|e| format!("업데이트를 설치하지 못했습니다: {e}"))?;
        install_dir::install_in_private_dir(&local_data, tempfile::env::override_temp_dir, install)
    } else {
        install()
    };
    installed.map_err(|e| install_error_message(&e, cfg!(target_os = "macos")))?;

    app.restart();
}

/// 설치 실패 문구. macOS에서 dmg 안이나 격리된 임시 위치에서 실행하면 앱 자리에 쓸 수 없어
/// `os error 30`(읽기 전용)이 난다. 무엇을 해야 하는지 덧붙인다.
pub fn install_error_message(cause: &str, macos: bool) -> String {
    let guide = if macos && cause.contains("os error 30") {
        " 앱을 응용 프로그램(Applications) 폴더로 이동한 뒤 다시 실행해 주세요."
    } else {
        ""
    };
    format!("업데이트를 설치하지 못했습니다: {cause}{guide}")
}

/// **디버그 빌드 전용** 업데이터 시험 스위치. 배포 빌드(`debug_assertions` 꺼짐)에서는 언제나
/// 꺼져 있고 환경변수를 읽지도 않는다.
///
/// - `SRA_UPDATER_FORCE_INSTALLED=1` — 설치형으로 친다. dev는 설치형이 아니라 업데이터를 거부한다.
/// - `SRA_UPDATER_ENDPOINT=<https 주소>` — 업데이트 정보를 받을 주소. 기본 주소는 GitHub의
///   "latest" 릴리스만 보므로, 프리릴리스로 올린 시험판의 latest.json을 가리킬 때 쓴다.
///
/// 두 스위치를 켜고 설치를 누르면 **실제로 설치 파일이 이 PC에 설치된다.** 서명 검증·HTTPS는
/// 그대로 걸린다 — 시험하는 것이 그 경로다.
mod debug_switch {
    #[cfg(debug_assertions)]
    pub fn force_installed() -> bool {
        std::env::var("SRA_UPDATER_FORCE_INSTALLED").as_deref() == Ok("1")
    }

    #[cfg(not(debug_assertions))]
    pub fn force_installed() -> bool {
        false
    }

    #[cfg(debug_assertions)]
    pub fn endpoint() -> Option<reqwest::Url> {
        std::env::var("SRA_UPDATER_ENDPOINT").ok()?.parse().ok()
    }

    #[cfg(not(debug_assertions))]
    pub fn endpoint() -> Option<reqwest::Url> {
        None
    }
}
