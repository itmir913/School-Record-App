/**
 * 나이스(NEIS)에서 다운로드 받은 엑셀 양식의 정의 (#111).
 *
 * **양식마다 다른 것은 여기에만 적는다.** 해석 코드(`services/neisImport.ts`)에는 양식
 * 이름·머리글 이름·양식별 분기가 없다. 나이스가 열 이름을 바꾸거나 양식이 늘면 이
 * 파일만 고친다. 화면의 "나이스에서 다운로드 받은 엑셀" 안내도 이 목록을 그린다.
 *
 * 판별은 "한 번 들여다보기"다. 파일 1행이 `expectedHeaderRow`와 순서까지 같을 때만
 * 그 양식으로 본다. 다르면 나이스 파일이어도 일반 파일과 똑같이 다룬다(오류 없음).
 */

/** 엑셀 1행에 적힌 머리글 글자 그대로. 열 위치(A, B…)가 아니다. */
export type HeaderName = string

/** 값을 어느 머리글 칸에서 읽는가. 한 칸에 두 값이 있으면 나눠 읽는다(예: '1/3'). */
export type CellSource = HeaderName | { header: HeaderName; splitBy: string; takeIndex: number }

/** 이 양식을 자동으로 알아보는 화면. */
export type NeisFormScreen =
  | 'recordImport'    // 가져오기(Import) 섹션
  | 'studentRoster'   // 학생 일괄 추가·영역 학생 배정

export interface NeisExcelForm {
  /** 코드·테스트에서 가리키는 이름 */
  id: string
  /** 화면 안내·배너에 보이는 양식 이름 */
  displayName: string
  /** 나이스에서 내려받는 메뉴 경로 */
  neisMenuPath: string[]
  /** 이 양식을 알아보는 화면 */
  detectableIn: NeisFormScreen[]
  /** 판별용: 파일 1행 전체, 순서대로. 비교는 공백·줄바꿈·가운데점 표기를 맞춰서 한다. */
  expectedHeaderRow: HeaderName[]
  /** 학생을 찾는 칸 */
  student: {
    grade: CellSource
    classNum: CellSource
    number: CellSource
    nameHeader: HeaderName
  }
  /** 기록 없는 양식(출결)의 활동 이름 칸. 기록 양식은 `recordFields.activityNameHeader`를 쓴다(빠른 시작). */
  activityNameHeader?: HeaderName
  /** 빠른 시작이 제안할 바이트 수 제한을 가져올 기본 영역 이름(`DEFAULT_AREAS`의 name) */
  defaultAreaName: string
  /** 기록 양식만. detectableIn에 'recordImport'가 있으면 반드시 있다. */
  recordFields?: {
    /** 이 칸의 값이 활동 이름이다(표기 통일만 하고 글자는 바꾸지 않는다). */
    activityNameHeader: HeaderName
    /** 이 칸의 값이 기록 내용이다. */
    contentHeader: HeaderName
  }
}

/** 창체·행발 양식이 같은 꼴로 학생 칸을 둔다. */
const PLAIN_STUDENT = {grade: '학년', classNum: '반', number: '번호', nameHeader: '성명'}

export const NEIS_EXCEL_FORMS: NeisExcelForm[] = [
  {
    id: 'subject',
    defaultAreaName: '과목별세부능력특기사항',
    displayName: '과목별 세부능력 및 특기사항',
    neisMenuPath: ['교과담임', '성적', '성적처리', '과목별세부능력및특기사항', '과목 선택 후 [엑셀내려받기]'],
    detectableIn: ['recordImport', 'studentRoster'],
    expectedHeaderRow: [
      '학년도', '학기', '학년', '학생개인번호', '과목', '과목코드', '반/번호', '성명',
      '학적변동 구분', '세부능력 및 특기사항', '영재·발명교육 기록사항',
    ],
    // '반/번호'는 원적 학번(학적반/번호)이다. 수강반이 아니다.
    student: {
      grade: '학년',
      classNum: {header: '반/번호', splitBy: '/', takeIndex: 0},
      number: {header: '반/번호', splitBy: '/', takeIndex: 1},
      nameHeader: '성명',
    },
    recordFields: {activityNameHeader: '과목', contentHeader: '세부능력 및 특기사항'},
  },
  {
    id: 'autonomy',
    defaultAreaName: '자율활동',
    displayName: '자율·자치활동 특기사항',
    neisMenuPath: ['학급담임', '학생생활', '창의적체험활동', '자율자치활동(자율활동)관리', '학생부자료기록', '[엑셀내려받기]'],
    detectableIn: ['recordImport', 'studentRoster'],
    expectedHeaderRow: ['영역 구분', '학년도', '학년', '반', '번호', '학생개인번호', '성명', '특기사항'],
    student: PLAIN_STUDENT,
    recordFields: {activityNameHeader: '영역 구분', contentHeader: '특기사항'},
  },
  {
    id: 'career',
    defaultAreaName: '진로활동',
    displayName: '진로활동 특기사항',
    neisMenuPath: ['학급담임', '학생생활', '창의적체험활동', '진로활동관리', '학생부자료기록', '[엑셀내려받기]'],
    detectableIn: ['recordImport', 'studentRoster'],
    expectedHeaderRow: ['영역 구분', '학년도', '학년', '반', '번호', '학생개인번호', '성명', '특기사항', '희망분야'],
    student: PLAIN_STUDENT,
    recordFields: {activityNameHeader: '영역 구분', contentHeader: '특기사항'},
  },
  {
    id: 'behavior',
    defaultAreaName: '행동특성및종합의견',
    displayName: '행동특성 및 종합의견',
    neisMenuPath: ['학급담임', '학생생활', '행동특성및종합의견', '학생부자료기록', '학급 조회 후 [엑셀내려받기]'],
    detectableIn: ['recordImport', 'studentRoster'],
    expectedHeaderRow: ['영역 구분', '학년도', '학년', '반', '번호', '학생개인번호', '성명', '행동특성 및 종합의견'],
    student: PLAIN_STUDENT,
    recordFields: {activityNameHeader: '영역 구분', contentHeader: '행동특성 및 종합의견'},
  },
  {
    id: 'club',
    defaultAreaName: '동아리활동',
    displayName: '동아리활동 특기사항',
    neisMenuPath: ['동아리담임', '학생생활', '창의적체험활동', '동아리활동관리', '학생부자료기록', '[엑셀내려받기]'],
    detectableIn: ['recordImport', 'studentRoster'],
    expectedHeaderRow: [
      '영역 구분', '학년도', '학년', '학과', '반', '번호', '동아리활동 부서명', '학생개인번호', '성명', '특기사항',
    ],
    student: PLAIN_STUDENT,
    // 부서가 달라도 한 활동이다('영역 구분' 값 그대로).
    recordFields: {activityNameHeader: '영역 구분', contentHeader: '특기사항'},
  },
  {
    id: 'attendance',
    defaultAreaName: '과목별세부능력특기사항',
    displayName: '과목별 출결현황',
    neisMenuPath: ['교과담임', '학적', '출결현황및통계', '과목별출결현황', '과목 선택 후 [엑셀다운로드]'],
    // 학생 명단 전용. 가져오기에서는 알아보지 않는다(일반 파일로 간다).
    detectableIn: ['studentRoster'],
    expectedHeaderRow: [
      '과목명', '학년', '반', '번호', '성명', '총 수업시수(학점당시수)', '현재 수업시수', '출석시수', '결과시수',
      '현재 수업시수 기준 충족 여부', '이수기준 충족 여부',
    ],
    student: PLAIN_STUDENT,
    activityNameHeader: '과목명',
  },
]
