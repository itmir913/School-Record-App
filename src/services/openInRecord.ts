/**
 * "기록에서 열기" 단추의 공용 처리(유의어 점검·유사도 검증·학생 미리보기). 영역 선택과 셀 이동은 기록 화면이 한다 —
 * 여기서는 열 셀을 맡기고 화면만 옮긴다.
 */
export const NO_AREA_REASON = '이 학생이 배정된 영역에 이 활동이 없어 기록 화면에 칸이 없습니다.'

export const openCellTitle = (areaId: number | null, activityName: string): string =>
  areaId == null ? NO_AREA_REASON : `${activityName} 셀을 기록 화면에서 엽니다`

/** 기록 하나의 바로가기 단추. 영역마다 하나이고(열리는 영역 화면이 다르다), 영역이 없으면 꺼진 단추 하나다. */
export interface AreaChoice {
  id: number | null
  name: string
}

export const cellTargets = (areas: AreaChoice[]): AreaChoice[] =>
  areas.length ? areas : [{id: null, name: '영역 없음'}]

export const cellLabel = (area: AreaChoice, activityName: string): string => `${area.name} · ${activityName}`

export interface CellTarget {
  areaId: number | null
  activityId: number
  studentId: number
}

export function openInRecord(
  target: CellTarget,
  request: (cell: CellTarget) => void,
  navigate: (screen: 'record') => void,
): void {
  if (target.areaId == null) return
  request(target)
  navigate('record')
}
