import {describe, expect, it} from 'vitest'
import {placePopover} from './popoverPosition'

const bounds = {left: 100, top: 100, right: 900, bottom: 700}
const at = (left, top) => [
  {left, top, right: left + 40, bottom: top + 20},
  {left, top: top + 20, right: left + 200, bottom: top + 120},
]

describe('placePopover', () => {
  it('안에 들어오면 옮기지 않는다', () => {
    expect(placePopover(...at(300, 300), bounds)).toEqual({x: 0, y: 0})
  })
  it('오른쪽으로 넘친 만큼 왼쪽으로 당긴다', () => {
    expect(placePopover(...at(850, 300), bounds)).toEqual({x: -150, y: 0})
  })
  it('아래가 모자라면 기준 글 위로 올린다', () => {
    expect(placePopover(...at(300, 650), bounds)).toEqual({x: 0, y: -120})
  })
  it('위에도 자리가 없으면 아래에 둔다', () => {
    expect(placePopover(...at(300, 150), {...bounds, bottom: 200})).toEqual({x: 0, y: 0})
  })
})
