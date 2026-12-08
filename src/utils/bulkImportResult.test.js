import {describe, expect, it} from 'vitest'
import {describeBulkResult} from './bulkImportResult'

describe('describeBulkResult', () => {
  it('0이 아닌 항목만 · 로 잇는다', () => {
    expect(describeBulkResult({inserted: 2, updated: 1, unchanged: 3}))
        .toBe('2명 추가 · 1명 이름 변경 · 3명 변경 없음')
    expect(describeBulkResult({inserted: 0, updated: 0, unchanged: 5})).toBe('5명 변경 없음')
    expect(describeBulkResult({inserted: 4, updated: 0, unchanged: 0})).toBe('4명 추가')
  })
  it('모두 0이거나 값이 없으면 빈 문자열', () => {
    expect(describeBulkResult({inserted: 0, updated: 0, unchanged: 0})).toBe('')
    expect(describeBulkResult(undefined)).toBe('')
  })
})
