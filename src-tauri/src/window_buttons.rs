//! macOS 신호등을 앱 제목 줄의 세로 가운데에 놓는다.
//!
//! 크기·간격은 OS가 그린 단추에서 읽고, 제목 줄 높이는 화면이 잰 값을 받는다. macOS 버전마다
//! 단추 크기와 간격이 달라 여기에 좌표를 적어 두지 않는다.
//! AppKit은 창 크기 변경·전체 화면 복귀 때 단추를 제자리로 되돌리므로 그때마다 다시 놓는다.

use std::sync::Mutex;

/// 화면이 마지막으로 알려 준 제목 줄 높이. 창 사건에서 다시 놓을 때 쓴다.
#[derive(Default)]
pub struct BarHeight(Mutex<Option<f64>>);

/// 신호등을 옮기고, 그 오른쪽 끝(왼쪽 여백만큼의 틈 포함)을 돌려준다. 화면은 그만큼 자리를 비운다.
/// macOS가 아니면 아무것도 하지 않고 0.
/// AppKit을 만지므로 `async`로 바꾸지 말 것 — 동기 명령은 메인 스레드에서 돈다.
#[tauri::command]
pub fn center_window_buttons(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, BarHeight>,
    bar_height: f64,
) -> Result<f64, String> {
    *state.0.lock().map_err(|e| e.to_string())? = Some(bar_height);
    #[cfg(target_os = "macos")]
    {
        mac::center(&window.as_ref().window(), bar_height)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        Ok(0.0)
    }
}

/// 제목 줄을 앱이 그리는 창. 매뉴얼 창은 OS 제목 표시줄을 그대로 쓰므로 건드리지 않는다.
#[cfg(target_os = "macos")]
const APP_WINDOW: &str = "main";

/// 창 크기가 바뀐 뒤 다시 놓는다.
pub fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    #[cfg(target_os = "macos")]
    if window.label() == APP_WINDOW
        && matches!(
            event,
            tauri::WindowEvent::Resized(_) | tauri::WindowEvent::ThemeChanged(_)
        )
    {
        use tauri::Manager;
        let height = window.state::<BarHeight>().0.lock().ok().and_then(|h| *h);
        if let Some(height) = height {
            // 사건 처리기는 오류를 돌려줄 곳이 없다. 남는 증상은 단추가 기본 위치로 가는 것뿐이다.
            if let Err(e) = mac::center(window, height) {
                eprintln!("창 단추 위치를 맞추지 못했습니다: {e}");
            }
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, event);
}

#[cfg(target_os = "macos")]
mod mac {
    use objc2_app_kit::{NSView, NSWindow, NSWindowButton, NSWindowStyleMask};

    pub fn center(window: &tauri::Window, bar_height: f64) -> Result<f64, String> {
        let ptr = window.ns_window().map_err(|e| e.to_string())?;
        // SAFETY: tauri가 준 살아 있는 창의 NSWindow이고, 메인 스레드에서만 부른다.
        let ns: &NSWindow = unsafe { ptr.cast::<NSWindow>().as_ref() }.ok_or("창이 없습니다")?;
        let button = |kind| {
            ns.standardWindowButton(kind)
                .ok_or_else(|| "창 단추가 없습니다".to_string())
        };
        let buttons = [
            button(NSWindowButton::CloseButton)?,
            button(NSWindowButton::MiniaturizeButton)?,
            button(NSWindowButton::ZoomButton)?,
        ];
        let close = NSView::frame(&buttons[0]);
        let spacing = NSView::frame(&buttons[1]).origin.x - close.origin.x;
        // 위 여백 = (줄 높이 - 단추 높이) / 2. 왼쪽 여백도 같게 둔다.
        let margin = (bar_height - close.size.height) / 2.0;
        // 초록 단추의 오른쪽 끝. 그 뒤의 간격은 화면이 정한다.
        let right = margin + spacing * 2.0 + close.size.width;

        // 전체 화면에서는 단추가 OS의 별도 창에 있다.
        if ns.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return Ok(right);
        }

        // SAFETY: 창 단추의 상위 뷰는 창이 살아 있는 동안 함께 살아 있다.
        let container = unsafe { buttons[0].superview().and_then(|v| v.superview()) }
            .ok_or("창 단추를 담은 뷰가 없습니다")?;
        // 상자 높이를 키우면 상자 안 높이(origin.y)가 그대로인 단추가 그만큼 내려온다.
        let mut rect = NSView::frame(&container);
        rect.size.height = close.size.height + margin + close.origin.y;
        rect.origin.y = ns.frame().size.height - rect.size.height;
        container.setFrame(rect);

        for (i, b) in buttons.iter().enumerate() {
            let mut origin = NSView::frame(b).origin;
            origin.x = margin + i as f64 * spacing;
            b.setFrameOrigin(origin);
        }
        Ok(right)
    }
}
