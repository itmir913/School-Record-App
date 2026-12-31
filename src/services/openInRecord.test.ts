import {describe, expect, it, vi} from 'vitest'
import {cellLabel, cellTargets, NO_AREA_REASON, openCellTitle, openInRecord} from './openInRecord'

describe('openInRecord', () => {
  it('셀을 맡긴 뒤 기록 화면으로 옮긴다', () => {
    const calls: string[] = []
    const request = vi.fn(() => calls.push('request'))
    const navigate = vi.fn(() => calls.push('navigate'))
    openInRecord({areaId: 1, activityId: 2, studentId: 3}, request, navigate)
    expect(request).toHaveBeenCalledWith({areaId: 1, activityId: 2, studentId: 3})
    expect(navigate).toHaveBeenCalledWith('record')
    expect(calls).toEqual(['request', 'navigate'])
  })

  it('영역이 없으면 맡기지도 옮기지도 않는다', () => {
    const request = vi.fn()
    const navigate = vi.fn()
    openInRecord({areaId: null, activityId: 2, studentId: 3}, request, navigate)
    expect(request).not.toHaveBeenCalled()
    expect(navigate).not.toHaveBeenCalled()
  })

  it('영역마다 단추가 하나이고, 영역이 없으면 꺼진 단추 하나다', () => {
    const areas = [{id: 1, name: '가'}, {id: 2, name: '나'}]
    expect(cellTargets(areas).map(a => cellLabel(a, '활동'))).toEqual(['가 · 활동', '나 · 활동'])
    expect(cellTargets([])).toEqual([{id: null, name: '영역 없음'}])
  })

  it('단추 설명은 영역이 없으면 사유다', () => {
    expect(openCellTitle(null, '활동')).toBe(NO_AREA_REASON)
    expect(openCellTitle(1, '활동')).toBe('활동 셀을 기록 화면에서 엽니다')
  })
})
