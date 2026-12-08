import {defineStore} from 'pinia'
import {ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'

// 유사도 검증(#59). 계산은 모두 Rust(check_similarity·diff_records)가 한다 — 여기서는 호출과 상태만 둔다.
export const useSimilarityStore = defineStore('similarity', () => {
    // 마지막 검증 결과(SimilarityReport). 검증을 다시 시작하면 새 결과로 바뀐다.
    const report = ref(null)
    // report를 만든 요청의 단위·모아 비교 여부. 결과를 본 채 화면에서 선택을 바꿔도 결과의 라벨이 흔들리지 않게 결과와 함께 둔다.
    const reportUnit = ref(null)
    const reportPooled = ref(false)
    const loading = ref(false)
    const error = ref('')

    // 검증을 연달아 시작하면 앞 요청이 나중에 도착할 수 있다. 그 응답이 새 결과를 덮지 않게 차례를 매긴다.
    let checkSeq = 0

    // unit: 'area' | 'activity'. scopeIds가 null이면 그 단위의 전부, 배열이면 그 id만.
    // pooled: 활동 단위에서 고른 활동의 기록을 한 범위로 모아 서로 비교한다(영역 단위에서는 무시).
    // 실패는 error에 담고 **다시 던진다**(다른 스토어와 같은 계약). 이전 결과는 비운다 —
    // 실패했는데 옛 결과가 남으면 새 범위의 결과인 줄 안다.
    // 더 새 요청에 밀린(superseded) 호출은 결과도 오류도 반영하지 않고 **null**을 돌려준다 — 호출부는 null이면 아무것도 하지 않는다.
    async function check(unit, scopeIds = null, pooled = false) {
        const seq = ++checkSeq
        loading.value = true
        error.value = ''
        report.value = null
        reportUnit.value = null
        reportPooled.value = false
        try {
            const data = await invoke('check_similarity', {unit, scopeIds, pooled})
            if (seq !== checkSeq) return null
            report.value = data
            reportUnit.value = unit
            reportPooled.value = unit === 'activity' && pooled
            return data
        } catch (e) {
            if (seq !== checkSeq) return null
            error.value = String(e)
            throw e
        } finally {
            if (seq === checkSeq) loading.value = false
        }
    }

    // 두 기록의 어절 단위 대조. 돌려주는 조각은 [{kind: 'same' | 'a' | 'b', text}].
    // 화면 상태가 아니므로 loading·error를 건드리지 않고, 실패는 던지기만 한다.
    async function diff(a, b) {
        return await invoke('diff_records', {a, b})
    }

    function reset() {
        checkSeq++
        report.value = null
        reportUnit.value = null
        reportPooled.value = false
        loading.value = false
        error.value = ''
    }

    return {report, reportUnit, reportPooled, loading, error, check, diff, reset}
})
