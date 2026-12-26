import {describe, expect, it} from 'vitest'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'
import {
  activeNeisConflicts,
  buildRoster,
  collectImportRecords,
  detectImportColumns,
  detectRosterColumns,
  formatDuplicates,
  formatExcluded,
  importActivityColumns,
  importColumnProblems,
  isAllMapped,
  mergeRows,
  NO_VALID_STUDENTS,
  parseRoster,
  readImportTable,
  readRosterTable,
  requireNames,
  resolveNames,
  rosterColumnProblems,
  rosterFromFile,
  rosterIdMode,
  rosterPreviewCells,
  studentExclusionsToRows,
  studentIdPreview,
  unusedRosterFields,
  type ImportCollectParams,
  type ImportColumns,
  type RosterColumns,
  type RosterRow,
} from './roster'

// 통일 규칙(docs/plans/roster-service.md "결정됨")을 고정한다. 화면마다 따로 있던 해석은
// 커밋 1에서 특성 테스트로 고정했고, 커밋 2에서 이 공용 함수로 합치며 기대값을 결정대로 바꿨다.

const form = (id: string) => NEIS_EXCEL_FORMS.find(f => f.id === id)!
const FAKE_ID = '0000000001' // 실재할 수 없는 학생개인번호
const autonomyHeader = () => form('autonomy').expectedHeaderRow
const autonomyRow = (n: number, name = `학생${n}`, content = `내용${n}`, activity = '자율·자치활동_특기사항') =>
    [activity, '2026', '3', '6', String(n), FAKE_ID, name, content]

const SKIP = -1
const COLS: RosterColumns = {grade: 0, classNum: 1, number: 2, name: 3, studentId: null}
const SID: RosterColumns = {grade: null, classNum: null, number: null, name: 1, studentId: 0}
const table = (rows: unknown[][], first = 2) => ({rows, rowNumbers: rows.map((_, i) => first + i)})

// ── 열 ───────────────────────────────────────────────────────

describe('detectRosterColumns', () => {
  it('별칭·공백·대소문자를 맞추고, 같은 필드에 맞는 열이 여럿이면 왼쪽 열', () => {
    expect(detectRosterColumns([' 학년 ', 'CLASS', '번호', '성명', '이름'])).toEqual({
      grade: 0, classNum: 1, number: 2, name: 3, studentId: null,
    })
  })

  it('학번 열도 모든 화면이 같은 표로 알아본다', () => {
    expect(detectRosterColumns(['학번', '이름']).studentId).toBe(0)
  })
})

describe('rosterIdMode', () => {
  it('학번 열만 있고 학년·반·번호 열이 하나도 없으면 학번 방식', () => {
    expect(rosterIdMode(SID)).toBe('studentId')
  })

  it('학번과 학년·반·번호가 함께 있으면 학년·반·번호가 우선(일부만 있어도)', () => {
    expect(rosterIdMode({...SID, grade: 2})).toBe('fields')
  })
})

describe('rosterColumnProblems / isAllMapped', () => {
  it('빠진 필수 열을 한국어로', () => {
    expect(rosterColumnProblems({...COLS, number: null, name: null}).missing).toEqual(['번호', '이름'])
    expect(isAllMapped({...COLS, name: null})).toBe(false)
  })

  it('{학번, 이름}이면 완전하다', () => {
    expect(rosterColumnProblems(SID)).toEqual({missing: [], reused: []})
    expect(isAllMapped(SID)).toBe(true)
  })

  it('학번 열이 있어도 학년·반·번호 중 일부만 있으면 빠진 열을 안내한다', () => {
    expect(rosterColumnProblems({...SID, grade: 2}).missing).toEqual(['반', '번호'])
  })

  it('같은 열을 두 필드에 지정하면 reused', () => {
    expect(rosterColumnProblems({...COLS, name: 0}).reused).toEqual(['학년', '이름'])
  })
})

// ── 행 ───────────────────────────────────────────────────────

