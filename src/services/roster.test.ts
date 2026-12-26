import {describe, expect, it} from 'vitest'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'
import {
  areaParseRoster,
  formatNeisSkipLines,
  importCollectRecords,
  importDetectColumns,
  importReadTable,
  importResolveIdentity,
  importStudentIdPreview,
  studentBulkParseRows,
  studentBulkReadTable,
  type ImportCollectParams,
  type ImportColMap,
} from './roster'

// 현행 동작 고정(특성 테스트). 세 화면의 해석이 서로 다른 것도 그대로 고정한다 —
// 통일 규칙을 적용할 때 바뀌는 기대값은 그 변경과 함께 고친다(docs/plans/roster-service.md).

const form = (id: string) => NEIS_EXCEL_FORMS.find(f => f.id === id)!
const FAKE_ID = '0000000001' // 실재할 수 없는 학생개인번호
const autonomyHeader = () => form('autonomy').expectedHeaderRow
const autonomyRow = (n: number, name = `학생${n}`, content = `내용${n}`, activity = '자율·자치활동_특기사항') =>
    [activity, '2026', '3', '6', String(n), FAKE_ID, name, content]

const SKIP = -1

// ── 기록 가져오기 ─────────────────────────────────────────────

describe('importDetectColumns', () => {
  it('학생 열과 기록 열을 함께 인식한다', () => {
    const {colMap, idMode} = importDetectColumns(['학년', '반', '번호', '이름', '활동명', '활동내용'])
    expect(colMap).toEqual({grade: 0, classNum: 1, number: 2, name: 3, activityName: 4, activityContent: 5, studentId: null})
    expect(idMode).toBe('fields')
  })

  it('학번 열만 있고 학년·반·번호 열이 하나도 없으면 학번 방식', () => {
    expect(importDetectColumns(['학번', '이름', '활동명', '내용']).idMode).toBe('studentId')
  })

  it('학번과 학년·반·번호 중 하나라도 있으면 학년·반·번호 방식', () => {
    const r = importDetectColumns(['학번', '학년', '이름'])
    expect(r.idMode).toBe('fields')
    expect(r.colMap.studentId).toBe(0)
    expect(r.colMap.grade).toBe(1)
  })
})

describe('importReadTable', () => {
  it('일반 파일: 모든 칸이 빈 행만 빼고, 머리글은 앞뒤 공백을 지운다', () => {
    const r = importReadTable([[' 학년 ', '반', '번호', '이름', '활동'], ['1', '1', '1', '가', 'x'], ['', ' ', null], ['', '', '', '', '비고']], 1)
    expect(r.neisForm).toBeNull()
    expect(r.table!.headers).toEqual(['학년', '반', '번호', '이름', '활동'])
    // 비고만 있는 행은 남는다(뒤에서 학년·반·번호를 못 읽은 행으로 세어진다)
    expect(r.table!.data).toEqual([['1', '1', '1', '가', 'x'], ['', '', '', '', '비고']])
  })

  it('나이스 기록 양식: B타입 표와 고정 열, 뺀 행 목록', () => {
    const bad = autonomyRow(2)
    bad[4] = 'x'
    const r = importReadTable([autonomyHeader(), autonomyRow(1), bad], 1)
    expect(r.neisForm?.id).toBe('autonomy')
    expect(r.neisSkipped).toEqual([{row: 3, reason: 'identityUnreadable'}])
    expect(r.table!.headers).toEqual(['학년', '반', '번호', '이름', '자율·자치활동_특기사항'])
    expect(r.table!.colMap).toEqual({
      grade: 0, classNum: 1, number: 2, name: 3, activityName: null, activityContent: null, studentId: null,
    })
    expect(r.table!.idMode).toBe('fields')
  })

  it('나이스 양식인데 남는 행이 없으면 표 없이 뺀 행만 돌려준다', () => {
    const bad = autonomyRow(1)
    bad[2] = ''
    const r = importReadTable([autonomyHeader(), bad], 1)
    expect(r.neisForm?.id).toBe('autonomy')
    expect(r.table).toBeNull()
    expect(r.neisSkipped).toEqual([{row: 2, reason: 'identityUnreadable'}])
  })

  it('나이스: 같은 학생·같은 활동의 행은 모두 뺀다(내용이 같아도)', () => {
    const r = importReadTable([autonomyHeader(), autonomyRow(1), autonomyRow(1), autonomyRow(2)], 1)
    expect(r.neisSkipped).toEqual([
      {row: 2, reason: 'duplicateStudentActivity'},
      {row: 3, reason: 'duplicateStudentActivity'},
    ])
    expect(r.table!.data).toEqual([['3', '6', '2', '학생2', '내용2']])
  })
})

