//! 끊으면 안 되는 작업(암호화 켜기·끄기·비밀번호 변경·정리, 파일을 열 때의 잠금 해제·마이그레이션·백업) 중에는 앱 창이 닫히지 않게 한다.
//! 그 작업들은 메인 스레드 밖에서 돌기 때문에, 막지 않으면 도는 사이에 창이 닫힌다.

use std::sync::atomic::{AtomicUsize, Ordering};

static BUSY: AtomicUsize = AtomicUsize::new(0);

/// 살아 있는 동안 앱 창 닫기를 막는다. 오류·패닉으로 나가도 풀린다.
#[must_use]
pub struct CloseGuard(());

impl CloseGuard {
    pub fn hold() -> Self {
        BUSY.fetch_add(1, Ordering::SeqCst);
        CloseGuard(())
    }
}

impl Drop for CloseGuard {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

pub fn is_busy() -> bool {
    BUSY.load(Ordering::SeqCst) > 0
}

/// 매뉴얼 창은 막지 않는다.
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        if window.label() == "main" && is_busy() {
            api.prevent_close();
        }
    }
}


/// 맥 기본 메뉴의 "종료"는 `terminate:`를 바로 불러 `CloseRequested`가 오지 않는다. 그 항목을
/// 우리 항목으로 바꿔 작업 중에는 무시한다. Dock의 "종료"와 로그아웃은 막지 못한다.
#[cfg(target_os = "macos")]
pub fn install_quit_menu(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem, MenuItemKind};
    const QUIT: &str = "guarded-quit";

    let handle = app.handle();
    let menu = Menu::default(handle)?;
    if let Some(MenuItemKind::Submenu(first)) = menu.items()?.into_iter().next() {
        // 첫 메뉴의 마지막 항목이 종료다.
        let count = first.items()?.len();
        first.remove_at(count.saturating_sub(1))?;
        let text = format!("Quit {}", app.package_info().name);
        first.append(&MenuItem::with_id(handle, QUIT, text, true, Some("CmdOrCtrl+Q"))?)?;
    }
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        if event.id() == QUIT && !is_busy() {
            app.exit(0);
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 겹쳐_잡아도_모두_놓아야_풀린다() {
        let first = CloseGuard::hold();
        let second = CloseGuard::hold();
        drop(first);
        assert!(is_busy());
        drop(second);
        assert!(!is_busy());
    }
}
