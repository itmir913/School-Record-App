import {describe, expect, it} from 'vitest'
import {NEIS_EXCEL_FORMS} from '../data/neisExcelForms'
import {detectNeisForm, headerKey, toRosterTable, toTypeB} from './neisImport'

// 실제 나이스 파일은 커밋하지 않는다(익명이어도 특기사항 본문이 실제 기록이다).
// 머리글은 양식 정의를 그대로 쓰고, 행은 가짜 값으로 만든다.
const form = (id: string) => NEIS_EXCEL_FORMS.find(f => f.id === id)!
const FAKE_ID = '0000000001' // 실재할 수 없는 학생개인번호

/** 실제 파일처럼 머리글 공백을 줄바꿈으로 바꾼 1행. */
const asFileHeader = (id: string) => form(id).expectedHeaderRow.map(h => h.replace(' ', '\r\r\n'))

describe('detectNeisForm', () => {
  it.each(['subject', 'autonomy', 'career', 'behavior', 'club'])('기록 양식 %s를 가져오기에서 알아본다', id => {
    expect(detectNeisForm(asFileHeader(id), 'recordImport')?.id).toBe(id)
  })

  it('끝의 빈 머리글은 무시한다(행동특성 양식)', () => {
    expect(detectNeisForm([...form('behavior').expectedHeaderRow, '', ''], 'recordImport')?.id).toBe('behavior')
  })

  it('끝 머리글이 병합돼 같은 값이 한 번 더 읽혀도 알아본다(exceljs의 병합 셀)', () => {
    const h = form('behavior').expectedHeaderRow
    expect(detectNeisForm([...h, h[h.length - 1]], 'recordImport')?.id).toBe('behavior')
  })

  it('가운데점 변형 문자도 같은 머리글로 본다', () => {
    const row = form('subject').expectedHeaderRow.map(h => h.replace('·', 'ㆍ'))
    expect(detectNeisForm(row, 'recordImport')?.id).toBe('subject')
  })

  it('출결은 가져오기에서 알아보지 않고 학생 명단 화면에서만 알아본다', () => {
    const row = form('attendance').expectedHeaderRow
    expect(detectNeisForm(row, 'recordImport')).toBeNull()
    expect(detectNeisForm(row, 'studentRoster')?.id).toBe('attendance')
  })

  it('열이 하나 늘거나 빠지면 알아보지 않는다(일반 길)', () => {
    const h = form('autonomy').expectedHeaderRow
    expect(detectNeisForm([...h, '비고'], 'recordImport')).toBeNull()
    expect(detectNeisForm(h.slice(0, -1), 'recordImport')).toBeNull()
  })

  it('일반 B타입 머리글은 알아보지 않는다', () => {
    expect(detectNeisForm(['학년', '반', '번호', '이름', '체육대회'], 'recordImport')).toBeNull()
  })
})

