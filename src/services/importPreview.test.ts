import {describe, expect, it} from 'vitest'
import {classifyPreviewItem, isAlwaysIncluded} from './importPreview'

describe('classifyPreviewItem', () => {
  it.each([
    ['', '', 'newEmpty'],
    ['', '내용', 'new'],
    ['내용', '내용', 'same'],
    ['내용', '다른 내용', 'changed'],
    ['내용', '', 'changed'],
  ])('%j → %j 은 %s', (existing, next, kind) => {
    expect(classifyPreviewItem(existing, next)).toBe(kind)
  })

  it('새 기록과 빈 기록만 고르지 않아도 넣는다', () => {
    expect(isAlwaysIncluded('new')).toBe(true)
    expect(isAlwaysIncluded('newEmpty')).toBe(true)
    expect(isAlwaysIncluded('same')).toBe(false)
    expect(isAlwaysIncluded('changed')).toBe(false)
  })
})
