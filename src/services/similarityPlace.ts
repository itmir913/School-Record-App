/**
 * 유사도 결과에 적는 위치 문구. 영역 단위는 영역 이름, 활동 단위는 "영역, 영역 · 활동"(영역이 없으면 활동 이름만),
 * 모아 비교의 범위 제목은 범위 이름("선택한 활동 전체") 그대로다.
 */
type Unit = 'area' | 'activity'

interface Scope {
  name: string
  areas: string[]
}

interface Entry {
  student: {areas: {name: string}[]}
  parts: {activity_name: string}[]
}

const join = (areas: string[], name: string) => areas.length ? `${areas.join(', ')} · ${name}` : name

/** 범위 제목(어디끼리 비교했나). */
export function scopePlace(scope: Scope, unit: Unit, pooled: boolean): string {
  if (unit === 'area' || pooled) return scope.name
  return join(scope.areas, scope.name)
}

/** 기록 하나의 위치. 활동 단위는 그 학생이 배정된 영역만 적는다. */
export function entryPlace(scope: Scope, entry: Entry, unit: Unit, pooled: boolean): string {
  if (unit === 'area') return scope.name
  return join(entry.student.areas.map(a => a.name), pooled && entry.parts[0] ? entry.parts[0].activity_name : scope.name)
}
