/**
 * 창틀 — 운영체제의 제목 표시줄을 앱이 대신 그리는가.
 *
 * Windows는 제목 표시줄을 걷고(`decorations: false`) 최소화·최대화·닫기를 직접 그린다.
 * macOS는 걷지 않는다(`tauri.macos.conf.json`의 `titleBarStyle: "Overlay"`) — 신호등은
 * 운영체제에 맡기고 그 자리만 비운다. 전체 화면·보조 키 누름 같은 동작을 흉내 내면
 * 어딘가 반드시 어긋나기 때문이다.
 *
 * **판정은 "맥인가"가 아니라 "운영체제가 제목 표시줄을 그리는가"다.** 창의
 * `isDecorated()`에 묻는다. 설정과 판정이 같은 값에서 나오므로 갈라질 수 없다.
 * (sheetsift `useWindowFrame`과 같은 판정이다.)
 *
 * 판정하는 곳은 이 파일 하나다.
 */
import {computed, ref} from 'vue'
import {getCurrentWindow} from '@tauri-apps/api/window'
import {invoke} from '../stores/ipc.js'

const isDesktop = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

/**
 * null = 아직 모른다. isDecorated()가 비동기라 첫 그리기에는 답이 없다. 거짓으로
 * 시작하면 맥에서 우리 단추가 한 프레임 깜빡이고, 참으로 시작하면 Windows에서 빈
 * 자리가 깜빡인다. 모르는 동안에는 어느 쪽도 그리지 않는다.
 */
const nativeBar = ref(null)
/** 창 장식 여부를 묻지 못했을 때의 오류. 제목 표시줄이 배너로 알린다(조용히 넘기지 않는다). */
export const frameError = ref('')
let asked = false
/** 전체 화면에서는 운영체제가 신호등을 감춘다. */
const fullscreen = ref(false)

function watchFullscreen() {
    const check = async () => { fullscreen.value = await getCurrentWindow().isFullscreen() }
    // 전체 화면 전환은 창 크기 변화로 안다.
    getCurrentWindow().onResized(() => check().catch(failed)).then(check).catch(failed)
}

// 확인하지 못하면 자리를 비운 채 둔다(신호등과 겹치지 않는다).
function failed(e) {
    console.error('전체 화면 여부를 확인하지 못했습니다:', e)
}

function ask() {
    if (asked || !isDesktop) return
    asked = true
    getCurrentWindow().isDecorated()
        .then((yes) => {
            nativeBar.value = yes
            if (yes) watchFullscreen()
        })
        .catch((e) => {
            // 묻지 못하면 단추를 그리지 않는 쪽으로 둔다. 그리면 맥에서 신호등과 겹친다.
            // 그래도 창을 닫을 길은 운영체제(Alt+F4, 작업 표시줄)에 남는다.
            console.error('창 장식 여부를 확인하지 못했습니다:', e)
            frameError.value = `창 단추를 표시할지 확인하지 못했습니다(닫기는 Alt+F4): ${e}`
            nativeBar.value = true
        })
}

/** 우리 창 단추(최소화·최대화·닫기)를 그리는가. */
export const showsWindowButtons = computed(() => isDesktop && nativeBar.value === false)

/** 머리 왼쪽에 운영체제 신호등 자리를 비우는가. showsWindowButtons와 배타다. */
export const reservesTrafficLights = computed(() => isDesktop && nativeBar.value === true && !fullscreen.value)

/**
 * 신호등을 제목 줄의 세로 가운데에 놓고, 비울 폭을 그 줄에 적는다. 좌표는 Rust가 OS의 단추
 * 크기에서 계산한다. macOS가 아니면 0이 와서 아무것도 바꾸지 않는다.
 */
export async function alignTrafficLights(bar) {
    const width = await invoke('center_window_buttons', {barHeight: bar.offsetHeight})
    if (width > 0) bar.style.setProperty('--titlebar-lights-w', `${width}px`)
}

export function useWindowFrame() {
    ask()
    return {showsWindowButtons, reservesTrafficLights, frameError}
}

function win() {
    return getCurrentWindow()
}

// 창 조작은 실패하면 던진다. 알림은 부르는 곳(제목 표시줄 → 작업 화면 배너)이 맡는다.
export function minimizeWindow() {
    return win().minimize()
}

export function toggleMaximizeWindow() {
    return win().toggleMaximize()
}

export function closeWindow() {
    return win().close()
}

/**
 * 제목 표시줄(끌기 영역)을 두 번 눌러 최대화를 전환한다. header의 dblclick에 묶는다. tauri가 해 주지 않는다 —
 * `data-tauri-drag-region`의 두 번 누름 동작은 문서에 약속돼 있지 않다.
 */
export function onTitleBarDoubleClick(ev) {
    // 단추를 빠르게 두 번 누른 것은 최대화가 아니다. 끌기 영역(빈 자리·글자)에서만.
    if (ev.target instanceof Element && ev.target.closest('button,select')) return
    if (!showsWindowButtons.value && !reservesTrafficLights.value) return
    return toggleMaximizeWindow()
}
