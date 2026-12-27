import {describe, it, expect, vi, beforeEach} from 'vitest'
import {setActivePinia, createPinia} from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({invoke: (...args) => invokeMock(...args)}))

const {useStudentStore} = await import('./student')

describe('학생 쓰기 뒤 목록 다시 읽기', () => {
  beforeEach(() => {
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('쓰기가 성공하고 다시 읽기만 실패하면 던지지 않고, 저장됐다는 것을 밝혀 error에 담는다', async () => {
    // 던지면 이미 추가된 학생이 실패로 보여, 다시 누르면 '이미 같은 학번' 오류가 떴다(2026-12-27 감사).
    invokeMock.mockImplementation(async (cmd) => {
      if (cmd === 'get_students') throw '읽기 실패'
    })
    const store = useStudentStore()

    await expect(store.createStudent(1, 1, 1, '가')).resolves.toBeUndefined()
    expect(store.error).toContain('학생을 추가했지만')
    expect(store.error).toContain('읽기 실패')

    await expect(store.updateStudent(1, 1, 1, 1, '가')).resolves.toBeUndefined()
    expect(store.error).toContain('학생 정보를 저장했지만')

    await expect(store.deleteStudent(1)).resolves.toBeUndefined()
    expect(store.error).toContain('학생을 삭제했지만')
  })

  it('쓰기 자체가 실패하면 그대로 던지고 다시 읽지 않는다', async () => {
    invokeMock.mockImplementation(async (cmd) => {
      if (cmd === 'create_student') throw '이미 같은 학번의 학생이 있습니다.'
      return []
    })
    const store = useStudentStore()

    await expect(store.createStudent(1, 1, 1, '가')).rejects.toBe('이미 같은 학번의 학생이 있습니다.')
    expect(invokeMock).not.toHaveBeenCalledWith('get_students')
  })

  it('둘 다 성공하면 목록이 바뀌고 error는 비어 있다', async () => {
    invokeMock.mockImplementation(async (cmd) => (cmd === 'get_students' ? [{id: 1}] : undefined))
    const store = useStudentStore()

    await store.createStudent(1, 1, 1, '가')
    expect(store.students).toEqual([{id: 1}])
    expect(store.error).toBe('')
  })
})
