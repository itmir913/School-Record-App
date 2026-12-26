import {describe, expect, it} from 'vitest'
import {classifyPreviewItem, describePreviewError, isAlwaysIncluded, rejectedMessage} from './importPreview'

describe('describePreviewError', () => {
  it('Rust의 판정 거부는 "가져올 수 없습니다"로, 작업 실패는 로드 실패로 보인다', () => {
    expect(describePreviewError({kind: 'rejected', message: '이름이 서로 다른 행'})).toBe('가져올 수 없습니다: 이름이 서로 다른 행')
    expect(describePreviewError({kind: 'failed', message: 'DB가 열려있지 않습니다.'})).toBe('미리보기 로드 실패: DB가 열려있지 않습니다.')
  })

  it('형태를 모르는 오류는 로드 실패다(조용히 사라지지 않는다)', () => {
    expect(describePreviewError(new Error('x'))).toBe('미리보기 로드 실패: x')
    expect(describePreviewError('문자열')).toBe('미리보기 로드 실패: 문자열')
  })

  it('프론트의 판정 거부도 같은 문구', () => {
    expect(rejectedMessage('충돌')).toBe('가져올 수 없습니다: 충돌')
  })
})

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