describe('parseRoster', () => {
  it('값을 정수로 읽고 이름은 앞뒤 공백을 지운다. 행 번호는 파일 그대로', () => {
    const r = parseRoster(table([['1', '2', '3', ' 가 ']], 5), COLS)
    expect(r.rows).toEqual([{grade: 1, classNum: 2, number: 3, name: '가', fileRow: 5, cells: ['1', '2', '3', ' 가 ']}])
    expect(r.excluded).toEqual([])
  })

  it('Number 특이값은 현행대로 통과한다(후속에서 고친다)', () => {
    const r = parseRoster(table([['1e0', '0x1', ' 1 ', '가']]), COLS)
    expect(r.rows.map(x => [x.grade, x.classNum, x.number])).toEqual([[1, 1, 1]])
  })

  it('칸마다 사유를 모아 제외한다', () => {
    const r = parseRoster(table([['0', '1반', '1.5', '가'], ['-1', '1', '3번', '나'], ['', '1', '1', '다']]), COLS)
    expect(r.rows).toEqual([])
    expect(r.excluded).toEqual([
      {fileRow: 2, issues: ['gradeInvalid', 'classInvalid', 'numberInvalid']},
      {fileRow: 3, issues: ['gradeInvalid', 'numberInvalid']},
      {fileRow: 4, issues: ['gradeInvalid']},
    ])
  })

  it('모든 칸이 빈 행만 조용히 건너뛰고, 비고만 있는 행은 제외로 보인다', () => {
    const r = parseRoster(table([['', ' ', null], ['', '', '', '', '비고'], ['1', '1', '1', '가']]), COLS)
    expect(r.excluded).toEqual([{fileRow: 3, issues: ['gradeInvalid', 'classInvalid', 'numberInvalid']}])
    expect(r.rows.map(x => x.fileRow)).toEqual([4])
  })

  it('빈 이름은 제외하지 않고 빈 값으로 돌려준다', () => {
    expect(parseRoster(table([['1', '1', '1', '  ']]), COLS).rows[0].name).toBe('')
    expect(parseRoster(table([['1', '1', '1']]), {...COLS, name: null}).rows[0].name).toBe('')
  })

  it('학번 방식: 형식을 못 읽거나 0이 나오면 제외', () => {
    const r = parseRoster(table([['10203', '가'], ['1-02-03', '나'], ['0101', '다'], ['123', '라']]), SID)
    expect(r.rows.map(x => [x.grade, x.classNum, x.number])).toEqual([[1, 2, 3], [1, 2, 3]])
    expect(r.excluded).toEqual([
      {fileRow: 4, issues: ['gradeInvalid']},
      {fileRow: 5, issues: ['studentIdUnreadable']},
    ])
  })

  it('식별 열이 지정되지 않으면 조용히 넘어가지 않고 오류', () => {
    expect(() => parseRoster(table([['1']]), {...COLS, number: null})).toThrow()
  })
})

const row = (number: number, name: string, fileRow: number): RosterRow =>
    ({grade: 1, classNum: 1, number, name, fileRow, cells: []})

describe('resolveNames', () => {
  it('같은 학생의 이름 있는 행이 한 이름뿐이면 빈 이름 행에 채운다(행 순서 무관)', () => {
    expect(resolveNames([row(1, '', 2), row(1, '가', 3)]).map(r => r.name)).toEqual(['가', '가'])
  })

  it('서로 다른 이름이 있으면 그대로 둔다', () => {
    expect(resolveNames([row(1, '', 2), row(1, '가', 3), row(1, '나', 4)]).map(r => r.name)).toEqual(['', '가', '나'])
  })
})

describe('mergeRows', () => {
  it('쓰는 값이 같으면 하나로 치고 행 번호를 모두 남긴다', () => {
    const r = mergeRows([row(1, '가', 2), row(2, '나', 3), row(1, '가', 5)], x => `${x.number}`, x => x.name)
    expect(r.conflicts).toEqual([])
    expect(r.rows.map(x => [x.number, x.fileRows])).toEqual([[1, [2, 5]], [2, [3]]])
  })

  it('하나라도 다르면 결과에서 빼고 행 번호와 함께 충돌로', () => {
    const r = mergeRows([row(1, '가', 2), row(1, '나', 7)], x => `${x.number}`, x => x.name, () => '1학년 1반 1번')
    expect(r.rows).toEqual([])
    expect(r.conflicts).toEqual([{key: '1', label: '1학년 1반 1번', fileRows: [2, 7]}])
  })

  it('이미 여러 행을 가진 항목은 그 행 번호를 모두 잇는다', () => {
    const r = mergeRows([{fileRow: 4, fileRows: [4, 9]}, {fileRow: 6}], () => 'k', () => 'v')
    expect(r.rows[0].fileRows).toEqual([4, 6, 9])
  })
})

describe('requireNames', () => {
  it('이름이 없는 학생을 빼고 그 학생의 모든 행 번호를 제외로', () => {
    const r = requireNames([{...row(1, '', 2), fileRows: [2, 6]}, {...row(2, '나', 3), fileRows: [3]}])
    expect(r.rows.map(x => x.name)).toEqual(['나'])
    expect(r.excluded).toEqual([{fileRow: 2, issues: ['nameEmpty']}, {fileRow: 6, issues: ['nameEmpty']}])
  })
})

