import {describe, expect, it} from 'vitest'
import {isNewerVersion} from './updateStore.js'

describe('isNewerVersion', () => {
  it('높은 판만 새 버전이다', () => {
    expect(isNewerVersion('0.4.0', '0.3.1')).toBe(true)
    expect(isNewerVersion('v0.3.10', '0.3.9')).toBe(true)
    expect(isNewerVersion('1.0.0', '0.99.99')).toBe(true)
  })

  it('같거나 낮은 판은 새 버전이 아니다 — 0.4.0에서 latest가 0.3.1이던 실측 사례', () => {
    expect(isNewerVersion('v0.3.1', '0.4.0')).toBe(false)
    expect(isNewerVersion('0.4.0', '0.4.0')).toBe(false)
    expect(isNewerVersion('v0.4.0', '0.4.0')).toBe(false)
    expect(isNewerVersion('0.3.9', '0.3.10')).toBe(false)
  })

  it('자릿수가 달라도 빈 자리는 0으로 본다', () => {
    expect(isNewerVersion('0.4', '0.4.0')).toBe(false)
    expect(isNewerVersion('0.4.1', '0.4')).toBe(true)
  })

  it('읽을 수 없는 판은 새 버전이라 하지 않는다', () => {
    expect(isNewerVersion('', '0.4.0')).toBe(false)
    expect(isNewerVersion('latest', '0.4.0')).toBe(false)
    expect(isNewerVersion('0.5.0', '')).toBe(false)
  })

  it('프리릴리스 꼬리표는 보지 않는다', () => {
    expect(isNewerVersion('0.5.0-beta.1', '0.4.0')).toBe(true)
  })
})
