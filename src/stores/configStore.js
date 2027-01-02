import { defineStore } from 'pinia'
import { invoke } from './ipc.js'
import { computed, reactive, ref } from 'vue'
import { useProjectStore } from './project'
import { useRecentStore } from './recentStore'

const RECORD_CELL_SIZE_KEY = 'record_section_cell_text_size'
const THEME_MODE_KEY = 'theme_mode'

/* 테마만 브라우저에도 둔다. 정본은 파일(DB)이지만, 홈 화면에는 아직 연 파일이 없어
   DB를 읽을 수도 쓸 수도 없다. 그래서 마지막으로 쓰던 값을 여기 적어 두고 시작 화면에
   입혀 둔다 — 파일을 열면 그 파일의 값이 덮는다(DB > 브라우저).
   WebView의 저장소는 비활성화되거나 예외를 던질 수 있으므로 읽기·쓰기를 모두 감싼다. */
const THEME_STORAGE_KEY = 'school-record-app:theme_mode'

function readStoredTheme() {
    try {
        const v = localStorage.getItem(THEME_STORAGE_KEY)
        return v === 'light' || v === 'dark' ? v : null
    } catch {
        return null
    }
}

function writeStoredTheme(mode) {
    try {
        localStorage.setItem(THEME_STORAGE_KEY, mode)
    } catch {
        // 저장소를 못 쓰는 환경이면 이번 실행에만 적용된다. 테마는 보조 저장이라
        // 여기서 실패해도 사용자에게 알릴 일은 아니다(정본은 DB다).
    }
}
const EXPORT_C_SEPARATOR_KEY = 'export_c_separator'
const SEPARATOR_MAP = { space: ' ', newline: '\n', double_newline: '\n\n' }
const DEFAULT_SEPARATOR_KEY = 'space'
const DEFAULT_CELL_SIZE = 14

// RecordSection 툴바 토글 → APP_CONFIGS 키 매핑
const RECORD_TOOLBAR_CONFIG_KEYS = {
    freezeColumns: 'record_freeze_columns',
    smartScroll: 'record_smart_scroll',
    compactCell: 'record_compact_cell',
    highlightEmpty: 'record_highlight_empty',
    showPreview: 'record_show_preview',
    collapsePersonalInfo: 'record_collapse_personal_info',
    synonymLive: 'record_synonym_live',
}

// 실시간 유의어 검사에서 끈 그룹의 id. 값은 정수 id의 JSON 배열.
const SYNONYM_LIVE_DISABLED_KEY = 'record_synonym_live_disabled_groups'

const RECORD_TOOLBAR_DEFAULTS = {
    freezeColumns: true,
    smartScroll: true,
    compactCell: false,
    highlightEmpty: false,
    showPreview: false,
    collapsePersonalInfo: false,
    synonymLive: true,
}

const PREFERENCE_KEYS = [
    RECORD_CELL_SIZE_KEY,
    THEME_MODE_KEY,
    EXPORT_C_SEPARATOR_KEY,
    SYNONYM_LIVE_DISABLED_KEY,
    ...Object.values(RECORD_TOOLBAR_CONFIG_KEYS),
]