describe('buildRoster', () => {
  it('같은 학생의 빈 이름 행 + 이름 있는 행 → 이름 있는 학생 한 명(제외·충돌 없음)', () => {
    for (const rows of [[['1', '1', '1', ''], ['1', '1', '1', '가']], [['1', '1', '1', '가'], ['1', '1', '1', '']]]) {
      const r = buildRoster(table(rows), COLS)
      expect(r.students.map(s => [s.name, s.fileRows])).toEqual([['가', [2, 3]]])
      expect(r.excluded).toEqual([])
      expect(r.conflicts).toEqual([])
    }
  })

  it('같은 학번·같은 이름(앞뒤 공백 무시)은 하나', () => {
    const r = buildRoster(table([['1', '1', '1', '가'], ['1', '1', '1', ' 가 ']]), COLS)
    expect(r.students).toHaveLength(1)
  })

  it('같은 학생의 서로 다른 이름 → 행 번호가 든 충돌', () => {
    const r = buildRoster(table([['1', '1', '1', '가'], ['1', '1', '2', '나'], ['1', '1', '1', '다']]), COLS)
    expect(r.conflicts).toEqual([{key: '1-1-1', label: '1학년 1반 1번', fileRows: [2, 4]}])
    expect(r.students.map(s => s.name)).toEqual(['나'])
  })

  it('이름이 어디에도 없는 학생은 제외(이름 없음)', () => {
    const r = buildRoster(table([['1', '1', '1', ''], ['0', '1', '2', '나'], ['1', '1', '1', ' ']]), COLS)
    expect(r.students).toEqual([])
    expect(r.excluded).toEqual([
      {fileRow: 2, issues: ['nameEmpty']},
      {fileRow: 3, issues: ['gradeInvalid']},
      {fileRow: 4, issues: ['nameEmpty']},
    ])
  })

  it('학번 한 열도 읽는다', () => {
    const r = buildRoster(table([['10203', '가']]), SID)
    expect(r.students.map(s => [s.grade, s.classNum, s.number, s.name])).toEqual([[1, 2, 3, '가']])
  })
})

// ── 안내 문구 ──────────────────────────────────────────────────

describe('formatExcluded', () => {
  it('행 번호 순, 다섯 행까지 보이고 나머지는 외 N행', () => {
    const ex = [8, 2, 3, 4, 5, 6, 7].map(fileRow => ({fileRow, issues: ['gradeInvalid' as const]}))
    ex.push({fileRow: 9, issues: ['activityNameEmpty']})
    expect(formatExcluded(ex)).toBe('2행(학년 오류), 3행(학년 오류), 4행(학년 오류), 5행(학년 오류), 6행(학년 오류) 외 3행')
  })

  it('한 행의 사유를 모두 보인다. 제외가 없으면 빈 문자열', () => {
    expect(formatExcluded([{fileRow: 4, issues: ['gradeInvalid', 'nameEmpty']}])).toBe('4행(학년 오류, 이름 없음)')
    expect(formatExcluded([])).toBe('')
  })

  it('나이스 변환 사유와 새 학생 이름 없음 사유', () => {
    expect(formatExcluded([
      {fileRow: 3, issues: ['identityUnreadable']},
      {fileRow: 4, issues: ['activityNameEmpty']},
      ...studentExclusionsToRows([{rows: [5, 7], reason: 'newStudentNameEmpty'}]),
    ])).toBe('3행(학년·반·번호를 읽을 수 없음), 4행(활동 이름 칸이 빔), 5행(새 학생인데 이름이 없음), 7행(새 학생인데 이름이 없음)')
  })
})

describe('formatDuplicates', () => {
  it('Rust 거부 문구와 같은 꼴', () => {
    expect(formatDuplicates([{key: 'k', label: '1학년 1반 1번 · 봉사', fileRows: [3, 7]}], 'record'))
        .toBe('파일 안에 같은 학생·같은 활동의 내용이 서로 다른 행이 있습니다: 1학년 1반 1번 · 봉사(3행, 7행). 한 줄만 남기고 다시 시도해주세요.')
    expect(formatDuplicates([{key: 'k', label: '1학년 1반 1번', fileRows: [2, 4]}], 'roster'))
        .toBe('파일 안에 같은 학번인데 이름이 서로 다른 행이 있습니다: 1학년 1반 1번(2행, 4행). 한 줄만 남기고 다시 시도해주세요.')
  })
})

// ── 명단 파일 ─────────────────────────────────────────────────

