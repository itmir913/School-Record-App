import {describe, expect, it} from 'vitest'
import {entryPlace, scopePlace} from './similarityPlace'

const scope = {name: '활동', areas: ['가', '나']}
const entry = (areas: string[]) => ({student: {areas: areas.map(name => ({name}))}, parts: [{activity_name: '활동'}]})

describe('similarityPlace', () => {
  it('영역 단위는 영역 이름만 적는다', () => {
    const area = {name: '국어', areas: []}
    expect(scopePlace(area, 'area', false)).toBe('국어')
    expect(entryPlace(area, entry([]), 'area', false)).toBe('국어')
    expect(entryPlace(area, entry(['국어']), 'area', false)).toBe('국어')
  })

  it('활동 단위의 기록에는 그 학생이 배정된 영역만 적는다', () => {
    expect(scopePlace(scope, 'activity', false)).toBe('가, 나 · 활동')
    expect(entryPlace(scope, entry(['나']), 'activity', false)).toBe('나 · 활동')
    expect(entryPlace(scope, entry([]), 'activity', false)).toBe('활동')
  })

  it('모아 비교는 제목이 범위 이름이고 기록은 자기 활동과 영역이다', () => {
    const pooled = {name: '선택한 활동 전체', areas: []}
    expect(scopePlace(pooled, 'activity', true)).toBe('선택한 활동 전체')
    expect(entryPlace(pooled, entry(['가']), 'activity', true)).toBe('가 · 활동')
    expect(entryPlace(pooled, entry([]), 'activity', true)).toBe('활동')
  })
})
