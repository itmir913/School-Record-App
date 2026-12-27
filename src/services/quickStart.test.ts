import {describe, expect, it} from 'vitest'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'
import {
  buildPlan, buildQuickStartInput, defaultAreaName, defaultByteLimit, detectQuickStartForm, mergeExcluded,
  NOT_NEIS_FILE, parseNeisFile, sameFile, type ParsedNeisFile, type QsDb, type QsFile, type QsPreviewItem,
} from './quickStart'
import {detectNeisForm} from './neisImport'

const form = (id: string) => NEIS_EXCEL_FORMS.find(f => f.id === id)!

// 과목세특: 학년도, 학기, 학년, 학생개인번호, 과목, 과목코드, 반/번호, 성명, 학적변동 구분, 세특, 영재
const subjectRow = (cls: number, no: number, name: string, content: string, subject = '인공지능 기초') =>
    ['2026', '1', '2', 'x', subject, 'c', `${cls}/${no}`, name, '', content, '']
const subjectFile = (rows: unknown[][]) => [form('subject').expectedHeaderRow, ...rows]

// 출결: 과목명, 학년, 반, 번호, 성명, ...
const attendanceRow = (cls: number, no: number, name: string, subject = '확률과 통계') =>
    [subject, '2', String(cls), String(no), name, '', '', '', '', '', '']
const attendanceFile = (rows: unknown[][]) => [form('attendance').expectedHeaderRow, ...rows]

function parsed(rows: unknown[][]): ParsedNeisFile {
  const r = parseNeisFile(rows, 1)
  if (r.error !== null) throw new Error(r.error)
  return r.file
}

const emptyDb: QsDb = {students: [], areas: [], activities: []}

function qs(key: string, p: ParsedNeisFile, areaName = defaultAreaName(p), byteLimit: unknown = 1500): QsFile {
  return {key, fileName: `${key}.xlsx`, parsed: p, areaName, byteLimit}
}

/** 미리보기 가짜: DB 내용을 existing으로 돌려준다. */
function fakePreview(plan: ReturnType<typeof buildPlan>, existing: Record<string, string> = {}): QsPreviewItem[] {
  return plan.previewRecords.map((r, i) => ({
    grade: r.grade, class_num: r.class_num, number: r.number, student_name: r.name ?? '',
    existing_content: existing[`${r.grade}-${r.class_num}-${r.number}`] ?? '', new_content: r.content, input_index: i,
  }))
}

describe('파일 해석', () => {
  it('기록 양식을 먼저 보고, 출결은 명단 판별로 알아본다', () => {
    expect(detectQuickStartForm(form('subject').expectedHeaderRow)?.id).toBe('subject')
    expect(detectQuickStartForm(form('attendance').expectedHeaderRow)?.id).toBe('attendance')
    // 기존 화면의 판별 결과는 그대로다(출결은 가져오기에서 알아보지 않는다).
    expect(detectNeisForm(form('attendance').expectedHeaderRow, 'recordImport')).toBeNull()
  })

  it('나이스가 아닌 파일은 오류', () => {
    expect(parseNeisFile([['학년', '반', '번호', '이름'], ['1', '1', '1', '가']], 1)).toEqual({error: NOT_NEIS_FILE})
  })

  it('과목세특: 활동 하나, 학생 전부, 빈 칸은 건너뛰고 센다', () => {
    const p = parsed(subjectFile([subjectRow(1, 1, '가', '기록'), subjectRow(1, 2, '나', ''), subjectRow(2, 1, '다', '  ')]))
    expect(p.activityNames).toEqual(['인공지능 기초'])
    expect(p.students.map(s => s.name)).toEqual(['가', '나', '다'])
    expect(p.records).toEqual([{grade: 2, classNum: 1, number: 1, content: '기록', fileRows: [2]}])
    expect(p.blank).toBe(2)
    expect(p.errors).toEqual([])
    expect(defaultAreaName(p)).toBe('인공지능 기초')
    expect(defaultByteLimit(p.form)).toBe(1500)
  })

  it('같은 학생의 첫 행만 활동 이름이 비어도 그 학생은 영역에 들어간다(뒤 행의 기록과 짝이 맞는다)', () => {
    const p = parsed(subjectFile([subjectRow(1, 1, '가', '', ''), subjectRow(1, 1, '가', '기록')]))
    expect(p.students).toEqual([{grade: 2, classNum: 1, number: 1, name: '가', fileRows: [3]}])
    expect(p.records).toEqual([{grade: 2, classNum: 1, number: 1, content: '기록', fileRows: [3]}])
    expect(p.excluded).toEqual([{fileRow: 2, issues: ['activityNameEmpty']}])
    const plan = buildPlan([qs('a', p)], emptyDb, null)
    const input = buildQuickStartInput(plan, [qs('a', p)], fakePreview(plan))
    expect(input.areas[0].students).toEqual([{grade: 2, class_num: 1, number: 1}])
    expect(input.records.map(r => r.number)).toEqual([1])
  })

  it('전부 빈 파일도 학생과 활동은 읽는다', () => {
    const p = parsed(subjectFile([subjectRow(1, 1, '가', ''), subjectRow(1, 2, '나', '')]))
    expect(p.records).toEqual([])
    expect(p.blank).toBe(2)
    expect(p.students).toHaveLength(2)
  })

  it('출결: 과목명이 활동 이름이고 기록은 없다', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, '가'), attendanceRow(1, 2, '나')]))
    expect(p.activityNames).toEqual(['확률과 통계'])
    expect(p.records).toEqual([])
    expect(p.students).toHaveLength(2)
  })

  it('행동특성 양식의 바이트 기본값은 기본 영역의 값', () => {
    expect(defaultByteLimit(form('behavior'))).toBe(900)
  })

  it('파일 안 충돌(같은 학생·같은 활동·다른 내용)은 그 파일의 오류', () => {
    const p = parsed(subjectFile([subjectRow(1, 1, '가', 'A'), subjectRow(1, 1, '가', 'B')]))
    expect(p.errors.join()).toContain('같은 학생·같은 활동의 내용이 서로 다른 행')
    expect(p.records).toEqual([])
  })

  it('파일 안 같은 학번·다른 이름은 오류', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, '가'), attendanceRow(1, 1, '나')]))
    expect(p.errors.join()).toContain('같은 학번인데 이름이 서로 다른')
  })

  it('제외 행은 행 번호로 합치고 사유 우선순위를 따른다', () => {
    expect(mergeExcluded([
      {fileRow: 3, issues: ['activityNameEmpty']},
      {fileRow: 3, issues: ['identityUnreadable']},
      {fileRow: 2, issues: ['activityNameEmpty']},
      {fileRow: 2, issues: ['newStudentNameEmpty']},
    ])).toEqual([
      {fileRow: 2, issues: ['newStudentNameEmpty']},
      {fileRow: 3, issues: ['identityUnreadable']},
    ])
  })
})