describe('readRosterTable', () => {
  it('일반 파일: 빈 행도 남기고 파일 행 번호를 준다. 머리글은 앞뒤 공백을 지운다', () => {
    const r = readRosterTable([[' 학년 ', '반', '번호', '성명'], ['1', '1', '1', '가'], ['', '', '', '']], 3)
    expect(r.neisForm).toBeNull()
    expect(r.headers).toEqual(['학년', '반', '번호', '성명'])
    expect(r.rows).toHaveLength(2)
    expect(r.rowNumbers).toEqual([4, 5])
    expect(r.cols).toEqual(COLS)
  })

  it('일반 파일: 못 찾은 열은 null', () => {
    expect(readRosterTable([['학년', '반', '이름']], 1).cols).toEqual({grade: 0, classNum: 1, number: null, name: 2, studentId: null})
  })

  it('나이스 양식: 4열 표와 파일 행 번호, 네 값이 같은 행은 첫 행만', () => {
    const r = readRosterTable([autonomyHeader(), autonomyRow(1), [], autonomyRow(1, '학생1', '다른 내용'), autonomyRow(2)], 1)
    expect(r.neisForm?.id).toBe('autonomy')
    expect(r.rows).toEqual([['3', '6', '1', '학생1'], ['3', '6', '2', '학생2']])
    expect(r.rowNumbers).toEqual([2, 5])
    expect(r.cols).toEqual(COLS)
  })
})

describe('rosterFromFile', () => {
  it('못 찾은 열이 있으면 오류(수동 지정은 커밋 3)', () => {
    expect(rosterFromFile([['학년', '반', '비고'], ['1', '1', 'x']], 1)).toEqual({
      error: '열 자동 감지 실패: [번호, 이름] 열을 찾을 수 없습니다. 샘플 파일 양식을 확인해 주세요.',
    })
  })

  it('학생과 제외 행(파일 행 번호 + 사유)을 돌려준다', () => {
    const r = rosterFromFile([
      ['학년', '반', '번호', '이름', '비고'],
      ['1', '1', '1', ' 가 '],
      ['', '', '', '', '비고만'],
      ['1', '1', '2', ''],
      ['1', '1반', '3', '다'],
      ['1e0', '0x1', ' 4 ', '라'],
    ], 1)
    if (r.error !== null) throw new Error(r.error)
    expect(r.students.map(s => [s.number, s.name])).toEqual([[1, '가'], [4, '라']])
    expect(formatExcluded(r.excluded)).toBe('3행(학년 오류, 반 오류, 번호 오류), 4행(이름 없음), 5행(반 오류)')
  })

  it('같은 학번에 이름이 다르면 오류로 막는다(아무것도 저장하지 않게)', () => {
    expect(rosterFromFile([['학년', '반', '번호', '이름'], ['1', '1', '1', '가'], ['1', '1', '1', '나']], 1).error)
        .toBe('파일 안에 같은 학번인데 이름이 서로 다른 행이 있습니다: 1학년 1반 1번(2행, 3행). 한 줄만 남기고 다시 시도해주세요.')
  })

  it('남는 학생이 없으면 오류와 제외 행', () => {
    expect(rosterFromFile([['학년', '반', '번호', '이름'], ['1', '1', '1', '']], 1)).toEqual({
      error: `${NO_VALID_STUDENTS} 제외한 행: 2행(이름 없음)`,
    })
    expect(rosterFromFile([autonomyHeader()], 1)).toEqual({error: NO_VALID_STUDENTS})
  })

  it('나이스 양식: 네 값이 같은 행은 하나, 이름이 빈 학생은 제외', () => {
    const r = rosterFromFile([autonomyHeader(), autonomyRow(1), autonomyRow(1, '학생1', '다른 내용'), autonomyRow(2, '')], 1)
    if (r.error !== null) throw new Error(r.error)
    expect(r.students.map(s => [s.number, s.name, s.fileRows])).toEqual([[1, '학생1', [2]]])
    expect(r.excluded).toEqual([{fileRow: 4, issues: ['nameEmpty']}])
  })

  it('학번 한 열 파일도 읽는다', () => {
    const r = rosterFromFile([['학번', '성명'], ['10203', '가']], 1)
    if (r.error !== null) throw new Error(r.error)
    expect(r.students.map(s => [s.grade, s.classNum, s.number])).toEqual([[1, 2, 3]])
  })
})

// ── 기록 가져오기 ─────────────────────────────────────────────