describe('toTypeB', () => {
  const autonomyRow = (n: number, content = `내용${n}`) =>
      ['자율·자치활동_특기사항', '2026', '3', '6', String(n), FAKE_ID, `학생${n}`, content]

  it('창체 양식을 활동 이름 = 영역 구분 값인 B타입 표로 바꾼다', () => {
    const f = form('autonomy')
    const t = toTypeB(f, f.expectedHeaderRow, [autonomyRow(1), autonomyRow(2)], 1)
    expect(t.headers).toEqual(['학년', '반', '번호', '이름', '자율·자치활동_특기사항'])
    expect(t.rows).toEqual([['3', '6', '1', '학생1', '내용1'], ['3', '6', '2', '학생2', '내용2']])
    expect(t.skipped).toEqual([])
  })

  it('과목세특의 반/번호를 / 로 나눠 반과 번호로 쓴다', () => {
    const f = form('subject')
    const row = ['2026', '2', '2', FAKE_ID, '인공지능 기초', '0003000104', '1/15', '학생1', '재학', '', '']
    const t = toTypeB(f, f.expectedHeaderRow, [row], 1)
    expect(t.headers).toEqual(['학년', '반', '번호', '이름', '인공지능 기초'])
    expect(t.rows).toEqual([['2', '1', '15', '학생1', '']])
  })

  it('반/번호가 정수로 나뉘지 않으면 그 행을 행 번호와 함께 뺀다', () => {
    const f = form('subject')
    const bad = ['2026', '2', '2', FAKE_ID, '과목A', '1', '1-3', '학생1', '', '', '']
    const t = toTypeB(f, f.expectedHeaderRow, [bad], 1)
    expect(t.rows).toEqual([])
    expect(t.skipped).toEqual([{row: 2, reason: 'identityUnreadable'}])
  })

  it('활동 이름 칸이 빈 행은 뺀다', () => {
    const f = form('autonomy')
    const row = autonomyRow(1)
    row[0] = ''
    expect(toTypeB(f, f.expectedHeaderRow, [row], 1).skipped).toEqual([{row: 2, reason: 'activityNameEmpty'}])
  })

  it('동아리는 부서명이 달라도 한 활동이다', () => {
    const f = form('club')
    const row = (n: number, dept: string) =>
        ['동아리활동_특기사항', '2026', '3', '', '1', String(n), dept, FAKE_ID, `학생${n}`, `내용${n}`]
    const t = toTypeB(f, f.expectedHeaderRow, [row(1, '부서A'), row(2, '부서B')], 1)
    expect(t.headers).toEqual(['학년', '반', '번호', '이름', '동아리활동_특기사항'])
    expect(t.rows).toHaveLength(2)
  })

  // 규칙 B(docs/plans/roster-service.md): 같은 내용은 하나, 다른 내용은 행 번호가 든 충돌.
  const clubRow = (dept: string, content = `내용-${dept}`) =>
      ['동아리활동_특기사항', '2026', '3', '', '1', '6', dept, FAKE_ID, '학생1', content]

  it('같은 학생·같은 활동의 내용이 다르면 행 번호가 든 충돌로 돌려준다(동아리)', () => {
    const f = form('club')
    const t = toTypeB(f, f.expectedHeaderRow, [clubRow('부서A'), clubRow('부서B')], 1)
    expect(t.skipped).toEqual([])
    expect(t.conflicts).toEqual([{
      key: '3-1-6|동아리활동_특기사항', label: '3학년 1반 6번 · 동아리활동_특기사항',
      fileRows: [2, 3], activity: '동아리활동_특기사항',
    }])
  })

  it('같은 학생·같은 활동의 내용이 같으면(앞뒤 공백 무시) 하나로 치고 행 번호를 모두 남긴다', () => {
    const f = form('club')
    const t = toTypeB(f, f.expectedHeaderRow, [clubRow('부서A', '같은 내용'), clubRow('부서B', ' 같은 내용 ')], 1)
    expect(t.conflicts).toEqual([])
    expect(t.rows).toEqual([['3', '1', '6', '학생1', '같은 내용']])
    expect(t.cellRows).toEqual([[[], [], [], [], [2, 3]]])
  })

  it('이름이 있는 행을 모두 names로 돌려준다(활동 이름이 빈 행 포함)', () => {
    const f = form('autonomy')
    const noAct = autonomyRow(1)
    noAct[0] = ''
    const t = toTypeB(f, f.expectedHeaderRow, [autonomyRow(1), noAct, [...autonomyRow(2).slice(0, 6), '', '내용']], 1)
    expect(t.names).toEqual([
      {grade: 3, classNum: 6, number: 1, name: '학생1', row: 2},
      {grade: 3, classNum: 6, number: 1, name: '학생1', row: 3},
    ])
  })

  it('빈 내용은 빈 칸 그대로 둔다', () => {
    const f = form('autonomy')
    expect(toTypeB(f, f.expectedHeaderRow, [autonomyRow(1, '')], 1).rows[0][4]).toBe('')
  })

  it('중간 빈 행은 빼지 않고 건너뛰며, 뒤 행의 행 번호는 파일과 맞는다', () => {
    const f = form('autonomy')
    const bad = autonomyRow(2)
    bad[4] = 'x'
    const t = toTypeB(f, f.expectedHeaderRow, [autonomyRow(1), ['', '', ''], bad], 1)
    expect(t.rows).toHaveLength(1)
    expect(t.skipped).toEqual([{row: 4, reason: 'identityUnreadable'}])
  })

  it('모든 행이 빠지면 표는 비고 뺀 행만 남는다', () => {
    const f = form('autonomy')
    const bad = autonomyRow(1)
    bad[2] = ''
    const t = toTypeB(f, f.expectedHeaderRow, [bad], 1)
    expect(t.rows).toEqual([])
    expect(t.skipped).toHaveLength(1)
  })

  it('뺀 행에는 행 번호와 이유만 있다(내용·이름 없음)', () => {
    const f = form('autonomy')
    const bad = autonomyRow(1)
    bad[2] = ''
    for (const s of toTypeB(f, f.expectedHeaderRow, [bad], 1).skipped) {
      expect(Object.keys(s).sort()).toEqual(['reason', 'row'])
    }
  })

  it('열 이름은 통일 표기이고, 활동별 원문 표기를 나온 순서대로 남긴다(기존 활동 매칭용)', () => {
    const f = form('autonomy')
    const row = (n: number, act: string) => [act, '2026', '3', '6', String(n), FAKE_ID, `학생${n}`, `내용${n}`]
    const t = toTypeB(f, f.expectedHeaderRow, [
      row(1, '자율ㆍ자치활동_특기사항'), row(2, '자율·자치활동_특기사항'), row(3, '자율ㆍ자치활동_특기사항'),
    ], 1)
    expect(t.headers).toEqual(['학년', '반', '번호', '이름', '자율·자치활동_특기사항'])
    expect(t.spellings).toEqual({'자율·자치활동_특기사항': ['자율ㆍ자치활동_특기사항', '자율·자치활동_특기사항']})
  })

  it('명단 전용 양식은 B타입으로 바꾸지 않는다', () => {
    const f = form('attendance')
    expect(() => toTypeB(f, f.expectedHeaderRow, [], 1)).toThrow()
  })
})

