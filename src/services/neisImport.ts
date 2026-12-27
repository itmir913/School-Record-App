/**
 * 나이스 엑셀 판별·변환 (#111).
 *
 * 양식마다 다른 것은 `data/neisExcelForms.ts`에만 있다. 여기에는 양식 이름도 머리글
 * 이름도 없고, 정의를 해석하는 두 동작(머리글 비교, 칸 읽기·나누기)만 있다.
 *
 * 변환 결과는 가져오기의 열 단위(B타입) 표와 같은 꼴이라, 그 뒤 단계는 기존 길을
 * 그대로 탄다. DB를 읽지도 쓰지 않는 파일 해석이므로 `spreadsheet.ts`와 같은 층에 둔다.
 */

import {isBlankRow, normalizeHeader} from './spreadsheet'
import {isValidIdentityPart} from './studentId'
import {unifyNotation} from './notation'
import {NEIS_EXCEL_FORMS, type CellSource, type NeisExcelForm, type NeisFormScreen} from '../data/neisExcelForms'

/** 머리글 비교 키: 표기 통일 + 공백·줄바꿈 제거 + 소문자. */
export function headerKey(h: unknown): string {
  return normalizeHeader(unifyNotation(String(h ?? '')))
}

/**
 * 파일 1행에서 끝의 군더더기 머리글을 뗀 비교 키 목록.
 *
 * 행동특성 양식은 마지막 머리글이 오른쪽 빈 열과 병합(H1:I1)돼 있다. 병합된 칸은 읽는
 * 라이브러리에 따라 빈 값(SheetJS)으로도, 왼쪽 칸과 같은 값(exceljs)으로도 나온다.
 * 그래서 끝의 빈 칸과, 끝에서 바로 왼쪽과 같은 칸을 함께 뗀다. 가운데 열은 건드리지 않는다.
 */
function trimmedHeaderKeys(row: readonly unknown[]): string[] {
  const keys = row.map(headerKey)
  const isTail = () => {
    const n = keys.length
    return n > 0 && (keys[n - 1] === '' || (n > 1 && keys[n - 1] === keys[n - 2]))
  }
  while (isTail()) keys.pop()
  return keys
}

/**
 * 파일 1행을 한 번 들여다보고 나이스 양식인지 판별한다. 이 화면에서 알아보는 양식 중
 * 1행이 순서까지 같은 것이 있으면 그 양식, 없으면 null(일반 파일로 다룬다).
 */
export function detectNeisForm(fileHeaderRow: readonly unknown[], screen: NeisFormScreen): NeisExcelForm | null {
  const keys = trimmedHeaderKeys(fileHeaderRow)
  for (const form of NEIS_EXCEL_FORMS) {
    if (!form.detectableIn.includes(screen)) continue
    const expected = form.expectedHeaderRow.map(headerKey)
    if (expected.length === keys.length && expected.every((k, i) => k === keys[i])) return form
  }
  return null
}

export type SkipReason = 'identityUnreadable' | 'activityNameEmpty'

/** 변환에서 뺀 행. 파일 행 번호와 이유만 담는다 — 행 내용(이름·기록)은 담지 않는다. */
export interface SkippedRow {
  row: number
  reason: SkipReason
}

/** 같은 학생·같은 활동인데 내용이 서로 다른 행들. 가져오기를 막는다. */
export interface TypeBConflict {
  key: string
  /** '3학년 6반 1번 · 활동 이름' */
  label: string
  fileRows: number[]
  activity: string
}

/** 이름 칸이 비지 않은 행 하나. 새 학생의 이름 판정(Rust)이 파일 전체의 이름을 본다. */
export interface TypeBName {
  grade: number
  classNum: number
  number: number
  name: string
  row: number
}

export interface TypeBTable {
  /** ['학년', '반', '번호', '이름', ...활동 이름] */
  headers: string[]
  rows: string[][]
  /** rows[i][j]가 온 파일 행 번호들. 식별 열(앞 네 칸)과 비어 있는 칸은 빈 배열. */
  cellRows: number[][][]
  skipped: SkippedRow[]
  conflicts: TypeBConflict[]
  names: TypeBName[]
  /** 통일 표기의 활동 이름 → 파일에 적힌 원문 표기들(나온 순서). 기존 활동 매칭의 '글자까지 같음'을 판정한다. */
  spellings: Record<string, string[]>
}

export const TYPE_B_IDENTITY_HEADERS = ['학년', '반', '번호', '이름'] as const

/**
 * 양식 정의대로 파일 칸을 읽는 공용 도구. 가져오기(`toTypeB`)와 학생 명단(`toRosterTable`)이
 * 같이 쓴다 — 칸 찾기, `반/번호` 같은 나누기, 행 번호 계산이 두 곳에서 갈리지 않게.
 */