describe('detectImportColumns', () => {
  it('학생 열과 기록 열을 함께 인식한다', () => {
    const {cols, idMode} = detectImportColumns(['학년', '반', '번호', '이름', '활동명', '활동내용'])
    expect(cols).toEqual({grade: 0, classNum: 1, number: 2, name: 3, studentId: null, activityName: 4, activityContent: 5})
    expect(idMode).toBe('fields')
  })

  it('학번 열만 있고 학년·반·번호 열이 하나도 없으면 학번 방식', () => {
    expect(detectImportColumns(['학번', '이름', '활동명', '내용']).idMode).toBe('studentId')
  })

  it('학번과 학년·반·번호 중 하나라도 있으면 학년·반·번호 방식', () => {
    const r = detectImportColumns(['학번', '학년', '이름'])
    expect(r.idMode).toBe('fields')
    expect(r.cols.studentId).toBe(0)
    expect(r.cols.grade).toBe(1)
  })
})

const FIELDS: ImportColumns = {grade: 0, classNum: 1, number: 2, name: 3, studentId: null, activityName: 4, activityContent: 5}

describe('importColumnProblems', () => {
  it('이름은 선택, A타입은 활동 열이 필수', () => {
    expect(importColumnProblems({...FIELDS, name: null, activityContent: null}, 'fields', 'A').missing).toEqual(['활동내용'])
    expect(importColumnProblems({...FIELDS, activityContent: null}, 'fields', 'B').missing).toEqual([])
  })

  it('식별 방식에 따라 학번 열 또는 학년·반·번호 열을 본다', () => {
    expect(importColumnProblems(FIELDS, 'studentId', 'B').missing).toEqual(['학번'])
  })

  it('같은 열을 두 필드에 지정하면 reused(활동 열 포함)', () => {
    expect(importColumnProblems({...FIELDS, activityContent: 4}, 'fields', 'A').reused).toEqual(['활동명', '활동내용'])
  })
})

describe('readImportTable', () => {
  it('일반 파일: 모든 칸이 빈 행만 빼고 파일 행 번호를 함께 둔다', () => {
    const r = readImportTable([[' 학년 ', '반', '번호', '이름', '활동'], ['1', '1', '1', '가', 'x'], ['', ' ', null], ['', '', '', '', '비고']], 1)
    expect(r.neisForm).toBeNull()
    expect(r.table!.headers).toEqual(['학년', '반', '번호', '이름', '활동'])
    expect(r.table!.rows).toEqual([['1', '1', '1', '가', 'x'], ['', '', '', '', '비고']])
    expect(r.table!.rowNumbers).toEqual([2, 4])
    expect(r.table!.cellRows).toBeNull()
  })

  it('나이스 기록 양식: B타입 표와 고정 열, 뺀 행은 제외 안내로', () => {
    const bad = autonomyRow(2)
    bad[4] = 'x'
    const r = readImportTable([autonomyHeader(), autonomyRow(1), bad], 1)
    expect(r.neisForm?.id).toBe('autonomy')
    expect(r.neisExcluded).toEqual([{fileRow: 3, issues: ['identityUnreadable']}])
    expect(r.table!.headers).toEqual(['학년', '반', '번호', '이름', '자율·자치활동_특기사항'])
    expect(r.table!.cols).toEqual({...COLS, activityName: null, activityContent: null})
    expect(r.table!.idMode).toBe('fields')
    expect(r.table!.rowNumbers).toEqual([2])
  })

  it('나이스 양식인데 남는 행이 없으면 표 없이 제외만', () => {
    const bad = autonomyRow(1)
    bad[2] = ''
    const r = readImportTable([autonomyHeader(), bad], 1)
    expect(r.table).toBeNull()
    expect(r.neisExcluded).toEqual([{fileRow: 2, issues: ['identityUnreadable']}])
  })

  it('나이스: 같은 학생·같은 활동은 내용이 같으면 하나, 다르면 충돌', () => {
    const same = readImportTable([autonomyHeader(), autonomyRow(1), autonomyRow(1), autonomyRow(2)], 1)
    expect(same.neisConflicts).toEqual([])
    expect(same.table!.rows).toEqual([['3', '6', '1', '학생1', '내용1'], ['3', '6', '2', '학생2', '내용2']])
    expect(same.table!.cellRows![0][4]).toEqual([2, 3])

    const diff = readImportTable([autonomyHeader(), autonomyRow(1), autonomyRow(1, '학생1', '다른')], 1)
    expect(diff.neisConflicts.map(c => c.fileRows)).toEqual([[2, 3]])
  })
})

describe('studentIdPreview', () => {
  it('열이 없으면 빈 목록', () => {
    expect(studentIdPreview([['1101']], null)).toEqual([])
  })

  it('해석 결과와 오류 표시', () => {
    expect(studentIdPreview([['1101'], ['0101'], ['x']], 0)).toEqual([
      {raw: '1101', grade: 1, classNum: 1, number: 1, error: false},
      {raw: '0101', grade: 0, classNum: 1, number: 1, error: true},
      {raw: 'x', grade: '?', classNum: '?', number: '?', error: true},
    ])
  })
})

