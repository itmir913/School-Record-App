/** 유사도 결과를 두 슬라이더 기준으로 거른다. 계산은 Rust가 끝냈고 여기서는 보일 것만 고른다. */
export interface Scored {
  /** 그 기록이 모든 상대와 낸 가장 높은 값. 대표와의 점수가 아니다(#133 F1). */
  best_pct: number
  best_run: number
}

/**
 * 유사도 기준이나 연속 일치 기준 중 하나를 넘는 그룹원만 남긴다. 남은 그룹원이 없어도 대표가 넘으면
 * 그룹을 남긴다 — 비슷한 상대가 있는 기록은 어떤 슬라이더 값에서도 사라지면 안 된다.
 */
export function filterGroups<M extends Scored, G extends {rep: Scored, members: M[]}, S extends {groups: G[]}>(
    scopes: S[], threshold: number, runMin: number) {
  const passes = (e: Scored) => e.best_pct >= threshold || e.best_run >= runMin
  return scopes.flatMap(scope => scope.groups
      .map(g => ({...g, scope, members: g.members.filter(passes)}))
      .filter(g => g.members.length > 0 || passes(g.rep)))
}
