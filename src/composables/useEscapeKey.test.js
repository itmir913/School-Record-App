import {afterEach, describe, expect, it, vi} from 'vitest'

vi.mock('vue', () => ({onMounted: (fn) => fn(), onUnmounted: () => {}}))

import {takeEscape, useEscapeKey} from './useEscapeKey.js'

const keyEvent = (key) => ({key, preventDefault: vi.fn(), stopImmediatePropagation: vi.fn()})

afterEach(() => vi.unstubAllGlobals())

describe('takeEscape', () => {
  it('Esc은 기본 동작(macOS 전체화면 해제)을 막는다', () => {
    const e = keyEvent('Escape')
    expect(takeEscape(e)).toBe(true)
    expect(e.preventDefault).toHaveBeenCalledOnce()
  })

  it('다른 키는 건드리지 않는다', () => {
    const e = keyEvent('Enter')
    expect(takeEscape(e)).toBe(false)
    expect(e.preventDefault).not.toHaveBeenCalled()
  })
})

describe('useEscapeKey', () => {
  it('콜백을 부르면서 기본 동작도 막는다', () => {
    const addEventListener = vi.fn()
    vi.stubGlobal('window', {addEventListener})
    const callback = vi.fn()
    useEscapeKey(callback)
    const [type, handler] = addEventListener.mock.calls[0]
    expect(type).toBe('keydown')

    const e = keyEvent('Escape')
    handler(e)
    expect(callback).toHaveBeenCalledOnce()
    expect(e.preventDefault).toHaveBeenCalledOnce()

    handler(keyEvent('a'))
    expect(callback).toHaveBeenCalledOnce()
  })
})
