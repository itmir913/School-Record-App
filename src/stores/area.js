import {defineStore} from 'pinia'
import {ref} from 'vue'
import {invoke} from './ipc.js'

export const useAreaStore = defineStore('area', () => {
    const areas = ref([])
    const loading = ref(false)
    const error = ref('')

    // 기록 화면에서 고른 영역. 선택 드롭다운(제목 표시줄)과 기록 화면이 함께 읽는다.
    const selectedAreaId = ref(null)
    const switching = ref(false)
    // 전환 처리기: 기록 화면이 등록한다. 미저장 셀 저장·그리드 재로딩은 그 화면이
    // 가진 상태(디바운스 타이머)에 걸려 있어 거기서 수행하고, 선택값과 되돌리기는 여기서 맡는다.
    // 처리기가 false를 돌려주면 전환을 되돌린다(이전 영역의 미저장 내용을 저장하지 못한 경우).
    let switchHandler = null
    // 세대: resetSelection이 올린다. 전환을 기다리는 사이 화면을 떠났으면(세대가 바뀌면)
    // 되돌리기·재던지기를 하지 않는다 — 떠난 뒤 이전 선택이 되살아나 다시 고를 수 없게 되는 것을 막는다.
    let generation = 0

    function setSwitchHandler(fn) {
        switchHandler = fn
    }

    // 전환 중에는 받지 않는다(드롭다운도 비활성). 두 전환이 겹치면 선택은 C인데
    // 그리드는 A인 상태가 남아 QuickReplace가 미리보기와 다른 영역에 적용될 수 있다.
    async function selectArea(id) {
        const next = id ?? null
        const prev = selectedAreaId.value
        if (switching.value || next === prev) return
        selectedAreaId.value = next
        if (!switchHandler) return
        switching.value = true
        const gen = generation
        try {
            const ok = await switchHandler(next, prev)
            if (ok === false && gen === generation) selectedAreaId.value = prev
        } catch (e) {
            if (gen !== generation) return
            selectedAreaId.value = prev
            throw e
        } finally {
            if (gen === generation) switching.value = false
        }
    }

    // 다른 화면(유사도 검증 등)이 "이 셀을 기록 화면에서 열어 달라"고 맡기는 자리: {areaId, activityId, studentId}.
    // 기록 화면이 마운트 때 한 번 꺼내(takePendingCell) 영역을 고르고 셀로 이동한다.
    const pendingCell = ref(null)
    function requestOpenCell(cell) {
        pendingCell.value = cell
    }
    function takePendingCell() {
        const cell = pendingCell.value
        pendingCell.value = null
        return cell
    }

    // 기록 화면을 떠날 때 고르고 있던 영역. 다시 들어오면 selectLastArea가 이 영역을 고른다.
    // selectedAreaId를 남겨 두지 않고 따로 두는 이유: 값이 같으면 selectArea가 바로 돌아와 그리드를 읽지 않는다.
    let lastAreaId = null

    // 목록(fetchAreas)을 새로 읽은 뒤에 부른다. 그사이 사용자가 직접 골랐으면 그 선택을 따른다.
    // 영역이 삭제됐으면 알리지 않고 미선택으로 둔다(소유자 결정).
    async function selectLastArea() {
        if (lastAreaId === null || selectedAreaId.value !== null || switching.value) return
        if (!areas.value.some(a => a.id === lastAreaId)) {
            lastAreaId = null
            return
        }
        await selectArea(lastAreaId)
    }

    // 영역 id는 파일마다 따로 매겨진다. 다른 파일의 id로 엉뚱한 영역을 고르지 않도록 작업 화면을 열 때 비운다.
    function forgetLastArea() {
        lastAreaId = null
    }

    // 기록 화면을 떠나면 선택을 비우고, 고르고 있던 영역만 기억한다.
    // 고르기 전에 떠났으면(목록을 읽는 중이었던 경우 등) 이전 기억을 그대로 둔다.
    function resetSelection() {
        if (selectedAreaId.value !== null) lastAreaId = selectedAreaId.value
        generation++
        switching.value = false
        selectedAreaId.value = null
        switchHandler = null
    }

    async function fetchAreas() {
        loading.value = true
        error.value = ''
        try {
            areas.value = await invoke('get_areas')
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
    // 실패로 보인다. 대신 error에 밝혀 담는다(학생 스토어와 같다).
    async function refreshAfterWrite(done) {
        try {
            await fetchAreas()
        } catch (e) {
            error.value = `${done} 목록을 다시 읽지 못했습니다. 화면을 다시 열어 주세요. ${String(e)}`
        }
    }

    // 영역 저장과 활동 연결은 save_area 한 번으로 끝난다. 둘을 따로 부르면 앞 단계만
    // 반영된 채 실패할 수 있어, 백엔드가 한 트랜잭션으로 묶는다. id가 없으면 추가다.
    async function saveArea({mode, id, name, byteLimit, activityIds}) {
        const areaId = await invoke('save_area', {
            id: mode === 'add' ? null : id,
            name,
            byteLimit,
            activityIds,
        })
        await refreshAfterWrite('영역을 저장했지만')
        return areaId
    }

    // 모달에서 고른 기본 영역들을 한 번에 추가한다(백엔드가 한 트랜잭션으로 처리). 같은 이름이
    // 있으면 백엔드가 건너뛴다. 추가된 개수를 돌려준다.
    async function addDefaultAreas(areas) {
        const added = await invoke('apply_default_areas', {
            areas: areas.map(({name, byteLimit, activity}) => ({name, byteLimit, activity})),
        })
        await refreshAfterWrite('영역을 추가했지만')
        return added
    }

    async function deleteArea(id) {
        await invoke('delete_area', {id})
        await refreshAfterWrite('영역을 삭제했지만')
    }

    async function getAreaStudents(areaId) {
        return await invoke('get_area_students', {areaId})
    }

    async function setAreaStudents(areaId, studentIds) {
        await invoke('set_area_students', {areaId, studentIds})
    }

    return {areas, loading, error, selectedAreaId, switching, selectArea, setSwitchHandler, resetSelection, selectLastArea, forgetLastArea, pendingCell, requestOpenCell, takePendingCell, fetchAreas, saveArea, addDefaultAreas, deleteArea, getAreaStudents, setAreaStudents}
})