function formReader(form: NeisExcelForm, fileHeaderRow: readonly unknown[]) {
  const keys = fileHeaderRow.map(headerKey)
  // 끝 병합 머리글(행발 H1:I1)은 같은 값이 한 번 더 나오지만 indexOf가 첫 칸을 잡는다.
  const col = (header: string): number => {
    const i = keys.indexOf(headerKey(header))
    if (i < 0) throw new Error(`'${form.displayName}' 양식 정의의 머리글 '${header}'을 파일에서 찾지 못했습니다.`)
    return i
  }
  const read = (src: CellSource, row: readonly unknown[]): string => {
    if (typeof src === 'string') return String(row[col(src)] ?? '')
    return String(row[col(src.header)] ?? '').split(src.splitBy)[src.takeIndex] ?? ''
  }
  /** 빈 행은 건너뛰고, 나머지 행을 파일 행 번호와 함께 넘긴다. */
  const eachRow = (dataRows: readonly unknown[][], firstRow: number, fn: (row: readonly unknown[], rowNo: number) => void) => {
    dataRows.forEach((row, i) => {
      if (!isBlankRow(row)) fn(row, firstRow + 1 + i)
    })
  }
  return {col, read, eachRow}
}

/** 파일에 나온 활동 이름(통일 표기, 나온 순서)과 원문 표기들, 활동 이름 칸이 빈 행. */
export interface ActivityNames {
  names: string[]
  spellings: Record<string, string[]>
  emptyRows: number[]
}

/**
 * 양식의 활동 이름 칸을 모두 읽는다(빠른 시작: 파일 하나 = 활동 하나 판정). 기록 양식은
 * `recordFields.activityNameHeader`, 출결처럼 기록이 없는 양식은 `activityNameHeader`가 그 칸이다.
 * 표기 통일은 `toTypeB`와 같다(`unifyNotation`). 빈 행은 건너뛴다.
 */
export function readActivityNames(form: NeisExcelForm, fileHeaderRow: readonly unknown[], dataRows: readonly unknown[][], firstRow: number): ActivityNames {
  const header = form.recordFields?.activityNameHeader ?? form.activityNameHeader
  if (!header) throw new Error(`'${form.displayName}' 양식에는 활동 이름 칸이 없습니다.`)
  const {read, eachRow} = formReader(form, fileHeaderRow)
  const names: string[] = []
  const spellings: Record<string, string[]> = {}
  const emptyRows: number[] = []
  eachRow(dataRows, firstRow, (row, rowNo) => {
    const raw = read(header, row).trim()
    const name = unifyNotation(raw)
    if (!name) {
      emptyRows.push(rowNo)
      return
    }
    if (!names.includes(name)) names.push(name)
    const seen = spellings[name] ??= []
    if (!seen.includes(raw)) seen.push(raw)
  })
  return {names, spellings, emptyRows}
}

export interface RosterTable {
  /** ['학년', '반', '번호', '이름'] */
  headers: string[]
  /** 칸 원문 그대로(검증은 받는 쪽의 기존 길이 한다) */
  rows: string[][]
  /** rows[i]가 온 파일 행 번호 */
  rowNumbers: number[]
}

/**
 * 나이스 양식에서 학생 명단(학년·반·번호·이름)만 뽑아 4열 표로 바꾼다.
 *
 * 값을 검증하거나 빼지 않는다 — 정수가 아니거나 이름이 빈 행도 그대로 넘겨, 받는 화면의
 * 기존 오류 안내가 지금처럼 알리게 한다. 빈 행만 건너뛴다(행 번호는 파일 그대로).
 * 네 값이 같은 행(앞뒤 공백 무시)은 첫 행만 남긴다 — 과목세특처럼 한 학생이 여러 행에
 * 나오는 양식이 있다. 같은 학번에 이름이 다른 행은 합치지 않는다(일반 파일과 같은 동작).
 */
export function toRosterTable(form: NeisExcelForm, fileHeaderRow: readonly unknown[], dataRows: readonly unknown[][], firstRow: number): RosterTable {
  const {read, eachRow} = formReader(form, fileHeaderRow)
  const rows: string[][] = []
  const rowNumbers: number[] = []
  const seen = new Set<string>()
  eachRow(dataRows, firstRow, (row, rowNo) => {
    const cells = [
      read(form.student.grade, row), read(form.student.classNum, row),
      read(form.student.number, row), read(form.student.nameHeader, row),
    ]
    const key = cells.map(c => c.trim()).join('\u0000')
    if (seen.has(key)) return
    seen.add(key)
    rows.push(cells)
    rowNumbers.push(rowNo)
  })
  return {headers: [...TYPE_B_IDENTITY_HEADERS], rows, rowNumbers}
}

