import { describe, it, expect, vi, beforeEach } from 'vitest'
import { setActivePinia, createPinia } from 'pinia'

const invokeMock = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args) => invokeMock(...args) }))

const { useConfigStore } = await import('./configStore')

const STATUS = { enabled: true, unlocked: true, purge_pending: false }

/** 명령 이름별로 응답을 정한다. get_encryption_status는 항상 STATUS. */
function mockInvoke(handlers) {
  invokeMock.mockImplementation(async (name) => {
    if (name === 'get_encryption_status') return STATUS
    const h = handlers[name]
    if (h instanceof Error) throw h
    return h
  })
}

describe('암호화 켜기·비밀번호 변경 — 커밋 뒤 경고는 값으로 돌려준다', () => {
  beforeEach(() => {
    // 노드 환경에는 브라우저 전역이 없다. 스토어가 만들어질 때 테마를 입히므로 흉내만 둔다.
    vi.stubGlobal('document', { documentElement: { dataset: {} } })
    vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} })
    setActivePinia(createPinia())
    invokeMock.mockReset()
  })

  it('enableEncryption은 Rust가 준 경고 목록을 그대로 돌려준다', async () => {
    mockInvoke({ enable_encryption: ['백업 삭제 실패'] })
    const store = useConfigStore()

    const warnings = await store.enableEncryption('pw')

    expect(invokeMock).toHaveBeenCalledWith('enable_encryption', { password: 'pw' })
    expect(warnings).toEqual(['백업 삭제 실패'])
    expect(store.encryptionEnabled).toBe(true)
  })

  it('changeEncryptionPassword도 경고 목록을 돌려준다', async () => {
    mockInvoke({ change_encryption_password: ['정리 실패'] })
    const store = useConfigStore()

    const warnings = await store.changeEncryptionPassword('old', 'new')

    expect(invokeMock).toHaveBeenCalledWith('change_encryption_password', { oldPassword: 'old', newPassword: 'new' })
    expect(warnings).toEqual(['정리 실패'])
  })

  it('경고가 없으면 빈 배열이다(반환값이 없어도 마찬가지)', async () => {
    mockInvoke({ enable_encryption: [], change_encryption_password: undefined })
    const store = useConfigStore()

    expect(await store.enableEncryption('pw')).toEqual([])
    expect(await store.changeEncryptionPassword('a', 'b')).toEqual([])
  })

  it('거부돼도 상태를 다시 읽고 오류를 그대로 던진다', async () => {
    mockInvoke({ enable_encryption: new Error('커밋 전 실패') })
    const store = useConfigStore()
    expect(store.encryptionEnabled).toBe(false)

    await expect(store.enableEncryption('pw')).rejects.toThrow('커밋 전 실패')

    expect(invokeMock).toHaveBeenCalledWith('get_encryption_status')
    expect(store.encryptionEnabled).toBe(true)
  })

  it('비밀번호 변경이 거부돼도 상태를 다시 읽고 재throw한다', async () => {
    mockInvoke({ change_encryption_password: new Error('현재 비밀번호가 올바르지 않습니다.') })
    const store = useConfigStore()

    await expect(store.changeEncryptionPassword('x', 'y')).rejects.toThrow('현재 비밀번호')

    expect(invokeMock).toHaveBeenCalledWith('get_encryption_status')
  })
})
