import {describe, expect, it} from 'vitest'
import {formatDate} from './formatDate'

// 기대값도 같은 옵션으로 만들어 실행 환경의 시간대에 기대지 않는다.
const expected = (...utc) => new Date(Date.UTC(...utc)).toLocaleString('ko-KR', {
  year: 'numeric', month: '2-digit', day: '2-digit',
  hour: '2-digit', minute: '2-digit',
})

describe('formatDate', () => {
  it('공백으로 나뉜 DB 시각을 UTC로 읽는다', () => {
    expect(formatDate('2026-03-05 04:07:09')).toBe(expected(2026, 2, 5, 4, 7, 9))
  })
  it('날짜가 넘어가는 시각도 같다', () => {
    expect(formatDate('2026-12-31 23:59:00')).toBe(expected(2026, 11, 31, 23, 59, 0))
  })
})
