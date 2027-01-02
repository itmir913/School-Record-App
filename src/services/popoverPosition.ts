type Box = { left: number; top: number; right: number; bottom: number }

/**
 * 기준 글 아래에 놓인 팝업(pop)을 보이는 영역(bounds) 안으로 옮길 거리.
 * 가로는 넘친 만큼 당긴다. 아래가 모자라면 위로 올리고, 양쪽 다 모자라면 넓은 쪽에 두고
 * 그 높이(maxHeight)로 줄인다. `keep`을 주면 그 쪽(true=위)을 지킨다.
 */
export function placePopover(anchor: Box, pop: Box, bounds: Box, keep: boolean | null = null) {
    const x = Math.max(Math.min(0, bounds.right - pop.right), bounds.left - pop.left)
    const height = pop.bottom - pop.top
    const below = bounds.bottom - pop.top
    const over = anchor.top - bounds.top
    const above = keep ?? (height > below && (height <= over || over > below))
    const space = Math.max(0, above ? over : below)
    const shown = Math.min(height, space)
    return {x, y: above ? anchor.top - shown - pop.top : 0, above, maxHeight: shown < height ? space : null}
}
