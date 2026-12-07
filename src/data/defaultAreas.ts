export interface DefaultArea {
  name: string
  byteLimit: number
}

// 영역 관리 화면의 [기본 영역 추가]가 넣는 목록. 바이트 수는 NEIS 입력 한도 기준이다.
// 같은 이름의 영역이 이미 있으면 건너뛴다 — 사용자가 바꾼 바이트 수를 덮어쓰지 않는다.
export const DEFAULT_AREAS: DefaultArea[] = [
  { name: '자율활동', byteLimit: 1500 },
  { name: '동아리활동', byteLimit: 1500 },
  { name: '진로활동', byteLimit: 1500 },
  { name: '행동특성및종합의견', byteLimit: 900 },
  { name: '과목별세부능력특기사항', byteLimit: 1500 },
]
