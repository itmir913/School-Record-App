import {defineStore} from 'pinia'
import {invoke} from '@tauri-apps/api/core'
import {useStudentStore} from './student'
import {useAreaStore} from './area'
import {useActivityStore} from './activity'
import {useRecordStore} from './record'

/**
 * 빠른 시작의 invoke(docs/plans/quick-start.md). 초안은 화면의 지역 상태에 두고 여기에는 두지 않는다.
 *
 * 미리보기는 가져오기 화면과 같은 명령(`preview_import_records`)을 부르되 `recordStore.previewImportRecords`는
 * 쓰지 않는다 — 그 액션은 기록 화면 전용 `error`를 건드린다. 실패는 호출부에 그대로 던진다.
 */
export const useQuickStartStore = defineStore('quickStart', () => {
    /** 판정 재료: 학생·영역·활동 목록을 새로 읽는다. 실패는 던진다(각 스토어의 계약). */
    async function loadLists() {
        await Promise.all([
            useStudentStore().fetchStudents(),
            useAreaStore().fetchAreas(),
            useActivityStore().fetchActivities(),
        ])
    }

    /** 합친 기록 목록의 미리보기. 실패는 `{kind, message}`로 던진다(Rust `ImportError`). */
    async function previewQuickStart(records) {
        if (records.length === 0) return {items: [], excluded: []}
        return await invoke('preview_import_records', {records, names: []})
    }

    /**
     * 한 트랜잭션으로 영역·활동·학생·배정·기록을 쓴다. 성공하면 목록을 다시 읽고 기록 그리드를 비운다
     * (다음에 기록 화면에 들어가면 새로 읽는다). 재조회 실패는 저장 결과를 가리지 않게 따로 돌려준다.
     */
    async function runQuickStart(input) {
        const result = await invoke('quick_start', {input})
        useRecordStore().resetGrid()
        let refreshError = ''
        try {
            await loadLists()
        } catch (e) {
            refreshError = String(e)
        }
        return {result, refreshError}
    }

    return {loadLists, previewQuickStart, runQuickStart}
})