export const useConfigStore = defineStore('config', () => {
    const recordCellFontSize = ref(DEFAULT_CELL_SIZE)
    const encryptionEnabled = ref(false)
    const encryptionUnlocked = ref(false)
    // 암호화 직후 파일 정리(VACUUM)가 끝나지 않은 상태. 파일에 이전 데이터의
    // 흔적이 남아 있을 수 있다는 뜻이라 설정 화면에서 경고와 재시도를 제공한다.
    const purgePending = ref(false)
    // 시작 테마는 브라우저에 적어 둔 마지막 값이다. 파일을 열면 DB 값이 덮는다.
    const theme = ref(readStoredTheme() ?? 'dark')
    const exportCSeparatorKey = ref(DEFAULT_SEPARATOR_KEY)
    const recordToolbar = reactive({ ...RECORD_TOOLBAR_DEFAULTS })
    const preferencesError = ref('')
    // 실시간 유의어 검사에서 끈 그룹 id. 교체로만 바꾼다(제자리 변경은 반응하지 않는다).
    const synonymLiveDisabledGroups = ref(new Set())

    async function loadAll() {
        // 환경설정 로드 실패가 암호화 상태 조회를 막지 않도록 분리한다.
        // 실패는 preferencesError로 남겨 화면에서 알린다(무음 실패 금지).
        try {
            await loadPreferences()
        } catch (e) {
            preferencesError.value = `저장된 설정을 불러오지 못해 기본값으로 시작합니다: ${e}`
        }
        await refreshEncryptionStatus()
    }

    async function loadPreferences() {
        preferencesError.value = ''
        // 파일을 바꿔 열 때 읽기가 실패해도 이전 파일의 값이 남지 않게, 읽기 전에 기본값으로 되돌린다.
        synonymLiveDisabledGroups.value = new Set()
        Object.assign(recordToolbar, RECORD_TOOLBAR_DEFAULTS)
        recordCellFontSize.value = DEFAULT_CELL_SIZE
        exportCSeparatorKey.value = DEFAULT_SEPARATOR_KEY
        const stored = await invoke('get_configs', { keys: PREFERENCE_KEYS })

        const val = stored[RECORD_CELL_SIZE_KEY]
        if (val !== undefined) {
            const parsed = parseInt(val, 10)
            if (!isNaN(parsed)) recordCellFontSize.value = parsed
        }

        // DB가 정본이다. 파일에 값이 있으면 브라우저에 적어 둔 값을 덮고, 그 값을
        // 브라우저에도 다시 적어 둔다 — 다음에 앱을 켤 때 이 파일의 테마로 시작한다.
        const themeVal = stored[THEME_MODE_KEY]
        if (themeVal === 'light' || themeVal === 'dark') {
            theme.value = themeVal
            writeStoredTheme(themeVal)
        }
        applyThemeToDom(theme.value)

        const sepVal = stored[EXPORT_C_SEPARATOR_KEY]
        if (sepVal && sepVal in SEPARATOR_MAP) {
            exportCSeparatorKey.value = sepVal
        }

        for (const [name, configKey] of Object.entries(RECORD_TOOLBAR_CONFIG_KEYS)) {
            const raw = stored[configKey]
            // 저장된 적 없거나 알 수 없는 값이면 기본값 유지
            if (raw === '1') recordToolbar[name] = true
            else if (raw === '0') recordToolbar[name] = false
            else recordToolbar[name] = RECORD_TOOLBAR_DEFAULTS[name]
        }

        const disabledRaw = stored[SYNONYM_LIVE_DISABLED_KEY]
        if (disabledRaw != null) {
            const parsed = parseDisabledGroups(disabledRaw)
            if (parsed) {
                synonymLiveDisabledGroups.value = parsed
            } else {
                preferencesError.value =
                    '실시간 유의어 검사의 꺼 둔 그룹 설정을 읽지 못해 모든 그룹을 켠 상태로 시작합니다.'
            }
        }
    }

    function sameSet(a, b) {
        return a.size === b.size && [...a].every(x => b.has(x))
    }

    // 정수 id의 JSON 배열만 받는다. 깨졌거나 모양이 다르면 null(호출부가 안내한다).
    function parseDisabledGroups(raw) {
        try {
            const arr = JSON.parse(raw)
            if (!Array.isArray(arr) || !arr.every(Number.isInteger)) return null
            return new Set(arr)
        } catch {
            return null
        }
    }

    // 끈 그룹 저장. 낙관적으로 반영하고, 실패하면 되돌린 뒤 다시 던진다.
    async function setSynonymLiveDisabledGroups(ids) {
        const next = new Set(ids)
        const prev = synonymLiveDisabledGroups.value
        synonymLiveDisabledGroups.value = next
        try {
            await invoke('set_config', {
                key: SYNONYM_LIVE_DISABLED_KEY,
                value: JSON.stringify([...next]),
            })
        } catch (e) {
            // 그 사이 더 나중 호출이 값을 바꿨다면 그 값을 지우지 않는다.
            if (sameSet(synonymLiveDisabledGroups.value, next)) synonymLiveDisabledGroups.value = prev
            throw e
        }
    }

    // 툴바 토글 저장. 실패 시 이전 값으로 되돌리고 예외를 다시 던진다(무음 실패 금지).
    async function setRecordToolbarOption(name, value) {
        const configKey = RECORD_TOOLBAR_CONFIG_KEYS[name]
        if (!configKey) throw new Error(`알 수 없는 기록 툴바 설정입니다: ${name}`)

        const next = Boolean(value)
        const prev = recordToolbar[name]
        if (prev === next) return
        recordToolbar[name] = next
        try {
            await invoke('set_config', { key: configKey, value: next ? '1' : '0' })
        } catch (e) {
            // 그 사이 더 나중 호출이 값을 바꿨다면 그 값을 지우지 않는다.
            if (recordToolbar[name] === next) recordToolbar[name] = prev
            throw e
        }
    }

    /* 저장해 둔 테마를 화면에 입힌다. ref만 세워 두면 파일을 열기 전까지(loadPreferences가
       돌기 전까지) DOM에 표식이 없어 라이트를 쓰던 사람도 다크로 보인다. theme-boot.js가
       첫 페인트 전에 같은 일을 하지만, 그쪽이 막힌 환경에서도 여기서 다시 맞춘다. */
    applyThemeToDom(theme.value)

    function applyThemeToDom(mode) {
        if (mode === 'light') {
            document.documentElement.dataset.theme = 'light'
        } else {
            delete document.documentElement.dataset.theme
        }
    }

    async function setTheme(mode) {
        // 저장이 실패하면 되돌린다. 예전에는 invoke 실패 시 theme만 바뀌고
        // DOM 적용은 건너뛰어, 버튼 상태와 실제 테마가 어긋난 채 남았다.
        const prev = theme.value
        theme.value = mode
        applyThemeToDom(mode)
        writeStoredTheme(mode)

        // 파일을 열기 전(홈)에는 쓸 DB가 없다. 브라우저에만 남기고 끝낸다 —
        // 파일을 열면 그 파일의 값이 이 값을 덮는다(DB > 브라우저).
        if (!useProjectStore().isOpen) return

        try {
            await invoke('set_config', { key: THEME_MODE_KEY, value: mode })
        } catch (e) {
            theme.value = prev
            applyThemeToDom(prev)
            writeStoredTheme(prev)
            throw e
        }
    }

    async function refreshEncryptionStatus() {
        const status = await invoke('get_encryption_status')
        encryptionEnabled.value = status.enabled
        encryptionUnlocked.value = status.unlocked
        purgePending.value = status.purge_pending
        // 최근 파일 목록의 잠금 표시를 지금 상태에 맞춘다(켜기·끄기 직후 다음 열기까지 어긋나지 않게).
        const project = useProjectStore()
        if (project.isOpen && project.filePath) useRecentStore().setLocked(project.filePath, status.enabled)
    }

    // 암호화 작업 뒤 상태를 다시 읽는다. 작업이 성공했든 실패했든 읽는다 — 커밋 뒤 마무리 단계에서 실패해도
    // DB는 이미 바뀌어 있어, 갱신하지 않으면 화면이 실제와 어긋난다.
    //
    // 상태 조회의 실패가 작업의 결과를 덮지 않게 한다. finally 안에서 던지면 이미 커밋된 비밀번호 변경이
    // 실패로 보여, 사용자는 옛 비밀번호가 아직 유효하다고 믿는다. 작업이 성공했으면 조회 실패를 경고 목록에
    // 더해 돌려주고, 작업도 실패했으면 원래 오류에 덧붙여 던진다(무음 실패 금지).
    async function withStatusRefresh(op) {
        let result
        let opError = null
        try {
            result = await op()
        } catch (e) {
            opError = e
        }
        let statusWarning = null
        try {
            await refreshEncryptionStatus()
        } catch (e) {
            statusWarning = '암호화 상태를 다시 읽지 못해 화면의 표시가 실제와 다를 수 있습니다. 파일을 닫았다가 다시 열어 주세요. ' + String(e)
        }
        if (opError !== null) {
            if (statusWarning === null) throw opError
            // 화면은 String(e)로 찍는다. Error로 감싸면 '오류: Error: …'가 되므로 문자열로 던진다(invoke 오류와 같은 꼴).
            throw (opError instanceof Error ? opError.message : String(opError)) + '\n' + statusWarning
        }
        const warnings = Array.isArray(result) ? [...result] : []
        if (statusWarning !== null) warnings.push(statusWarning)
        return warnings
    }

    // 암호화를 바꾸는 동안에는 라우터가 작업 화면을 떠나지 못하게 막는다.
    async function whileEncrypting(command) {
        const project = useProjectStore()
        project.encrypting = true
        try {
            return await withStatusRefresh(command)
        } finally {
            project.encrypting = false
        }
    }

    // 열 때의 자동 재시도가 실패한 뒤, 원인을 해결하고 직접 누르는 재시도.
    // 실패는 그대로 던져 화면이 알린다(무음 실패 금지). 경고 목록을 돌려준다.
    async function retryEncryptionPurge() {
        return whileEncrypting(() => invoke('retry_encryption_purge'))
    }

    async function setRecordCellFontSize(size) {
        const prev = recordCellFontSize.value
        recordCellFontSize.value = size
        try {
            await invoke('set_config', { key: RECORD_CELL_SIZE_KEY, value: String(size) })
        } catch (e) {
            recordCellFontSize.value = prev
            throw e
        }
    }

    const exportCSeparator = computed(() => SEPARATOR_MAP[exportCSeparatorKey.value] ?? ' ')

    async function setExportCSeparator(key) {
        if (!(key in SEPARATOR_MAP)) return
        // 저장 실패 시 되돌린다. 안 되돌리면 화면 값과 DB가 어긋난 채 남아,
        // 재시작하면 사용자가 고른 값이 사라진 것처럼 보인다.
        const prev = exportCSeparatorKey.value
        exportCSeparatorKey.value = key
        try {
            await invoke('set_config', { key: EXPORT_C_SEPARATOR_KEY, value: key })
        } catch (e) {
            exportCSeparatorKey.value = prev
            throw e
        }
    }

    async function unlockEncryption(password) {
        await invoke('unlock_encryption', { password })
        await refreshEncryptionStatus()
    }

    // 반환값은 커밋 뒤 마무리 단계의 경고 목록이다(빈 배열이면 전부 성공). 작업 자체는
    // 성공했으므로 경고는 예외가 아니라 값으로 돌려준다 — 예외로 던지면 화면이 실패로 보여
    // 사용자가 옛 비밀번호가 아직 유효하다고 믿게 된다.
    // 셋 모두 경고 목록을 돌려준다(withStatusRefresh). 커밋 뒤 마무리 단계(백업 삭제·VACUUM)에서 실패해도
    // DB는 이미 바뀌어 있다. 상태를 갱신하지 않으면 화면은 '비활성화됨'인데 다시 켜면 '이미 활성화
    // 되어 있습니다' 오류가 나서 사용자가 상황을 이해할 수 없다.
    async function enableEncryption(password) {
        return whileEncrypting(() => invoke('enable_encryption', { password }))
    }

    async function disableEncryption() {
        return whileEncrypting(() => invoke('disable_encryption'))
    }

    async function changeEncryptionPassword(oldPassword, newPassword) {
        return whileEncrypting(() => invoke('change_encryption_password', { oldPassword, newPassword }))
    }

    return {
        recordCellFontSize,
        encryptionEnabled,
        encryptionUnlocked,
        purgePending,
        theme,
        exportCSeparatorKey,
        exportCSeparator,
        recordToolbar,
        preferencesError,
        synonymLiveDisabledGroups,
        setSynonymLiveDisabledGroups,
        loadAll,
        loadPreferences,
        refreshEncryptionStatus,
        setRecordCellFontSize,
        setRecordToolbarOption,
        setTheme,
        setExportCSeparator,
        unlockEncryption,
        enableEncryption,
        disableEncryption,
        changeEncryptionPassword,
        retryEncryptionPurge,
    }
})