describe('collectImportRecords', () => {
  const base = (rows: unknown[][], over: Partial<ImportCollectParams> = {}): ImportCollectParams => ({
    fileType: 'A', table: {...table(rows), cellRows: null}, cols: FIELDS, idMode: 'fields', activityCols: [],
    matchMap: {}, skipActivity: SKIP, keepEmptyContent: false, ...over,
  })

  it('A타입: 못 읽은 행·활동 이름이 빈 행은 제외(행 번호 + 사유), 내용이 빈 행과 가져오지 않는 활동은 건너뛴다', () => {
    const r = collectImportRecords(base([
      ['1', '1', '1', ' 가 ', '봉사', '내용1'],
      ['x', '1', '2', '나', '봉사', '내용2'],
      ['1', '1', '3', '다', '', '내용3'],
      ['1', '1', '4', '라', '봉사', '  '],
      ['1', '1', '5', '마', '독서', '내용5'],
      ['1', '1', '6', '바', '모름', '내용6'],
    ], {matchMap: {봉사: 7, 독서: SKIP}}))
    expect(r.excluded).toEqual([
      {fileRow: 3, issues: ['gradeInvalid']},
      {fileRow: 4, issues: ['activityNameEmpty']},
    ])
    expect(r.records).toEqual([{
      grade: 1, class_num: 1, number: 1, name: '가', activity_id: 7, activity_name: '봉사',
      content: '내용1', rows: [2], previewKey: '1-1-1|id:7',
    }])
  })

  it('읽을 수 있는 모든 행의 이름을 names로 모은다(기록이 되지 않는 행 포함)', () => {
    const r = collectImportRecords(base([
      ['1', '1', '1', '가', '봉사', '내용'],
      ['1', '1', '2', '나', '독서', '내용'],
      ['1', '1', '3', ' ', '봉사', '내용'],
    ], {matchMap: {봉사: 7, 독서: SKIP}}))
    expect(r.names).toEqual([
      {grade: 1, class_num: 1, number: 1, name: '가', row: 2},
      {grade: 1, class_num: 1, number: 2, name: '나', row: 3},
    ])
    expect(r.records.find(x => x.number === 3)!.name).toBeNull()
  })

  it('이름 열이 없으면 이름은 null', () => {
    const r = collectImportRecords(base([['1', '1', '1', '가', '봉사', '내용']], {cols: {...FIELDS, name: null}, matchMap: {봉사: 7}}))
    expect(r.records[0].name).toBeNull()
    expect(r.names).toEqual([])
  })

  it('같은 학생·같은 활동: 내용이 같으면 하나(행 번호 모두), 다르면 충돌로 빼고 알린다', () => {
    const r = collectImportRecords(base([
      ['1', '1', '1', '가', '봉사', '같음'],
      ['1', '1', '1', '가', '봉사', '같음'],
      ['1', '1', '2', '나', '봉사', '앞'],
      ['1', '1', '2', '나', '봉사', '뒤'],
    ], {matchMap: {봉사: 7}}))
    expect(r.records.map(x => [x.number, x.rows])).toEqual([[1, [2, 3]]])
    expect(r.conflicts).toEqual([{key: '1-1-2|id:7', label: '1학년 1반 2번 · 봉사', fileRows: [4, 5]}])
  })

  it('두 활동명이 한 기존 활동에 연결되면 같은 대상으로 본다', () => {
    const r = collectImportRecords(base([
      ['1', '1', '1', '가', '봉사', 'a'],
      ['1', '1', '1', '가', '봉사활동', 'b'],
    ], {matchMap: {봉사: 7, 봉사활동: 7}}))
    expect(r.conflicts.map(c => c.fileRows)).toEqual([[2, 3]])
  })

  it('충돌 안내의 활동 이름은 연결한 활동의 이름이다(기존 활동은 DB 이름, Rust 문구와 같다)', () => {
    const b = (over: Partial<ImportCollectParams>) => base([['1', '1', '2', '이두리', '값1', '값2']], {
      fileType: 'B', cols: {...FIELDS, activityName: null, activityContent: null},
      activityCols: [{name: '자율', index: 4}, {name: '봉사', index: 5}], ...over,
    })
    const existing = collectImportRecords(b({matchMap: {자율: 7, 봉사: 7}, activityNames: {7: '자율활동'}}))
    expect(existing.conflicts.map(c => c.label)).toEqual(['1학년 1반 2번 · 자율활동'])
    // 새 활동은 만들 이름(파일 열 이름) 그대로다.
    const fresh = collectImportRecords(b({
      activityCols: [{name: '새', index: 4}, {name: '새', index: 5}], matchMap: {새: 0},
    }))
    expect(fresh.conflicts.map(c => c.label)).toEqual(['1학년 1반 2번 · 새'])
  })

  it('새 활동은 활동 이름으로 키를 만든다(서로 다른 새 활동은 충돌 아님)', () => {
    const r = collectImportRecords(base([['1', '1', '1', '가', '새1', 'a'], ['1', '1', '1', '가', '새2', 'b']], {matchMap: {새1: 0, 새2: 0}}))
    expect(r.records.map(x => x.previewKey)).toEqual(['1-1-1|new:새1', '1-1-1|new:새2'])
    expect(r.conflicts).toEqual([])
  })

  it('한 파일의 표기만 다른 두 새 활동 이름은 새 활동 하나가 된다(이름은 처음 나온 표기)', () => {
    const r = collectImportRecords(base([
      ['1', '1', '1', '가', '자율·자치', 'a'],
      ['1', '1', '2', '나', '자율ㆍ자치', 'b'],
    ], {matchMap: {'자율·자치': 0, '자율ㆍ자치': 0}}))
    expect(r.records.map(x => x.activity_name)).toEqual(['자율·자치', '자율·자치'])
    expect(r.records.map(x => x.previewKey)).toEqual(['1-1-1|new:자율·자치', '1-1-2|new:자율·자치'])
  })

  it('같은 학생의 표기만 다른 새 활동 내용이 다르면 충돌', () => {
    const nfd = '봉사'.normalize('NFD')
    const r = collectImportRecords(base([
      ['1', '1', '1', '가', '봉사', 'a'],
      ['1', '1', '1', '가', nfd, 'b'],
    ], {matchMap: {봉사: 0, [nfd]: 0}}))
    expect(r.records).toEqual([])
    expect(r.conflicts.map(c => [c.label, c.fileRows])).toEqual([['1학년 1반 1번 · 봉사', [2, 3]]])
  })

  it('공백뿐인 칸(U+0085 포함)은 A·B타입에서 건너뛴다', () => {
    const a = collectImportRecords(base([
      ['1', '1', '1', '가', '봉사', '\u0085'],
      ['1', '1', '2', '나', '봉사', ' \u0085\n'],
    ], {matchMap: {봉사: 7}}))
    expect(a.records).toEqual([])
    const b = collectImportRecords(base([['1', '1', '1', '가', '\u0085', '내용']], {
      fileType: 'B', cols: {...FIELDS, activityName: null, activityContent: null},
      activityCols: [{name: '봉사', index: 4}, {name: '독서', index: 5}],
      matchMap: {봉사: 7, 독서: 8},
    }))
    expect(b.records.map(x => x.activity_name)).toEqual(['독서'])
  })

  it('나이스: 공백뿐인 칸은 빈 기록(\'\')으로 넣는다', () => {
    const r = collectImportRecords(base([['1', '1', '1', '가', '\u0085 ']], {
      fileType: 'B', cols: {...FIELDS, activityName: null, activityContent: null},
      activityCols: [{name: '봉사', index: 4}], matchMap: {봉사: 7}, keepEmptyContent: true,
    }))
    expect(r.records.map(x => x.content)).toEqual([''])
  })

  it('B타입: 빈 칸은 건너뛰고, 나이스면 빈 칸도 넣는다', () => {
    const params = base([['1', '1', '1', '가', '내용', '']], {
      fileType: 'B', cols: {...FIELDS, activityName: null, activityContent: null},
      activityCols: [{name: '봉사', index: 4}, {name: '독서', index: 5}],
      matchMap: {봉사: 7, 독서: 8},
    })
    expect(collectImportRecords(params).records.map(x => x.activity_name)).toEqual(['봉사'])
    expect(collectImportRecords({...params, keepEmptyContent: true}).records.map(x => x.activity_name)).toEqual(['봉사', '독서'])
  })

  it('B타입: 같은 이름 머리글이 두 열이고 내용이 다르면 충돌', () => {
    const r = collectImportRecords(base([['1', '1', '1', '가', '앞', '뒤']], {
      fileType: 'B', cols: {...FIELDS, activityName: null, activityContent: null},
      activityCols: [{name: '봉사', index: 4}, {name: '봉사', index: 5}],
      matchMap: {봉사: 7},
    }))
    expect(r.records).toEqual([])
    expect(r.conflicts.map(c => c.fileRows)).toEqual([[2]])
  })

  it('나이스: 칸의 원본 행 번호를 쓰고, 그 학생의 행이 없던 칸은 기록을 만들지 않는다', () => {
    const t = readImportTable([
      autonomyHeader(),
      autonomyRow(1, '학생1', '가'),
      autonomyRow(2, '학생2', '나', '다른활동'),
      autonomyRow(1, '학생1', '가'),
    ], 1)
    const r = collectImportRecords({
      fileType: 'B', table: t.table!, cols: t.table!.cols, idMode: 'fields',
      activityCols: [{name: '자율·자치활동_특기사항', index: 4}, {name: '다른활동', index: 5}],
      matchMap: {'자율·자치활동_특기사항': 7, 다른활동: 8}, skipActivity: SKIP, keepEmptyContent: true,
      neisNames: t.neisNames,
    })
    expect(r.records.map(x => [x.number, x.activity_id, x.rows])).toEqual([[1, 7, [2, 4]], [2, 8, [3]]])
    expect(r.names.map(n => n.row)).toEqual([2, 3, 4])
  })

  it('학번 방식(A타입)', () => {
    const r = collectImportRecords(base([['10203', '가', '봉사', '내용'], ['0101', '나', '봉사', '내용']], {
      idMode: 'studentId',
      cols: {grade: null, classNum: null, number: null, name: 1, activityName: 2, activityContent: 3, studentId: 0},
      matchMap: {봉사: 7},
    }))
    expect(r.excluded).toEqual([{fileRow: 3, issues: ['gradeInvalid']}])
    expect(r.records.map(x => [x.grade, x.class_num, x.number])).toEqual([[1, 2, 3]])
  })
})

