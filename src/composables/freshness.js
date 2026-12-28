/**
 * KeepAlive 화면이 들고 있는 DB발 상태(선택 id, 결과)를 최신으로 맞추는 공용 도구(#133).
 */
import {computed, ref, watch} from 'vue'
import {revisions} from '../stores/ipc.js'

/**
 * 살아 있는 id 목록에 없는 선택을 뺀다. 화면이 숨어 있어도 돈다.
 * `aliveIds`가 null이면(목록을 읽는 중이거나 읽기 실패) 건드리지 않는다 — 실패 뒤 재조회는
 * 목록이 빈 상태를 거치므로, 그대로 빼면 직접 고른 선택이 사라진다.
 *
 * @param {import('vue').Ref<number[]>} idsRef
 * @param {() => number[] | null} aliveIds
 */
export function useLiveSelection(idsRef, aliveIds) {
  watch(aliveIds, (ids) => {
    if (ids === null) return
    const alive = new Set(ids)
    // 뺄 것이 있을 때만 새 배열을 넣는다(선택을 지켜보는 watch가 헛돌지 않게).
    if (idsRef.value.every(id => alive.has(id))) return
    idsRef.value = idsRef.value.filter(id => alive.has(id))
  }, {immediate: true})
}

/**
 * 결과가 만들어진 뒤 바탕 데이터가 바뀌었는지 본다.
 * 요청을 **보내기 직전에** `stamp()`로 번호를 잡고, 결과를 받으면 `commit(그 번호)`를 부른다.
 *
 * @param {string} _name 선언표(views/keepAlive.js)와 맞출 이름. CI 검사가 소스에서 찾는다.
 * @param {string[]} domains ipc.js의 영역
 */
export function useResultStamp(_name, domains) {
  const committed = ref(null)
  const current = () => domains.map(d => revisions[d]).join(',')
  return {
    stamp: current,
    commit(value) { committed.value = value },
    clear() { committed.value = null },
    /** 그 번호를 잡은 뒤 바뀌었는가(아직 commit하지 않은 요청용). */
    changedSince: (value) => value !== current(),
    isStale: computed(() => committed.value !== null && committed.value !== current()),
  }
}
