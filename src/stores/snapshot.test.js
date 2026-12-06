import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

const { useSnapshotStore } = await import('./snapshot')

describe('스냅샷 메모 — 빈 값 정규화는 스토어 한 곳에서 한다', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
    invokeMock.mockResolvedValue(undefined)
  })

  it('updateSnapshotMemo는 앞뒤 공백을 자르고 정규화된 값을 돌려준다', async () => {
    const store = useSnapshotStore()

    const stored = await store.updateSnapshotMemo(7, '  고친 메모  ')

    expect(invokeMock).toHaveBeenCalledWith('update_snapshot_memo', { snapshotId: 7, memo: '고친 메모' })
    expect(stored).toBe('고친 메모')
  })

  it.each([['', '빈 문자열'], ['   ', '공백뿐'], [null, 'null'], [undefined, 'undefined']])(
    'updateSnapshotMemo는 %j(%s)를 null로 보내 메모를 지운다',
    async (input) => {
      const store = useSnapshotStore()

      const stored = await store.updateSnapshotMemo(7, input)

      expect(invokeMock).toHaveBeenCalledWith('update_snapshot_memo', { snapshotId: 7, memo: null })
      expect(stored).toBeNull()
    },
  )

  it('updateSnapshotMemo는 실패를 삼키지 않는다', async () => {
    invokeMock.mockRejectedValueOnce('스냅샷을 찾을 수 없습니다. id=7')
    const store = useSnapshotStore()

    await expect(store.updateSnapshotMemo(7, '메모')).rejects.toContain('스냅샷을 찾을 수 없습니다')
  })

  it('createSnapshot도 같은 규칙으로 공백을 자른다', async () => {
    const store = useSnapshotStore()

    await store.createSnapshot('  새 메모 ')
    await store.createSnapshot('   ')

    expect(invokeMock).toHaveBeenNthCalledWith(1, 'create_snapshot', { memo: '새 메모' })
    expect(invokeMock).toHaveBeenNthCalledWith(2, 'create_snapshot', { memo: null })
  })
})
