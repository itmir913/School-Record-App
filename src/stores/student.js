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

    async function createStudent(grade, classNum, number, name) {
        await invoke('create_student', {grade, classNum, number, name})
        await fetchStudents()
    }

    async function updateStudent(id, grade, classNum, number, name) {
        await invoke('update_student', {id, grade, classNum, number, name})
        await fetchStudents()
    }

    async function deleteStudent(id) {
        await invoke('delete_student', {id})
        await fetchStudents()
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
