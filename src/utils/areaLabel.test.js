import {describe, expect, it} from 'vitest'
import {splitMiddle} from './areaLabel'

describe('splitMiddle', () => {
  it('이름 구조와 무관하게 절반으로 나눈다', () => {
    expect(splitMiddle('가나다라')).toEqual({head: '가나', tail: '다라'})
    expect(splitMiddle('가나다')).toEqual({head: '가나', tail: '다'})
  })
  it('이어 붙이면 원래 이름이다', () => {
    const name = '창의적 체험활동 - 자율·자치활동 (2학년 1학기)'
    const {head, tail} = splitMiddle(name)
    expect(head + tail).toBe(name)
  })
  it('서로게이트 쌍을 가르지 않는다', () => {
    const {head, tail} = splitMiddle('a😀b')
    expect(head + tail).toBe('a😀b')
    expect(head).toBe('a😀')
  })
  it('빈 값도 안전하다', () => {
    expect(splitMiddle(null)).toEqual({head: '', tail: ''})
  })
})
