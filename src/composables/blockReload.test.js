import {describe, expect, it, vi} from 'vitest'
import {isReloadKey, onContextMenu} from './blockReload.js'

const key = (o) => ({code: '', key: '', ctrlKey: false, metaKey: false, ...o})

function menuEvent({input = false, selected = false} = {}) {
  const rects = [{left: 0, right: 10, top: 0, bottom: 10}]
  return {
    clientX: 5,
    clientY: 5,
    target: {closest: () => input ? {} : null},
    view: {getSelection: () => ({isCollapsed: !selected, rangeCount: 1, getRangeAt: () => ({getClientRects: () => rects})})},
    preventDefault: vi.fn(),
  }
}

describe('blockReload', () => {
  it('새로 고침 키만 고른다', () => {
    for (const e of [key({code: 'F5'}), key({code: 'F5', ctrlKey: true}), key({code: 'KeyR', ctrlKey: true}),
      key({code: 'KeyR', metaKey: true}), key({key: 'BrowserRefresh'}),
      key({key: 'F5'}), key({key: 'r', ctrlKey: true}), key({key: 'R', ctrlKey: true, code: ''})]) expect(isReloadKey(e)).toBe(true)
    expect(isReloadKey(key({code: 'KeyR', key: 'r'}))).toBe(false)
    expect(isReloadKey(key({code: 'KeyC', ctrlKey: true}))).toBe(false)
  })

  it('우클릭 메뉴는 입력칸과 선택한 글 위에서만 남긴다', () => {
    const blank = menuEvent()
    onContextMenu(blank)
    expect(blank.preventDefault).toHaveBeenCalled()
    for (const e of [menuEvent({input: true}), menuEvent({selected: true})]) {
      onContextMenu(e)
      expect(e.preventDefault).not.toHaveBeenCalled()
    }
    const elsewhere = {...menuEvent({selected: true}), clientX: 50}
    onContextMenu(elsewhere)
    expect(elsewhere.preventDefault).toHaveBeenCalled()
  })
})
