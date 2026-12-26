export interface DefaultArea {
  name: string
  byteLimit: number
  // 영역과 함께 만들어 연결할 샘플 활동. 같은 이름의 활동이 이미 있으면 만들지도 연결하지도 않는다.
  activity: string
}

// 영역 추가 창에서 새 영역의 바이트 한도 기본값.
export const DEFAULT_BYTE_LIMIT = 1500

// 영역 관리 화면의 [기본 영역 추가]가 넣는 목록. 바이트 수는 NEIS 입력 한도 기준이다.
// 같은 이름의 영역이 이미 있으면 건너뛴다 — 사용자가 바꾼 바이트 수를 덮어쓰지 않는다.
export const DEFAULT_AREAS: DefaultArea[] = [
  { name: '자율활동', byteLimit: 1500, activity: '자율활동 - 학급자치회' },
  { name: '동아리활동', byteLimit: 1500, activity: '동아리활동 - 정규동아리' },
  { name: '진로활동', byteLimit: 1500, activity: '진로활동 - 진로탐색' },
  { name: '행동특성및종합의견', byteLimit: 900, activity: '행동특성및종합의견' },
  { name: '과목별세부능력특기사항', byteLimit: 1500, activity: '과목별세부능력특기사항 - 수행평가' },
]