const FIELDS: ImportColMap = {grade: 0, classNum: 1, number: 2, name: 3, activityName: 4, activityContent: 5, studentId: null}

describe('importResolveIdentity', () => {
  it.each([
    [['1', '2', '3'], {grade: 1, class_num: 2, number: 3}],
    [[' 1 ', '2', '3'], {grade: 1, class_num: 2, number: 3}],
    // Number 특이값은 현행대로 통과한다
    [['1e0', '0x2', '3'], {grade: 1, class_num: 2, number: 3}],
    [[1, 2, 3], {grade: 1, class_num: 2, number: 3}],
  ])('%j → %j', (row, expected) => {
    expect(importResolveIdentity(row, FIELDS, 'fields')).toEqual(expected)
  })

  it.each([
    [['0', '1', '1']], [['-1', '1', '1']], [['1.5', '1', '1']], [['1', '1반', '1']],
    [['1', '1', '3번']], [['', '1', '1']], [['1', '1', '']],
  ])('%j → null', row => {
    expect(importResolveIdentity(row, FIELDS, 'fields')).toBeNull()
  })

  it('학번 방식', () => {
    const m = {...FIELDS, grade: null, classNum: null, number: null, studentId: 0}
    expect(importResolveIdentity(['10203'], m, 'studentId')).toEqual({grade: 1, class_num: 2, number: 3})
    expect(importResolveIdentity(['1-02-03'], m, 'studentId')).toEqual({grade: 1, class_num: 2, number: 3})
    expect(importResolveIdentity(['0101'], m, 'studentId')).toBeNull()
    expect(importResolveIdentity(['123'], m, 'studentId')).toBeNull()
  })
})

describe('importStudentIdPreview', () => {
  it('열이 없으면 빈 목록', () => {
    expect(importStudentIdPreview([['1101']], null)).toEqual([])
  })

  it('해석 결과와 오류 표시', () => {
    expect(importStudentIdPreview([['1101'], ['0101'], ['x']], 0)).toEqual([
      {raw: '1101', grade: 1, classNum: 1, number: 1, error: false},
      {raw: '0101', grade: 0, classNum: 1, number: 1, error: true},
      {raw: 'x', grade: '?', classNum: '?', number: '?', error: true},
    ])
  })
})

describe('importCollectRecords', () => {
  const base = (over: Partial<ImportCollectParams>): ImportCollectParams => ({
    fileType: 'A', rows: [], colMap: FIELDS, idMode: 'fields', activityCols: [],
    matchMap: {}, skipActivity: SKIP, keepEmptyContent: false, ...over,
  })

  it('A타입: 못 읽은 행은 세고, 활동명·내용이 빈 행과 가져오지 않는 활동은 조용히 건너뛴다', () => {
    const r = importCollectRecords(base({
      rows: [
        ['1', '1', '1', ' 가 ', '봉사', '내용1'],
        ['x', '1', '2', '나', '봉사', '내용2'],
        ['1', '1', '3', '다', '', '내용3'],
        ['1', '1', '4', '라', '봉사', '  '],
        ['1', '1', '5', '마', '독서', '내용5'],
        ['1', '1', '6', '바', '모름', '내용6'],
      ],
      matchMap: {봉사: 7, 독서: SKIP},
    }))
    expect(r.skippedRowCount).toBe(1)
    expect(r.duplicateRowCount).toBe(0)
    expect(r.records).toEqual([{
      grade: 1, class_num: 1, number: 1, name: '가', activity_id: 7, activity_name: '봉사',
      content: '내용1', previewKey: '7-1-1-1',
    }])
  })

  it('빈 이름은 null로 넘긴다(Rust가 새 학생이면 "이름 없음"으로 만든다)', () => {
    const r = importCollectRecords(base({rows: [['1', '1', '1', '  ', '봉사', '내용']], matchMap: {봉사: 7}}))
    expect(r.records[0].name).toBeNull()
  })

  it('이름 열이 없으면 이름은 null', () => {
    const r = importCollectRecords(base({
      rows: [['1', '1', '1', '가', '봉사', '내용']], colMap: {...FIELDS, name: null}, matchMap: {봉사: 7},
    }))
    expect(r.records[0].name).toBeNull()
  })

  it('같은 학생·같은 활동은 뒤 행이 대신하고 수를 센다(내용이 같아도)', () => {
    const r = importCollectRecords(base({
      rows: [
        ['1', '1', '1', '가', '봉사', '앞'],
        ['1', '1', '1', '가', '봉사', '뒤'],
        ['1', '1', '1', '가', '봉사', '뒤'],
      ],
      matchMap: {봉사: 7},
    }))
    expect(r.duplicateRowCount).toBe(2)
    expect(r.records.map(x => x.content)).toEqual(['뒤'])
  })

  it('새 활동은 활동 이름으로 키를 만든다', () => {
    const r = importCollectRecords(base({
      rows: [['1', '1', '1', '가', '새1', 'a'], ['1', '1', '1', '가', '새2', 'b']],
      matchMap: {새1: 0, 새2: 0},
    }))
    expect(r.records.map(x => x.previewKey)).toEqual(['new-새1-1-1-1', 'new-새2-1-1-1'])
    expect(r.duplicateRowCount).toBe(0)
  })

  it('B타입: 빈 칸은 건너뛰고, 나이스면 빈 칸도 넣는다', () => {
    const colMap = {...FIELDS, activityName: null, activityContent: null}
    const params = base({
      fileType: 'B', colMap,
      rows: [['1', '1', '1', '가', '내용', '']],
      activityCols: [{name: '봉사', index: 4}, {name: '독서', index: 5}],
      matchMap: {봉사: 7, 독서: 8},
    })
    expect(importCollectRecords(params).records.map(x => x.activity_name)).toEqual(['봉사'])
    expect(importCollectRecords({...params, keepEmptyContent: true}).records.map(x => x.activity_name)).toEqual(['봉사', '독서'])
  })

  it('B타입: 같은 이름 머리글이 두 열이면 뒤 열이 대신하고 센다', () => {
    const r = importCollectRecords(base({
      fileType: 'B', colMap: {...FIELDS, activityName: null, activityContent: null},
      rows: [['1', '1', '1', '가', '앞', '뒤']],
      activityCols: [{name: '봉사', index: 4}, {name: '봉사', index: 5}],
      matchMap: {봉사: 7},
    }))
    expect(r.duplicateRowCount).toBe(1)
    expect(r.records.map(x => x.content)).toEqual(['뒤'])
  })

  it('학번 방식(A타입)', () => {
    const r = importCollectRecords(base({
      idMode: 'studentId',
      colMap: {grade: null, classNum: null, number: null, name: 1, activityName: 2, activityContent: 3, studentId: 0},
      rows: [['10203', '가', '봉사', '내용'], ['0101', '나', '봉사', '내용']],
      matchMap: {봉사: 7},
    }))
    expect(r.skippedRowCount).toBe(1)
    expect(r.records.map(x => [x.grade, x.class_num, x.number])).toEqual([[1, 2, 3]])
  })
})