/**
 * 나이스 기록 양식을 열 단위(B타입) 표로 바꾼다.
 *
 * - `dataRows[i]`는 파일의 `firstRow + 1 + i`행이다(머리글 다음 행부터). 빈 행은 미리
 *   거르지 말고 넘긴다 — 여기서 건너뛰어야 뒤 행의 번호가 파일과 맞는다.
 * - 빈 행은 조용히 건너뛴다. 학년·반·번호를 못 읽는 행, 활동 이름 칸이 빈 행은 뺀다.
 * - 같은 학생·같은 활동이 여러 행이면, 내용(앞뒤 공백 무시)이 같을 때 하나로 치고 그 행 번호를
 *   모두 남긴다. 내용이 다르면 어느 쪽이 정본인지 알 수 없으므로 `conflicts`로 돌려준다
 *   (받는 화면이 가져오기를 막는다).
 * - 내용의 빈 칸은 ''로 그대로 둔다(빈 기록도 가져온다).
 * - 표의 이름 칸은 그 학생의 첫 비지 않은 이름이다. 이름 판정에 쓰도록 이름이 있는 행을
 *   `names`에 모두 담는다.
 */
export function toTypeB(form: NeisExcelForm, fileHeaderRow: readonly unknown[], dataRows: readonly unknown[][], firstRow: number): TypeBTable {
  const fields = form.recordFields
  if (!fields) throw new Error(`'${form.displayName}' 양식에는 기록 칸이 없습니다.`)

  const {col, read, eachRow} = formReader(form, fileHeaderRow)
  const toPart = (s: string): number | null => {
    const t = s.trim()
    if (t === '') return null
    const n = Number(t)
    return isValidIdentityPart(n) ? n : null
  }

  interface Parsed { rowNo: number; studentKey: string; ident: [number, number, number]; name: string; activity: string; content: string }
  const parsed: Parsed[] = []
  const skipped: SkippedRow[] = []
  const names: TypeBName[] = []
  const spellings: Record<string, string[]> = {}
  const nameCol = col(form.student.nameHeader)
  const activityCol = col(fields.activityNameHeader)
  const contentCol = col(fields.contentHeader)

  eachRow(dataRows, firstRow, (row, rowNo) => {
    const grade = toPart(read(form.student.grade, row))
    const classNum = toPart(read(form.student.classNum, row))
    const number = toPart(read(form.student.number, row))
    if (grade === null || classNum === null || number === null) {
      skipped.push({row: rowNo, reason: 'identityUnreadable'})
      return
    }
    const name = String(row[nameCol] ?? '').trim()
    // 활동 이름이 빈 행도 학생은 읽을 수 있으므로 이름은 판정에 넣는다.
    if (name) names.push({grade, classNum, number, name, row: rowNo})
    const rawActivity = String(row[activityCol] ?? '').trim()
    const activity = unifyNotation(rawActivity)
    if (activity === '') {
      skipped.push({row: rowNo, reason: 'activityNameEmpty'})
      return
    }
    const seen = spellings[activity] ??= []
    if (!seen.includes(rawActivity)) seen.push(rawActivity)
    parsed.push({
      rowNo,
      studentKey: `${grade}-${classNum}-${number}`,
      ident: [grade, classNum, number],
      name,
      activity,
      content: String(row[contentCol] ?? ''),
    })
  })

  // 같은 학생·같은 활동: 내용이 같으면 하나(행 번호는 모두), 다르면 충돌.
  const groups = new Map<string, Parsed[]>()
  for (const p of parsed) {
    const k = `${p.studentKey}|${p.activity}`
    if (!groups.has(k)) groups.set(k, [])
    groups.get(k)!.push(p)
  }
  const conflicts: TypeBConflict[] = []
  const conflicted = new Set<string>()
  for (const [k, ps] of groups) {
    if (new Set(ps.map(p => p.content.trim())).size > 1) {
      const [g, c, n] = ps[0].ident
      conflicts.push({key: k, label: `${g}학년 ${c}반 ${n}번 · ${ps[0].activity}`, fileRows: ps.map(p => p.rowNo), activity: ps[0].activity})
      conflicted.add(k)
    }
  }

  const activities: string[] = []
  const students = new Map<string, {ident: [number, number, number]; name: string; cells: Map<string, {content: string; rows: number[]}>}>()
  for (const p of parsed) {
    if (!activities.includes(p.activity)) activities.push(p.activity)
    let s = students.get(p.studentKey)
    if (!s) {
      s = {ident: p.ident, name: p.name, cells: new Map()}
      students.set(p.studentKey, s)
    }
    if (!s.name) s.name = p.name
    const cell = s.cells.get(p.activity)
    if (cell) cell.rows.push(p.rowNo)
    // 충돌한 칸은 비워 둔다. 받는 화면이 충돌을 보고 가져오기를 막는다.
    else s.cells.set(p.activity, {content: conflicted.has(`${p.studentKey}|${p.activity}`) ? '' : p.content, rows: [p.rowNo]})
  }

  const list = [...students.values()]
  const rows = list.map(s => [
    String(s.ident[0]), String(s.ident[1]), String(s.ident[2]), s.name,
    ...activities.map(a => s.cells.get(a)?.content ?? ''),
  ])
  const cellRows = list.map(s => [
    [], [], [], [],
    ...activities.map(a => s.cells.get(a)?.rows ?? []),
  ])
  return {headers: [...TYPE_B_IDENTITY_HEADERS, ...activities], rows, cellRows, skipped, conflicts, names, spellings}
}
