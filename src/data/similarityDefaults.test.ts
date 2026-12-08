import {describe, it, expect} from 'vitest'
import {SIMILARITY_DEFAULTS} from './similarityDefaults'

describe('유사도 검증 라디오 기본값', () => {
  it('모든 라디오에 기본값이 있고 정해진 선택지 중 하나다', () => {
    expect(['area', 'activity']).toContain(SIMILARITY_DEFAULTS.unit)
    expect(['all', 'specific']).toContain(SIMILARITY_DEFAULTS.scopeMode)
    expect(['separate', 'pooled']).toContain(SIMILARITY_DEFAULTS.pool)
  })

  it('소유자가 정한 기본: 영역 단위 · 전체 · 활동마다 따로', () => {
    expect(SIMILARITY_DEFAULTS).toEqual({unit: 'area', scopeMode: 'all', pool: 'separate'})
  })
})
