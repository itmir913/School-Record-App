import {defineStore} from 'pinia'
import {ref} from 'vue'
import {invoke} from './ipc.js'

export const useRecordStore = defineStore('record', () => {
    const gridData = ref(null)
    const loading = ref(false)
    const error = ref('')
    // 화면을 떠나는 순간 실패한 저장을 알리는 자리. 컴포넌트의 배너는 언마운트와 함께
    // 사라지므로, 그 경로의 실패는 여기에 담아 워크스페이스가 대신 보여준다.
    const pendingSaveError = ref('')

    // 영역을 빠르게 바꾸면 이전 요청이 나중에 도착할 수 있다. 그때 옛 데이터로
    // gridData를 덮으면, 컴포넌트가 셀 내용은 새 영역 것으로 들고 있으면서
    // 학생·활동 목록만 옛 영역 것이 되어 다른 학생의 칸에 남의 기록이 보인다.
    let gridRequestSeq = 0

    // 기록 화면을 떠날 때 시작한 저장. 언마운트는 저장을 기다리지 못하므로 여기에 맡겨 두고,
    // 그리드를 읽기 전에 끝나기를 기다린다. 먼저 읽으면 방금 쓴 글이 빠진 옛 내용이 보이고,
    // 그 셀을 고치는 순간 방금 쓴 글을 덮어쓴다.
    let leavingSave = null

    // 실패는 맡기는 쪽이 pendingSaveError로 알린다. 여기서는 성공·실패와 무관하게 끝났는지만 본다.
    function trackLeavingSave(promise) {
        const settled = Promise.allSettled([leavingSave, promise]).then(() => {
            if (leavingSave === settled) leavingSave = null
        })
        leavingSave = settled
    }

    // 파일을 닫기 전에 부른다(projectStore.closeProject). 섹션을 옮기며 맡긴 저장이 닫기 뒤에 나가면
    // "DB not open"으로 실패해 그 글을 잃는다.
    async function waitLeavingSave() {
        if (leavingSave) await leavingSave
    }

    // 기록 화면이 떠 있는 동안, 메뉴로 다른 화면에 가기 전에 부를 저장 관문. 없으면 null.
    let menuLeaveHandler = null

    function setMenuLeaveHandler(handler) {
        menuLeaveHandler = handler
    }

    // 옮겨도 되면 true. true면 셀 입력은 막힌 채이므로 화면을 바꾼 같은 틱에 project.endLeave()를 부른다.
    async function leaveByMenu() {
        return menuLeaveHandler ? await menuLeaveHandler() : true
    }

    // 기록 화면이 떠 있는 동안 남은 셀 저장을 끝내는 함수. 없으면 null.
    let flushHandler = null

    function setFlushHandler(handler) {
        flushHandler = handler
    }

    // 화면 밖에서 DB를 그대로 뜨기 전에 부른다(왼쪽 메뉴의 빠른 스냅샷). 저장하지 못하면 던진다.
    async function flushScreen() {
        await waitLeavingSave()
        if (flushHandler) await flushHandler()
    }

    // 그리드를 읽어 돌려주기만 한다. 체크리스트·내보내기처럼 자기 화면에 쓸 값만 필요한 곳이 쓴다.
    // gridData·차례 번호·loading은 기록 화면의 것이다. 다른 화면의 읽기가 이를 건드리면 기록 화면에
    // 다른 영역의 학생·활동이 빈 셀과 함께 보이고, 거기에 입력하면 실제 기록을 덮어쓴다.
    async function readAreaGrid(areaId) {
        if (leavingSave) await leavingSave
        return await invoke('get_area_grid', {areaId})
    }

    // 기록 화면의 그리드를 읽어 gridData에 싣는다. 기록 화면만 부른다.
    async function fetchAreaGrid(areaId) {
        const seq = ++gridRequestSeq
        loading.value = true
        error.value = ''
        try {
            const data = await readAreaGrid(areaId)
            if (seq !== gridRequestSeq) return data
            gridData.value = data
            return data
        } catch (e) {
            if (seq === gridRequestSeq) {
                error.value = String(e)
                gridData.value = null
            }
            throw e
        } finally {
            // 늦게 온 응답이 진행 중인 최신 요청의 로딩 표시를 꺼뜨리지 않게 한다.
            if (seq === gridRequestSeq) loading.value = false
        }
    }

    // 기록 화면을 떠날 때 부른다. 진행 중인 요청의 차례를 무효로 만들어, 화면을 떠난 뒤
    // 도착한 응답이 gridData를 다시 채우지 못하게 한다. 다시 들어온 화면은 영역을 고르기
    // 전이라 아무 요청도 보내지 않았으므로, 차례 번호만으로는 옛 응답을 막지 못한다.
    function resetGrid() {
        gridRequestSeq++
        gridData.value = null
        loading.value = false
        error.value = ''
    }

    // 열 너비 단계 변경(#83). 한 번에 하나만 — 진행 중이면 다른 열 요청도 받지 않는다.
    // loading·error는 건드리지 않는다: loading이 참이면 그리드가 통째로 언마운트된다.
    // 반환: { applied } — 응답 사이에 영역이 바뀌었으면 결과를 버리고 false.
    const widthBusy = ref(false)

    async function setColumnWidth(areaId, target, step) {
        if (widthBusy.value) return {applied: false}
        widthBusy.value = true
        const seq = gridRequestSeq
        try {
            const widths = await invoke('set_column_width', {areaId, target, step})
            if (seq !== gridRequestSeq || !gridData.value) return {applied: false}
            gridData.value = {...gridData.value, column_widths: widths}
            return {applied: true}
        } finally {
            widthBusy.value = false
        }
    }

    async function upsertRecord(activityId, studentId, content) {
        await invoke('upsert_record', {activityId, studentId, content})
    }

    async function fetchRecordHistory({activityId, studentId, limit, offset}) {
        return await invoke('get_record_history', {activityId, studentId, limit, offset})
    }

    // 메모의 빈 값 정규화는 스토어 한 곳에서 한다(생성·편집 모두). 컴포넌트는 입력값을
    // 그대로 넘기고, Rust는 받은 Option을 그대로 쓴다.
    async function saveHistorySnapshot({activityId, studentId, note}) {
        await invoke('save_history_snapshot', {activityId, studentId, note: note?.trim() || null})
    }

    // 저장된 값(정규화한 뒤)을 돌려준다. 호출자가 목록의 해당 항목을 제자리 갱신하는 데 쓴다.
    async function updateHistoryNote(historyId, note) {
        const stored = note?.trim() || null
        await invoke('update_history_note', {historyId, note: stored})
        return stored
    }

    /**
     * 가져오기 미리보기. `records[i]`: {grade, class_num, number, name, activity_id, activity_name, content, rows},
     * `names`: 파일의 이름 있는 행 [{grade, class_num, number, name, row}].
     * 결과 {items: [...{input_index}], excluded: [{grade, class_num, number, rows, reason}]}.
     */
    async function previewImportRecords(records, names) {
        try {
            return await invoke('preview_import_records', {records, names})
        } catch (e) {
            // Rust는 {kind: 'rejected' | 'failed', message}로 돌려준다(판정 거부와 작업 실패를 가른다).
            error.value = e?.message ?? String(e)
            throw e
        }
    }

    /** 가져오기 적용. 인자는 미리보기와 같다(새 활동은 먼저 만들어 id를 넣는다). */
    async function bulkImportRecords(records, names) {
        loading.value = true
        error.value = ''
        try {
            return await invoke('bulk_import_records', {records, names})
        } catch (e) {
            error.value = String(e)
            throw e
        } finally {
            loading.value = false
        }
    }

    async function bulkQuickReplace(areaId, searchText, replaceWith) {
        return await invoke('bulk_quick_replace', {areaId, searchText, replaceWith})
    }

    return {gridData, loading, error, pendingSaveError, trackLeavingSave, waitLeavingSave, setMenuLeaveHandler, leaveByMenu, setFlushHandler, flushScreen, readAreaGrid, fetchAreaGrid, resetGrid, widthBusy, setColumnWidth, upsertRecord, fetchRecordHistory, saveHistorySnapshot, updateHistoryNote, previewImportRecords, bulkImportRecords, bulkQuickReplace}
})
