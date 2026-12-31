import {describe, expect, it} from 'vitest'
import {filterGroups} from './similarityFilter'

const e = (best_pct: number, best_run: number) => ({best_pct, best_run})

describe('filterGroups', () => {
  const scopes = [{id: 1, groups: [{rep: e(100, 20), members: [e(100, 20), e(45, 2)]}]}]

  it('어느 한 기준을 넘는 그룹원만 남긴다', () => {
    expect(filterGroups(scopes, 70, 8)[0].members).toEqual([e(100, 20)])
    expect(filterGroups(scopes, 40, 8)[0].members).toHaveLength(2)
  })

  it('그룹원이 다 걸러지면 대표가 기준을 넘어도 그룹이 사라진다', () => {
    const alone = [{id: 1, groups: [{rep: e(100, 20), members: [e(45, 2)]}]}]
    expect(filterGroups(alone, 70, 8)).toEqual([])
    expect(filterGroups([{id: 1, groups: [{rep: e(45, 2), members: [e(45, 2)]}]}], 70, 8)).toEqual([])
  })

  it('걸러진 그룹의 대표가 기준을 넘으면 상대의 그룹에 한 번만 보인다', () => {
    const lone = e(80, 20)
    const guest = {...lone, guest: true}
    const two = [{id: 1, groups: [
      {rep: e(75, 9), members: [e(84, 21), guest]},
      {rep: lone, members: [e(30, 2)]},
    ]}]
    const out = filterGroups(two, 70, 8, m => `${m.best_pct}|${m.best_run}`)
    expect(out).toHaveLength(1)
    expect(out[0].members).toContain(guest)
  })

  it('대표가 제 그룹에 보이면 손님은 숨는다', () => {
    const lone = e(80, 20)
    const two = [{id: 1, groups: [
      {rep: e(75, 9), members: [e(84, 21), {...lone, guest: true}]},
      {rep: lone, members: [e(90, 30)]},
    ]}]
    const out = filterGroups(two, 70, 8, m => `${m.best_pct}|${m.best_run}`)
    expect(out[0].members).toHaveLength(1)
    expect(out).toHaveLength(2)
  })

  it('손님은 그 그룹 상대와의 값이 기준을 넘는 곳에만 보인다', () => {
    const lone = e(80, 20)
    const g = (hostPct: number) => ({rep: e(30, 2), members: [{...lone, guest: true, host_pct: hostPct, host_run: 2}]})
    const out = filterGroups([{id: 1, groups: [g(50), g(80)]}], 70, 8, m => `${m.best_pct}|${m.best_run}`)
    expect(out).toHaveLength(1)
    expect(out[0].members[0].host_pct).toBe(80)
  })
})