describe('계획', () => {
  it('활동 0개·둘 이상은 막는다', () => {
    const none = parsed(subjectFile([subjectRow(1, 1, '가', 'x', '')]))
    const two = parsed(subjectFile([subjectRow(1, 1, '가', 'x', '국어'), subjectRow(1, 2, '나', 'y', '수학')]))
    const plan = buildPlan([qs('a', none, '영역1'), qs('b', two, '영역2')], emptyDb, null)
    expect(plan.cards[0].errors.join()).toContain('모두 비어')
    expect(plan.cards[1].errors.join()).toContain('활동이 여러 개')
    expect(plan.blockers).toBe(2)
  })

  it('기존 활동에 연결하고, 애매하면 막는다', () => {
    const p = parsed(subjectFile([subjectRow(1, 1, '가', 'x', '확률과 통계')]))
    const linked = buildPlan([qs('a', p)], {...emptyDb, activities: [{id: 7, name: '확률과 통계'}]}, null)
    expect(linked.cards[0].activityKey).toBe('id:7')
    expect(linked.totals.newActivities).toBe(0)
    // 표기만 다른 기존 활동이 둘이고 글자까지 같은 것은 없다.
    const dot = parsed(subjectFile([subjectRow(1, 1, '가', 'x', '자율・자치')]))
    const ambiguous = buildPlan([qs('a', dot)], {...emptyDb, activities: [{id: 7, name: '자율ㆍ자치'}, {id: 8, name: '자율∙자치'}]}, null)
    expect(ambiguous.cards[0].errors.join()).toContain('기존 활동이 여럿')
  })

  it('두 파일이 같은 새 활동이면 활동은 하나', () => {
    const a = parsed(subjectFile([subjectRow(1, 1, '가', 'x')]))
    const b = parsed(subjectFile([subjectRow(2, 1, '나', 'y')]))
    const plan = buildPlan([qs('a', a, '1반'), qs('b', b, '2반')], emptyDb, null)
    expect(plan.activities).toHaveLength(1)
    expect(plan.totals.newActivities).toBe(1)
  })

  it('이름 없는 학생: DB에 있으면 배정, 없으면 제외 행', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, ''), attendanceRow(1, 2, '')]))
    const db: QsDb = {...emptyDb, students: [{grade: 2, class_num: 1, number: 1, name: '있음'}]}
    const plan = buildPlan([qs('a', p)], db, null)
    expect(plan.cards[0].students).toEqual([{grade: 2, class_num: 1, number: 1}])
    expect(plan.cards[0].excludedText).toBe('3행(새 학생인데 이름이 없음)')
    expect(plan.namedStudents).toEqual([])
  })

  it('이름 변경과 신규 학생을 센다', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, '새이름'), attendanceRow(1, 2, '나')]))
    const db: QsDb = {...emptyDb, students: [{grade: 2, class_num: 1, number: 1, name: '옛이름'}]}
    const card = buildPlan([qs('a', p)], db, null).cards[0]
    expect(card.newStudents).toBe(1)
    expect(card.renamed).toEqual([{who: '2학년 1반 1번', prev: '옛이름', name: '새이름'}])
    expect(card.classes).toBe('2학년 1반 2명')
  })

  it('파일 사이 같은 학번·다른 이름은 두 파일 모두 막고 파일 이름과 행을 보인다', () => {
    const a = parsed(attendanceFile([attendanceRow(1, 1, '가')]))
    const b = parsed(attendanceFile([attendanceRow(1, 1, '나', '국어')]))
    const plan = buildPlan([qs('a', a), qs('b', b)], emptyDb, null)
    for (const c of plan.cards) expect(c.errors.join()).toContain('2학년 1반 1번(a.xlsx 2행 ↔ b.xlsx 2행)')
  })

  it('파일 사이 같은 기록은 합치고, 다른 내용은 막는다', () => {
    const a = parsed(subjectFile([subjectRow(1, 1, '가', '같음')]))
    const b = parsed(subjectFile([subjectRow(1, 1, '가', '같음')]))
    const merged = buildPlan([qs('a', a, '가'), qs('b', b, '나')], emptyDb, null)
    expect(merged.previewRecords).toHaveLength(1)
    expect(merged.previewOwners[0]).toEqual(['a', 'b'])
    const c = parsed(subjectFile([subjectRow(1, 1, '가', '다름')]))
    const conflict = buildPlan([qs('a', a, '가'), qs('c', c, '다')], emptyDb, null)
    expect(conflict.cards[1].errors.join()).toContain('같은 학생·같은 활동에 내용이 다릅니다')
    expect(conflict.previewRecords).toHaveLength(0)
  })

  it('영역 이름: 빈 값·기존·파일끼리 같음·바이트 오류', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, '가')]))
    const db: QsDb = {...emptyDb, areas: [{name: '확률과 통계'}]}
    const plan = buildPlan([qs('a', p, ' '), qs('b', p), qs('c', p, 'x'), qs('d', p, 'x'), qs('e', p, 'y', 1.5)], db, null)
    expect(plan.cards.map(c => c.areaError)).toEqual([
      '영역 이름을 입력해 주세요.',
      "'확률과 통계' 영역이 이미 있습니다. 기존 영역에 기록을 다시 가져오려면 '가져오기' 탭을 쓰세요. 새로운 영역으로 생성하려면 다른 이름을 입력해 주세요.",
      '선택한 파일끼리 영역 이름이 같습니다. 다른 이름을 입력해 주세요.',
      '선택한 파일끼리 영역 이름이 같습니다. 다른 이름을 입력해 주세요.',
      '바이트 수 제한을 1 이상의 정수로 입력해 주세요.',
    ])
  })

  it('미리보기 결과로 신규·변경·동일과 바이트 초과를 센다', () => {
    const long = '가'.repeat(600)
    const p = parsed(subjectFile([subjectRow(1, 1, '가', '새'), subjectRow(1, 2, '나', '바꿈'), subjectRow(1, 3, '다', '같음'), subjectRow(1, 4, '라', long)]))
    const files = [qs('a', p, '영역', 1000)]
    const first = buildPlan(files, emptyDb, null)
    const preview = fakePreview(first, {'2-1-2': '예전', '2-1-3': '같음'})
    const plan = buildPlan(files, emptyDb, preview)
    expect(plan.cards[0].counts).toEqual({new: 2, changed: 1, same: 1})
    expect(plan.cards[0].over).toBe(1)
    expect(plan.cards[0].samples.map(s => s.kind)).toEqual(['changed', 'new'])
    expect(plan.totals.records).toBe(3)
    const input = buildQuickStartInput(plan, files, preview)
    expect(input.records.map(r => r.content)).toEqual(['새', '바꿈', long])
    expect(input.areas).toEqual([{name: '영역', byte_limit: 1000, activity_key: plan.cards[0].activityKey, students: plan.cards[0].students}])
    expect(input.students).toHaveLength(4)
  })

  it('학생 수는 파일을 가로질러 중복 없이 센다', () => {
    const a = parsed(attendanceFile([attendanceRow(1, 1, '가'), attendanceRow(1, 2, '나')]))
    const b = parsed(attendanceFile([attendanceRow(1, 1, '가', '국어')]))
    const db: QsDb = {...emptyDb, students: [{grade: 2, class_num: 1, number: 2, name: '나'}]}
    const plan = buildPlan([qs('a', a), qs('b', b)], db, null)
    expect(plan.totals.students).toBe(2)
    expect(plan.totals.newStudents).toBe(1)
  })

  it('막는 오류가 있으면 입력을 만들지 않는다', () => {
    const p = parsed(attendanceFile([attendanceRow(1, 1, '가')]))
    const files = [qs('a', p, '')]
    expect(() => buildQuickStartInput(buildPlan(files, emptyDb, null), files, [])).toThrow()
  })
})

describe('같은 파일', () => {
  it('이름·크기·수정 시각이 모두 같아야 같은 파일', () => {
    const f = {name: 'a.xlsx', size: 10, lastModified: 1}
    expect(sameFile(f, {...f})).toBe(true)
    expect(sameFile(f, {...f, lastModified: 2})).toBe(false)
  })
})
