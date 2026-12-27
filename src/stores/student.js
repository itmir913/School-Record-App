import {defineStore} from 'pinia'
import {ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'

export const useStudentStore = defineStore('student', () => {
    const students = ref([])
    const loading = ref(false)
    const error = ref('')

    async function fetchStudents() {
        loading.value = true
        error.value = ''
        try {
            students.value = await invoke('get_students')
        } catch (e) {
            error.value = String(e)
            // record.js와 같은 계약: error에 담고 **다시 던진다.**
            // 삼키면 호출부의 try/catch가 죽은 코드가 되고, 읽기가 실패해도
            // "데이터가 없음"과 구분되지 않는 빈 목록이 그대로 보인다.
            throw e
        } finally {
            loading.value = false
        }
    }

    // 쓰기가 끝난 뒤 목록을 다시 읽는다. 이 읽기의 실패는 던지지 않는다 — 던지면 이미 저장·삭제된 것이
    // 실패로 보여, 다시 누르면 '이미 같은 학번의 학생이 있습니다'가 뜬다(2026-12-27 감사). 대신 error에
    // '저장은 됐다'는 것을 밝혀 담는다. 학생 관리 화면은 error를 목록 자리에 띄운다(무음 실패 아님).
    async function refreshAfterWrite(done) {
        try {
            await fetchStudents()
        } catch (e) {
            error.value = `${done} 목록을 다시 읽지 못했습니다. 화면을 다시 열어 주세요. ${String(e)}`
        }
    }

    async function createStudent(grade, classNum, number, name) {
        await invoke('create_student', {grade, classNum, number, name})
        await refreshAfterWrite('학생을 추가했지만')
    }

    async function updateStudent(id, grade, classNum, number, name) {
        await invoke('update_student', {id, grade, classNum, number, name})
        await refreshAfterWrite('학생 정보를 저장했지만')
    }

    async function deleteStudent(id) {
        await invoke('delete_student', {id})
        await refreshAfterWrite('학생을 삭제했지만')
    }

    async function bulkUpsertStudents(students) {
        return await invoke('bulk_upsert_students', {students})
    }

    // ── 학생 한 명의 전체 기록 (미리보기 모달) ──
    const overview = ref(null)
    const overviewLoading = ref(false)
    const overviewError = ref('')
    // 화살표로 빠르게 넘길 때 늦게 도착한 이전 학생의 응답이 덮어쓰지 않게 한다.
    let overviewSeq = 0

    async function fetchStudentOverview(studentId) {
        const seq = ++overviewSeq
        overviewLoading.value = true
        overviewError.value = ''
        try {
            const data = await invoke('get_student_overview', {studentId})
            if (seq === overviewSeq) overview.value = data
        } catch (e) {
            if (seq === overviewSeq) {
                overview.value = null
                overviewError.value = String(e)
            }
        } finally {
            if (seq === overviewSeq) overviewLoading.value = false
        }
    }

    return {
        students, loading, error, fetchStudents, createStudent, updateStudent, deleteStudent, bulkUpsertStudents,
        overview, overviewLoading, overviewError, fetchStudentOverview,
    }
})
