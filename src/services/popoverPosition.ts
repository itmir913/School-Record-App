type Box = { left: number; top: number; right: number; bottom: number }

/**
 * 기준 글 아래에 놓인 팝업(pop)을 보이는 영역(bounds) 안으로 옮길 거리.
 * 가로는 넘친 만큼 당기고, 아래가 모자라면 기준 글 위로 올린다(위에도 자리가 없으면 그대로 둔다).
 */
export function placePopover(anchor: Box, pop: Box, bounds: Box): { x: number; y: number } {
    const x = Math.max(Math.min(0, bounds.right - pop.right), bounds.left - pop.left)
    const height = pop.bottom - pop.top
    const flip = pop.bottom > bounds.bottom && anchor.top - height >= bounds.top
    return {x, y: flip ? anchor.top - height - pop.top : 0}
}