describe('importActivityColumns', () => {
  const BOTH = ['학번', '학년', '반', '번호', '이름', '자율활동']

  it('학번과 학년·반·번호가 함께 있으면 어느 방식이든 두 방식의 식별 열을 모두 뺀다', () => {
    const {cols, idMode} = detectImportColumns(BOTH)
    expect(idMode).toBe('fields')
    expect(importActivityColumns(BOTH, cols, 'fields')).toEqual([{name: '자율활동', index: 5}])
    expect(importActivityColumns(BOTH, cols, 'studentId')).toEqual([{name: '자율활동', index: 5}])
  })

  it('지금 방식에서 손으로 지정한 식별 열도 뺀다(머리글이 별칭이 아니어도)', () => {
    const headers = ['학생 번호', '성함', '봉사']
    const cols: ImportColumns = {grade: null, classNum: null, number: null, name: 1, studentId: 0, activityName: null, activityContent: null}
    expect(importActivityColumns(headers, cols, 'studentId')).toEqual([{name: '봉사', index: 2}])
  })
})

describe('unusedRosterFields / rosterPreviewCells', () => {
  it('두 방식의 열이 모두 있으면 학년·반·번호 방식이고 학번은 쓰지 않는다', () => {
    const cols = detectRosterColumns(['학번', '학년', '반', '번호', '이름'])
    expect(cols.studentId).toBe(0)
    expect(unusedRosterFields(cols)).toEqual(['studentId'])
  })

  it('학번 방식이면 학년·반·번호를 쓰지 않는다', () => {
    expect(unusedRosterFields(detectRosterColumns(['학번', '이름']))).toEqual(['grade', 'classNum', 'number'])
  })

  it('학번 방식의 미리보기는 학번을 해석한 값, 못 읽으면 ?', () => {
    const cols = detectRosterColumns(['학번', '이름'])
    expect(rosterPreviewCells(['10203', '가'], cols)).toEqual({grade: 1, classNum: 2, number: 3, name: '가'})
    expect(rosterPreviewCells(['abc', '나'], cols)).toEqual({grade: '?', classNum: '?', number: '?', name: '나'})
  })

  it('학년·반·번호 방식의 미리보기는 파일 값 그대로, 지정 안 된 칸은 null', () => {
    const cols: RosterColumns = {grade: 0, classNum: 1, number: null, name: null, studentId: null}
    expect(rosterPreviewCells(['1', '2', '3'], cols)).toEqual({grade: '1', classNum: '2', number: null, name: null})
  })
})

describe('activeNeisConflicts', () => {
  it('가져오지 않는 활동의 충돌은 빼고 본다', () => {
    const c = [
      {key: 'a', label: 'A', fileRows: [2, 3], activity: '봉사'},
      {key: 'b', label: 'B', fileRows: [4, 5], activity: '독서'},
    ]
    expect(activeNeisConflicts(c, {봉사: 7, 독서: SKIP}, SKIP)).toEqual([{key: 'a', label: 'A', fileRows: [2, 3]}])
  })
})
