import {describe, expect, it, vi} from 'vitest'
import {nextTick, reactive, ref} from 'vue'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(async () => {}), Channel: class {}}))

const {useLiveSelection, useResultStamp} = await import('./freshness.js')
const {invoke} = await import('../stores/ipc.js')

describe('useLiveSelection', () => {
  it('지워진 id만 빼고, 실패·재조회 중에는 선택을 지킨다', async () => {
    const store = reactive({items: [1, 2], loading: false, error: ''})
    const selected = ref([1, 2])
    useLiveSelection(selected, () => store.loading || store.error ? null : store.items)

    Object.assign(store, {items: [], error: 'x'})   // 실패
    await nextTick()
    Object.assign(store, {error: '', loading: true}) // 재시도
    await nextTick()
    expect(selected.value).toEqual([1, 2])

    Object.assign(store, {items: [2], loading: false}) // 성공, 1이 지워짐
    await nextTick()
    expect(selected.value).toEqual([2])
  })
})

describe('useResultStamp', () => {
  it('관련 영역을 바꾼 명령 뒤에만 낡는다', async () => {
    const r = useResultStamp('t', ['records'])
    r.commit(r.stamp())
    await invoke('set_config', {key: 'k', value: 'v'})
    await invoke('get_areas')
    expect(r.isStale.value).toBe(false)
    await invoke('upsert_record', {})
    expect(r.isStale.value).toBe(true)
  })

  it('요청 중에 바뀌면 changedSince가 참이다', async () => {
    const r = useResultStamp('t', ['students'])
    const at = r.stamp()
    await invoke('delete_student', {id: 1})
    expect(r.changedSince(at)).toBe(true)
  })
})
