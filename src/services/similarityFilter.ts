/** 유사도 결과를 두 슬라이더 기준으로 거른다. 계산은 Rust가 끝냈고 여기서는 보일 것만 고른다. */
export interface Scored {
  /** 그 기록이 모든 상대와 낸 가장 높은 값. 대표와의 점수가 아니다(#133 F1). */
  best_pct: number
  best_run: number
}

interface Member extends Scored {
  /** 다른 그룹의 대표를 비슷한 상대 곁에 올려 둔 것. 원래 그룹이 걸러졌을 때만 보인다. */
  guest?: boolean
  /** 손님만: 그 그룹에 있는 상대와의 값. 상대가 기준을 못 넘는 그룹에는 보이지 않는다. */
  host_pct?: number | null
  host_run?: number | null
}

/**
 * 유사도 기준이나 연속 일치 기준 중 하나를 넘는 그룹원만 남긴다. 남은 그룹원이 없는 그룹은 대표의 점수와
 * 관계없이 없앤다(2026-12-31 소유자 결정). 그렇게 사라진 대표가 기준을 넘으면, 비슷한 상대의 그룹에
 * 손님으로 한 번만 보인다 — 비슷한 상대가 있는 기록은 어떤 슬라이더 값에서도 사라지면 안 된다.
 */
export function filterGroups<M extends Member, G extends {rep: Scored, members: M[]}, S extends {groups: G[]}>(
    scopes: S[], threshold: number, runMin: number, keyOf: (e: M | G['rep']) => unknown = e => e) {
  const passes = (e: Scored) => e.best_pct >= threshold || e.best_run >= runMin
  return scopes.flatMap(scope => {
    const own = scope.groups.map(g => g.members.filter(m => !m.guest && passes(m)))
    const shown = new Set(scope.groups.flatMap((g, i) => own[i].length ? [g.rep, ...own[i]].map(keyOf) : []))
    return scope.groups.flatMap((g, i) => {
      const members = g.members.filter(m => {
        if (!m.guest) return passes(m)
        if (!passes({best_pct: m.host_pct ?? m.best_pct, best_run: m.host_run ?? m.best_run})) return false
        if (shown.has(keyOf(m))) return false
        shown.add(keyOf(m))
        return true
      })
      return members.length ? [{...g, scope, members}] : []
    })
  })
}
