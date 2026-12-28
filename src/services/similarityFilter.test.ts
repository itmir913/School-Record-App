import {describe, expect, it} from 'vitest'
import {filterGroups} from './similarityFilter'

const e = (best_pct: number, best_run: number) => ({best_pct, best_run})

describe('filterGroups', () => {
  const scopes = [{id: 1, groups: [{rep: e(100, 20), members: [e(100, 20), e(45, 2)]}]}]

  it('어느 한 기준을 넘는 그룹원만 남긴다', () => {
    expect(filterGroups(scopes, 70, 8)[0].members).toEqual([e(100, 20)])
    expect(filterGroups(scopes, 40, 8)[0].members).toHaveLength(2)
  })

  it('그룹원이 다 걸러져도 대표가 넘으면 남고, 아무도 못 넘으면 사라진다', () => {
    const alone = [{id: 1, groups: [{rep: e(100, 20), members: [e(45, 2)]}]}]
    expect(filterGroups(alone, 70, 8)).toHaveLength(1)
    expect(filterGroups([{id: 1, groups: [{rep: e(45, 2), members: [e(45, 2)]}]}], 70, 8)).toEqual([])
  })
})
