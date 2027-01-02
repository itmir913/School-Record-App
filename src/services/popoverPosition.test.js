import {describe, expect, it} from 'vitest'
import {placePopover} from './popoverPosition'

const bounds = {left: 100, top: 100, right: 900, bottom: 700}
const at = (left, top) => [
  {left, top, right: left + 40, bottom: top + 20},
  {left, top: top + 20, right: left + 200, bottom: top + 120},
]

describe('placePopover', () => {
  it('안에 들어오면 옮기지 않는다', () => {
    expect(placePopover(...at(300, 300), bounds)).toMatchObject({x: 0, y: 0, maxHeight: null})
  })
  it('오른쪽으로 넘친 만큼 왼쪽으로 당긴다', () => {
    expect(placePopover(...at(850, 300), bounds)).toMatchObject({x: -150, y: 0})
  })
  it('아래가 모자라면 기준 글 위로 올린다', () => {
    expect(placePopover(...at(300, 650), bounds)).toMatchObject({x: 0, y: -120, above: true})
  })
  it('양쪽 다 모자라면 넓은 쪽에 두고 높이를 줄인다', () => {
    expect(placePopover(...at(300, 150), {...bounds, bottom: 200})).toEqual({x: 0, y: -70, above: true, maxHeight: 50})
    expect(placePopover(...at(300, 120), {...bounds, bottom: 200})).toEqual({x: 0, y: 0, above: false, maxHeight: 60})
  })
  it('정해 둔 쪽을 지킨다', () => {
    expect(placePopover(...at(300, 300), bounds, true)).toEqual({x: 0, y: -120, above: true, maxHeight: null})
  })
})