describe('formatNeisSkipLines', () => {
  it('이유별 한 줄, 다섯 행까지 보이고 나머지는 외 N행', () => {
    const skipped = [
      ...[2, 3, 4, 5, 6, 7, 8].map(row => ({row, reason: 'identityUnreadable' as const})),
      {row: 9, reason: 'activityNameEmpty' as const},
    ]
    expect(formatNeisSkipLines(skipped)).toEqual([
      '학년·반·번호를 읽을 수 없는 행: 2행, 3행, 4행, 5행, 6행 외 2행',
      '활동 이름 칸이 빈 행: 9행',
    ])
  })

  it('중복 사유 문구', () => {
    expect(formatNeisSkipLines([{row: 4, reason: 'duplicateStudentActivity'}]))
        .toEqual(['같은 학생·같은 활동이 두 번 이상 나온 행: 4행'])
  })
})

// ── 학생 일괄 추가 ────────────────────────────────────────────

describe('studentBulkReadTable', () => {
  it('일반 파일: 빈 행도 거르지 않고 넘기고, 데이터 첫 행 번호를 준다', () => {
    const r = studentBulkReadTable([['학년', '반', '번호', '성명'], ['1', '1', '1', '가'], ['', '', '', '']], 3)
    expect(r.error).toBeNull()
    expect(r.table!.data).toHaveLength(2)
    expect(r.table!.dataFirstRow).toBe(4)
    expect(r.table!.rowNumbers).toBeNull()
    expect(r.table!.colMap).toEqual({grade: 0, classNum: 1, number: 2, name: 3})
  })

  it('일반 파일: 못 찾은 열은 null(수동 지정은 화면이 한다)', () => {
    expect(studentBulkReadTable([['학년', '반', '이름']], 1).table!.colMap)
        .toEqual({grade: 0, classNum: 1, number: null, name: 2})
  })

  it('나이스 양식: 4열 표와 파일 행 번호, 네 값이 같은 행은 첫 행만', () => {
    const r = studentBulkReadTable([autonomyHeader(), autonomyRow(1), [], autonomyRow(1, '학생1', '다른 내용'), autonomyRow(2)], 1)
    expect(r.neisForm?.id).toBe('autonomy')
    expect(r.table!.data).toEqual([['3', '6', '1', '학생1'], ['3', '6', '2', '학생2']])
    expect(r.table!.rowNumbers).toEqual([2, 5])
    expect(r.table!.dataFirstRow).toBeNull()
  })

  it('나이스 양식인데 행이 없으면 오류', () => {
    const r = studentBulkReadTable([autonomyHeader()], 1)
    expect(r.table).toBeNull()
    expect(r.error).toBe('유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.')
  })
})

