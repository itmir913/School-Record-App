import {defineStore} from 'pinia'
import {invoke} from '@tauri-apps/api/core'

/**
 * 파일 쓰기의 유일한 통로. 내보내기·체크리스트·예시 양식이 모두 여기를 지난다.
 *
 * **상태를 들고 있지 않는다.** 예전에는 loading·error를 두었는데 읽는 곳이 하나도 없었다
 * (일곱 호출부가 전부 자기 ref에 담아 화면에 띄운다). 아무도 안 보는 상태를 두면 어느
 * 것이 화면에 뜨는 값인지 다음 사람이 헷갈린다.
 *
 * 실패는 그대로 던진다. 기존 파일이 있으면 Rust가 거절하므로(#55) 그 메시지가
 * 호출부의 배너로 올라간다.
 */
export const useFileStore = defineStore('file', () => {
    function writeBytesFile(path, data) {
        return invoke('write_bytes_file', {path, data})
    }

    return {writeBytesFile}
})