describe('toRosterTable', () => {
  const subjectRow = (bn: string, name: string, subject = '과목A') =>
      ['2026', '2', '2', FAKE_ID, subject, '0000', bn, name, '', '', '']

  it.each(NEIS_EXCEL_FORMS.map(f => [f.id]))('%s 양식에서 4열 명단을 만든다', id => {
    const f = form(id)
    const t = toRosterTable(f, f.expectedHeaderRow, [], 1)
    expect(t.headers).toEqual(['학년', '반', '번호', '이름'])
    expect(t.rows).toEqual([])
  })

  it('과목세특의 반/번호를 나누고, 한 학생이 여러 과목 행에 나와도 한 번만 남긴다', () => {
    const f = form('subject')
    const t = toRosterTable(f, f.expectedHeaderRow, [subjectRow('1/3', '가짜'), subjectRow('1/3', ' 가짜 ', '과목B')], 1)
    expect(t.rows).toEqual([['2', '1', '3', '가짜']])
    expect(t.rowNumbers).toEqual([2])
  })

  it('출결 양식(기록 칸 없음)도 명단을 만든다', () => {
    const f = form('attendance')
    const row = ['과목A', '1', '2', '7', '가짜', '34', '30', '30', '0', 'Y', 'Y']
    expect(toRosterTable(f, f.expectedHeaderRow, [row], 1).rows).toEqual([['1', '2', '7', '가짜']])
  })

  it('읽을 수 없는 값도 빼지 않고 원문 그대로 넘긴다(검증은 받는 화면이 한다)', () => {
    const f = form('subject')
    const t = toRosterTable(f, f.expectedHeaderRow, [subjectRow('1-3', '')], 1)
    expect(t.rows).toEqual([['2', '1-3', '', '']])
  })

  it('같은 학번에 이름이 다르면 합치지 않는다', () => {
    const f = form('subject')
    const t = toRosterTable(f, f.expectedHeaderRow, [subjectRow('1/3', '가짜A'), subjectRow('1/3', '가짜B')], 1)
    expect(t.rows).toHaveLength(2)
  })

  it('빈 행은 건너뛰고 행 번호는 파일과 맞는다', () => {
    const f = form('autonomy')
    const r = (n: number) => ['자율·자치활동_특기사항', '2026', '1', '1', String(n), FAKE_ID, `가짜${n}`, '']
    const t = toRosterTable(f, f.expectedHeaderRow, [r(1), [], ['', ''], r(2)], 1)
    expect(t.rowNumbers).toEqual([2, 5])
  })

  it('행발 병합 머리글(끝 칸 반복)에서도 읽는다', () => {
    const f = form('behavior')
    const h = [...f.expectedHeaderRow, f.expectedHeaderRow[f.expectedHeaderRow.length - 1]]
    const row = ['행동특성 및 종합의견', '2026', '1', '3', '4', FAKE_ID, '가짜', '', '']
    expect(toRosterTable(f, h, [row], 1).rows).toEqual([['1', '3', '4', '가짜']])
  })
})

describe('headerKey', () => {
  it('줄바꿈·공백·가운데점 변형을 맞춘다', () => {
    expect(headerKey('학적변동\r\r\n구분')).toBe(headerKey('학적변동 구분'))
    expect(headerKey('영재ㆍ발명')).toBe(headerKey('영재·발명'))
  })
})