describe('studentBulkParseRows', () => {
  const COLS = {grade: 0, classNum: 1, number: 2, name: 3}
  const rowNo = (i: number) => 2 + i

  it('네 열이 모두 지정되지 않으면 아무것도 계산하지 않는다', () => {
    expect(studentBulkParseRows([['1', '1', '1', '가']], {...COLS, name: null}, rowNo)).toEqual([])
  })

  it('식별 네 칸이 모두 빈 행만 건너뛴다(다른 칸에 값이 있어도). 행 번호는 파일 그대로', () => {
    const r = studentBulkParseRows([['', '', '', '', '비고'], ['1', '1', '1', '가']], COLS, rowNo)
    expect(r).toEqual([{grade: 1, classNum: 1, number: 1, name: '가', _row: 3, _error: null}])
  })

  it('행마다 오류 사유를 모은다', () => {
    const r = studentBulkParseRows([['0', '1반', '1.5', ' '], ['1', '1', '3번', '가']], COLS, rowNo)
    expect(r.map(x => [x._row, x._error])).toEqual([
      [2, '학년 오류, 반 오류, 번호 오류, 이름 없음'],
      [3, '번호 오류'],
    ])
  })

  it('이름은 앞뒤 공백을 지운다. Number 특이값은 통과한다', () => {
    const r = studentBulkParseRows([['1e0', '0x1', ' 1 ', ' 가 ']], COLS, rowNo)
    expect(r).toEqual([{grade: 1, classNum: 1, number: 1, name: '가', _row: 2, _error: null}])
  })

  it('같은 학번이 여러 행이어도 거르지 않는다(Rust가 거부한다)', () => {
    const r = studentBulkParseRows([['1', '1', '1', '가'], ['1', '1', '1', '가'], ['1', '1', '1', '나']], COLS, rowNo)
    expect(r.filter(x => !x._error)).toHaveLength(3)
  })

  it('나이스 행 번호 목록을 그대로 쓴다', () => {
    const nums = [2, 5]
    const r = studentBulkParseRows([['1', '1', '1', '가'], ['1', '1', '2', '나']], COLS, i => nums[i])
    expect(r.map(x => x._row)).toEqual([2, 5])
  })
})

// ── 영역 일괄 배정 ────────────────────────────────────────────

describe('areaParseRoster', () => {
  it('못 찾은 열이 있으면 오류(수동 지정 없음)', () => {
    expect(areaParseRoster([['학년', '반', '비고'], ['1', '1', 'x']], 1)).toEqual({
      error: '열 자동 감지 실패: [번호, 이름] 열을 찾을 수 없습니다. 샘플 파일 양식을 확인해 주세요.',
    })
  })

  it('식별 네 칸이 모두 빈 행은 세지 않고, 못 읽은 행·빈 이름은 조용히 빼고 개수만 센다', () => {
    const r = areaParseRoster([
      ['학년', '반', '번호', '이름', '비고'],
      ['1', '1', '1', ' 가 '],
      ['', '', '', '', '비고만'],
      ['1', '1', '2', ''],
      ['1', '1반', '3', '다'],
      ['1e0', '0x1', ' 4 ', '라'],
    ], 1)
    expect(r).toEqual({
      error: null,
      rows: [
        {grade: 1, classNum: 1, number: 1, name: '가'},
        {grade: 1, classNum: 1, number: 4, name: '라'},
      ],
      skipped: 2,
    })
  })

  it('같은 학번이 여러 행이어도 거르지 않는다(Rust가 거부한다)', () => {
    const r = areaParseRoster([['학년', '반', '번호', '이름'], ['1', '1', '1', '가'], ['1', '1', '1', '나']], 1)
    expect(r.error).toBeNull()
    if (r.error === null) expect(r.rows).toHaveLength(2)
  })

  it('남는 학생이 없으면 오류', () => {
    expect(areaParseRoster([['학년', '반', '번호', '이름'], ['1', '1', '1', '']], 1)).toEqual({
      error: '유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.',
    })
  })

  it('나이스 양식: 네 값이 같은 행은 하나로', () => {
    const r = areaParseRoster([autonomyHeader(), autonomyRow(1), autonomyRow(1, '학생1', '다른 내용'), autonomyRow(2, '')], 1)
    expect(r).toEqual({error: null, rows: [{grade: 3, classNum: 6, number: 1, name: '학생1'}], skipped: 1})
  })

  it('나이스 양식인데 행이 없으면 "유효한 학생 데이터가 없습니다"', () => {
    expect(areaParseRoster([autonomyHeader()], 1).error)
        .toBe('유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.')
  })
})
