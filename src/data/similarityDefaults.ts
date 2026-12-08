/**
 * 유사도 검증 화면의 라디오 기본값(#59). 라디오는 늘 하나가 골라져 있어야 한다(빈 상태 없음).
 * 단위를 바꾸면 scopeMode·pool을 이 값으로 되돌린다.
 */
export const SIMILARITY_DEFAULTS = {
  /** Step 1: 'area'(영역 단위) | 'activity'(활동 단위) */
  unit: 'area',
  /** Step 2: 'all'(전체) | 'specific'(특정) */
  scopeMode: 'all',
  /** Step 2(활동 단위): 'separate'(활동마다 따로) | 'pooled'(고른 활동 전체 함께) */
  pool: 'separate',
} as const
