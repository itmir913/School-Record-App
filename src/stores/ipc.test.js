import {describe, expect, it, vi} from 'vitest'

const tauri = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({invoke: (...a) => tauri(...a), Channel: class {}}))

const {invoke, revisions, restoreCount, DOMAINS} = await import('./ipc.js')

const snapshot = () => ({...revisions})

describe('ipc', () => {
  it('인자와 반환값을 그대로 넘긴다', async () => {
    tauri.mockResolvedValueOnce(7)
    expect(await invoke('get_areas')).toBe(7)
    expect(tauri).toHaveBeenLastCalledWith('get_areas')
    await invoke('delete_area', {id: 1})
    expect(tauri).toHaveBeenLastCalledWith('delete_area', {id: 1})
  })

  it('읽기는 번호를 올리지 않고, 쓰기는 실패해도 올린다', async () => {
    const before = snapshot()
    await invoke('get_students')
    expect(snapshot()).toEqual(before)
    tauri.mockRejectedValueOnce('x')
    await expect(invoke('create_student', {})).rejects.toBe('x')
    expect(revisions.students).toBe(before.students + 1)
  })

  it('CASCADE로 함께 지워지는 영역도 올린다', async () => {
    const before = snapshot()
    await invoke('delete_student', {id: 1})
    for (const d of ['students', 'areas', 'records', 'history']) expect(revisions[d]).toBe(before[d] + 1)
  })

  it('표에 없는 명령은 전 영역을 올린다', async () => {
    const before = snapshot()
    await invoke('something_new')
    for (const d of DOMAINS) expect(revisions[d]).toBe(before[d] + 1)
  })

  it('복원 번호는 성공한 복원에만 오른다', async () => {
    const before = restoreCount.value
    tauri.mockRejectedValueOnce('x')
    await expect(invoke('restore_snapshot', {})).rejects.toBe('x')
    expect(restoreCount.value).toBe(before)
    await invoke('restore_snapshot', {})
    expect(restoreCount.value).toBe(before + 1)
  })
})
