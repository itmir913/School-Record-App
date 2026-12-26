/**
 * 학생 명단(학년·반·번호·이름) 해석. 모든 가져오기 화면이 같은 규칙을 쓴다
 * (docs/plans/roster-service.md "결정됨").
 *
 * - 빈 행 = 모든 칸이 빈 행뿐이다. 값이 일부라도 있는데 학생을 읽을 수 없는 행은 사유와 함께 제외한다.
 * - 학번 한 열도 읽는다. 학년·반·번호 열이 하나라도 있으면 그쪽이 우선이다.
 * - 같은 대상(명단 = 학생, 기록 = 학생+활동)이 여러 행이면 쓰는 값이 같을 때 하나로 치고,
 *   다르면 행 번호와 함께 충돌로 돌려준다(받는 화면이 막는다).
 * - 이름은 학생 단위로 파일 전체를 보고 정한다. 이름이 빈 행은 같은 학생의 이름 있는 행에 흡수된다.
 *   등록 화면은 끝내 이름이 없는 학생을 제외한다. 기록 가져오기는 새 학생인지를 DB가 알아야 하므로
 *   그 판정을 Rust(`preview_import_records`)가 한다.
 *
 * 화면마다 다른 것은 "한 행이 무엇을 쓰는가"뿐이다. DB·Store를 읽거나 쓰지 않는 순수 함수만 둔다.
 */

import {RECORD_COL_ALIASES, STUDENT_COL_ALIASES} from '../data/columnAliases'
import type {NeisExcelForm} from '../data/neisExcelForms'
import {isValidIdentityPart, parseStudentId} from './studentId'
import {detectColumns, isBlankRow} from './spreadsheet'
import {detectNeisForm, toRosterTable, toTypeB, type SkippedRow, type TypeBConflict, type TypeBName} from './neisImport'
import {activityNameKey} from './notation'
import {isBlankText} from './recordText'

type Row = readonly unknown[]

// ── 공용 형태 ─────────────────────────────────────────────────

export type RosterIssue = 'gradeInvalid' | 'classInvalid' | 'numberInvalid' | 'nameEmpty'
  | 'studentIdUnreadable' | 'identityUnreadable' | 'activityNameEmpty' | 'newStudentNameEmpty'

export const ROSTER_ISSUE_LABELS: Record<RosterIssue, string> = {
  gradeInvalid: '학년 오류',
  classInvalid: '반 오류',
  numberInvalid: '번호 오류',
  nameEmpty: '이름 없음',
  studentIdUnreadable: '학번을 읽을 수 없음',
  // 나이스 양식 변환(`toTypeB`)은 어느 칸이 틀렸는지 나누지 않는다.
  identityUnreadable: '학년·반·번호를 읽을 수 없음',
  activityNameEmpty: '활동 이름 칸이 빔',
  newStudentNameEmpty: '새 학생인데 이름이 없음',
}

export interface RosterColumns {
  grade: number | null
  classNum: number | null
  number: number | null
  name: number | null
  studentId: number | null
}

export interface RosterRow {
  grade: number
  classNum: number
  number: number
  /** 앞뒤 공백을 지운 이름. 비어 있을 수 있다. */
  name: string
  fileRow: number
  cells: readonly unknown[]
}

export interface RosterExcluded {
  fileRow: number
  issues: RosterIssue[]
}

export interface RosterDuplicate {
  key: string
  label: string
  fileRows: number[]
}

export type RosterIdMode = 'fields' | 'studentId'

const FIELD_LABELS: Record<string, string> = {
  grade: '학년', classNum: '반', number: '번호', name: '이름', studentId: '학번',
  activityName: '활동명', activityContent: '활동내용',
}

export const NO_VALID_STUDENTS = '유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.'

const EXCLUDED_ROWS_SHOWN = 5

export const studentKey = (r: {grade: number; classNum: number; number: number}) =>
    `${r.grade}-${r.classNum}-${r.number}`

export const identityLabel = (r: {grade: number; classNum: number; number: number}) =>
    `${r.grade}학년 ${r.classNum}반 ${r.number}번`

// ── 열 ───────────────────────────────────────────────────────

/** 학생 식별 열 자동 인식(학번 포함). 모든 화면이 같은 별칭표를 쓴다. */
export function detectRosterColumns(headers: readonly unknown[]): RosterColumns {
  return detectColumns(headers, STUDENT_COL_ALIASES) as unknown as RosterColumns
}

/** 학번 열이 있고 학년·반·번호 열이 하나도 없을 때만 학번 방식이다(규칙 6). */
export function rosterIdMode(cols: RosterColumns): RosterIdMode {
  return cols.studentId !== null && cols.grade === null && cols.classNum === null && cols.number === null
      ? 'studentId' : 'fields'
}

/** 지정된 열 중 같은 열을 두 필드 이상에 쓴 필드의 한국어 라벨(규칙 8). */
function reusedLabels(fields: Record<string, number | null>): string[] {
  const byCol = new Map<number, string[]>()
  for (const [k, v] of Object.entries(fields)) {
    if (v === null) continue
    if (!byCol.has(v)) byCol.set(v, [])
    byCol.get(v)!.push(k)
  }
  return [...byCol.values()].filter(ks => ks.length > 1).flat().map(k => FIELD_LABELS[k] ?? k)
}

const ROSTER_FIELDS = ['grade', 'classNum', 'number', 'name', 'studentId'] as const
export type RosterField = typeof ROSTER_FIELDS[number]

/**
 * 지금 식별 방식에서 쓰지 않는 식별 필드. 학년·반·번호 방식이면 학번, 학번 방식이면 학년·반·번호다.
 * 열이 지정돼 있어도(두 방식의 열이 모두 있는 파일) 쓰지 않는다.
 */
export function unusedRosterFields(cols: RosterColumns): RosterField[] {
  return rosterIdMode(cols) === 'studentId' ? ['grade', 'classNum', 'number'] : ['studentId']
}

/**
 * 미리보기 표의 학년·반·번호·이름 칸. 학번 방식이면 학번을 해석한 값이다(읽을 수 없으면 '?').
 * 학년·반·번호 방식이면 파일 값 그대로다. 열이 지정되지 않은 칸은 null.
 */
export function rosterPreviewCells(row: Row, cols: RosterColumns)
    : {grade: unknown; classNum: unknown; number: unknown; name: string | null} {
  const name = cols.name !== null ? String(row[cols.name] ?? '') : null
  if (rosterIdMode(cols) === 'studentId') {
    const p = parseStudentId(row[cols.studentId as number])
    return p ? {grade: p.grade, classNum: p.classNum, number: p.number, name}
        : {grade: '?', classNum: '?', number: '?', name}
  }
  const at = (c: number | null) => c !== null ? row[c] : null
  return {grade: at(cols.grade), classNum: at(cols.classNum), number: at(cols.number), name}
}

function identityFields(cols: RosterColumns): Record<string, number | null> {
  return rosterIdMode(cols) === 'studentId'
      ? {studentId: cols.studentId, name: cols.name}
      : {grade: cols.grade, classNum: cols.classNum, number: cols.number, name: cols.name}
}

/**
 * 열 지정의 문제(규칙 6·7·8). `missing`은 빠진 필수 열, `reused`는 같은 열을 함께 쓴 필드다.
 * 학년·반·번호·이름 또는 학번·이름이 모두 있으면 완전하다.
 */
export function rosterColumnProblems(cols: RosterColumns): {missing: string[]; reused: string[]} {
  const fields = identityFields(cols)
  return {
    missing: Object.entries(fields).filter(([, v]) => v === null).map(([k]) => FIELD_LABELS[k]),
    reused: reusedLabels(fields),
  }
}

/** 필수 열이 모두 지정됐는지. 화면이 따로 같은 식을 두지 않도록 여기 하나만 둔다. */
export function isAllMapped(cols: RosterColumns): boolean {
  return rosterColumnProblems(cols).missing.length === 0
}

// ── 행 ───────────────────────────────────────────────────────

/**
 * 표의 행을 학생 행과 제외 행으로 나눈다. 모든 칸이 빈 행은 조용히 건너뛴다.
 * 이름이 빈 행은 제외하지 않고 `name: ''`로 돌려준다(이름 판정은 학생 단위로 따로 한다).
 * `table.rowNumbers[i]`는 `table.rows[i]`의 파일 행 번호다.
 */
export function parseRoster(table: {rows: readonly Row[]; rowNumbers: readonly number[]}, cols: RosterColumns)
    : {rows: RosterRow[]; excluded: RosterExcluded[]} {
  const mode = rosterIdMode(cols)
  const missing = rosterColumnProblems(cols).missing.filter(l => l !== FIELD_LABELS.name)
  if (missing.length > 0) throw new Error(`학생 식별 열이 지정되지 않았습니다: ${missing.join(', ')}`)

  const rows: RosterRow[] = []
  const excluded: RosterExcluded[] = []
  table.rows.forEach((row, i) => {
    if (isBlankRow(row)) return
    const fileRow = table.rowNumbers[i]
    const issues: RosterIssue[] = []
    let grade: number, classNum: number, number: number
    if (mode === 'studentId') {
      const p = parseStudentId(row[cols.studentId as number])
      if (!p) {
        excluded.push({fileRow, issues: ['studentIdUnreadable']})
        return
      }
      grade = p.grade
      classNum = p.classNum
      number = p.number
    } else {
      grade = Number(row[cols.grade as number])
      classNum = Number(row[cols.classNum as number])
      number = Number(row[cols.number as number])
    }
    // 1 이상의 정수만. 0(학번 '0101'), 음수(DB CHECK), 소수(i64 역직렬화 실패)가 여기서 걸린다.
    if (!isValidIdentityPart(grade)) issues.push('gradeInvalid')
    if (!isValidIdentityPart(classNum)) issues.push('classInvalid')
    if (!isValidIdentityPart(number)) issues.push('numberInvalid')
    if (issues.length > 0) {
      excluded.push({fileRow, issues})
      return
    }
    const name = cols.name !== null ? String(row[cols.name] ?? '').trim() : ''
    rows.push({grade, classNum, number, name, fileRow, cells: row})
  })
  return {rows, excluded}
}

/**
 * 판정 순서 ①. 같은 학생의 이름 있는 행이 한 이름뿐이면 그 학생의 빈 이름 행에 채운다(행 순서 무관).
 * 서로 다른 이름이 있으면 그대로 둔다 — 다음 단계(`mergeRows`)가 충돌로 알린다.
 */
export function resolveNames<T extends RosterRow>(rows: readonly T[]): T[] {
  const named = new Map<string, Set<string>>()
  for (const r of rows) {
    if (!r.name) continue
    const k = studentKey(r)
    if (!named.has(k)) named.set(k, new Set())
    named.get(k)!.add(r.name)
  }
  return rows.map(r => {
    if (r.name) return r
    const names = named.get(studentKey(r))
    return names && names.size === 1 ? {...r, name: [...names][0]} : r
  })
}

/**
 * 규칙 2. `target`이 같은 행끼리 `written`이 모두 같으면 첫 행 하나로 합치고 행 번호를 모두 남긴다.
 * 하나라도 다르면 그 대상은 결과에서 빼고 `conflicts`로 돌려준다. 결과 순서는 대상이 처음 나온 순서다.
 */
export function mergeRows<T extends {fileRow: number; fileRows?: readonly number[]}>(
    rows: readonly T[],
    target: (r: T) => string,
    written: (r: T) => string,
    label: (r: T) => string = target,
): {rows: (T & {fileRows: number[]})[]; conflicts: RosterDuplicate[]} {
  const groups = new Map<string, T[]>()
  for (const r of rows) {
    const k = target(r)
    if (!groups.has(k)) groups.set(k, [])
    groups.get(k)!.push(r)
  }
  const rowsOf = (rs: T[]) =>
      [...new Set(rs.flatMap(r => r.fileRows ?? [r.fileRow]))].sort((a, b) => a - b)
  const out: (T & {fileRows: number[]})[] = []
  const conflicts: RosterDuplicate[] = []
  for (const [key, rs] of groups) {
    if (new Set(rs.map(written)).size > 1) conflicts.push({key, label: label(rs[0]), fileRows: rowsOf(rs)})
    else out.push({...rs[0], fileRows: rowsOf(rs)})
  }
  return {rows: out, conflicts}
}

/**
 * 판정 순서 ③(등록 화면). 이름이 끝내 없는 학생을 빼고, 그 학생의 모든 행 번호를 제외로 돌려준다.
 * 등록 화면에서는 모든 학생이 새 학생 후보라 이름 없는 학생은 곧 오류다.
 */
export function requireNames<T extends RosterRow & {fileRows: number[]}>(rows: readonly T[])
    : {rows: T[]; excluded: RosterExcluded[]} {
  const kept: T[] = []
  const excluded: RosterExcluded[] = []
  for (const r of rows) {
    if (r.name) kept.push(r)
    else for (const fileRow of r.fileRows) excluded.push({fileRow, issues: ['nameEmpty']})
  }
  return {rows: kept, excluded}
}

const byFileRow = (a: RosterExcluded, b: RosterExcluded) => a.fileRow - b.fileRow

/** 등록 화면의 명단: 해석 → 이름 결정 → 중복 합치기 → 이름 확인. */
export function buildRoster(table: {rows: readonly Row[]; rowNumbers: readonly number[]}, cols: RosterColumns) {
  const parsed = parseRoster(table, cols)
  const merged = mergeRows(resolveNames(parsed.rows), studentKey, r => r.name, identityLabel)
  const required = requireNames(merged.rows)
  return {
    students: required.rows,
    excluded: [...parsed.excluded, ...required.excluded].sort(byFileRow),
    conflicts: merged.conflicts,
  }
}

// ── 안내 문구 ──────────────────────────────────────────────────

/** 규칙 5: '3행(학년 오류), 7행(이름 없음) 외 N행'. 제외가 없으면 ''. */
export function formatExcluded(excluded: readonly RosterExcluded[]): string {
  const sorted = [...excluded].sort(byFileRow)
  const shown = sorted.slice(0, EXCLUDED_ROWS_SHOWN)
      .map(e => `${e.fileRow}행(${e.issues.map(i => ROSTER_ISSUE_LABELS[i]).join(', ')})`)
      .join(', ')
  const more = sorted.length > EXCLUDED_ROWS_SHOWN ? ` 외 ${sorted.length - EXCLUDED_ROWS_SHOWN}행` : ''
  return shown + more
}

const DUPLICATE_LEADS = {
  roster: '파일 안에 같은 학번인데 이름이 서로 다른 행이 있습니다',
  record: '파일 안에 같은 학생·같은 활동의 내용이 서로 다른 행이 있습니다',
} as const

/** 충돌 오류 문구. Rust(`student.rs`·`record.rs`)의 거부 문구와 같은 꼴이다. */
export function formatDuplicates(conflicts: readonly RosterDuplicate[], kind: keyof typeof DUPLICATE_LEADS): string {
  const list = conflicts
      .map(c => `${c.label}(${c.fileRows.map(r => `${r}행`).join(', ')})`)
      .join(', ')
  return `${DUPLICATE_LEADS[kind]}: ${list}. 한 줄만 남기고 다시 시도해주세요.`
}

// ── 명단 파일 (학생 일괄 추가·영역 일괄 배정) ─────────────────────

const NEIS_ROSTER_COLS: RosterColumns = {grade: 0, classNum: 1, number: 2, name: 3, studentId: null}

export interface RosterTable {
  headers: string[]
  rows: unknown[][]
  /** rows[i]의 파일 행 번호 */
  rowNumbers: number[]
  neisForm: NeisExcelForm | null
  /** 자동 인식한 열(나이스 양식이면 고정 열) */
  cols: RosterColumns
}

/**
 * 파일 표(1행 = 머리글)를 명단 표로 읽는다. 나이스 양식이면 학년·반·번호·이름만 뽑은 4열 표다.
 * 빈 행도 남긴다 — 걸러 내는 것은 `parseRoster`가 한다(행 번호가 파일과 맞는다).
 */
export function readRosterTable(fileRows: unknown[][], firstRow: number): RosterTable {
  const form = detectNeisForm(fileRows[0], 'studentRoster')
  if (form) {
    const t = toRosterTable(form, fileRows[0], fileRows.slice(1), firstRow)
    return {headers: t.headers, rows: t.rows, rowNumbers: t.rowNumbers, neisForm: form, cols: {...NEIS_ROSTER_COLS}}
  }
  const headers = fileRows[0].map(h => String(h ?? '').trim())
  const rows = fileRows.slice(1)
  return {
    headers, rows, rowNumbers: rows.map((_, i) => firstRow + 1 + i), neisForm: null,
    cols: detectRosterColumns(headers),
  }
}

export type RosterFileResult =
    | {error: string}
    | {error: null; students: (RosterRow & {fileRows: number[]})[]; excluded: RosterExcluded[]}

/**
 * 열을 손으로 고를 수 없는 화면(영역 일괄 배정)용: 파일을 읽어 자동 인식한 열로 명단을 만든다.
 * 열을 못 찾았거나, 충돌이 있거나, 남는 학생이 없으면 오류다(아무것도 저장하지 않게).
 */
export function rosterFromFile(fileRows: unknown[][], firstRow: number): RosterFileResult {
  const t = readRosterTable(fileRows, firstRow)
  const problems = rosterColumnProblems(t.cols)
  if (problems.missing.length > 0) {
    return {error: `열 자동 감지 실패: [${problems.missing.join(', ')}] 열을 찾을 수 없습니다. 샘플 파일 양식을 확인해 주세요.`}
  }
  if (problems.reused.length > 0) {
    return {error: `같은 열이 여러 필드로 인식되었습니다: [${problems.reused.join(', ')}]. 머리글을 확인해 주세요.`}
  }
  const r = buildRoster(t, t.cols)
  if (r.conflicts.length > 0) return {error: formatDuplicates(r.conflicts, 'roster')}
  if (r.students.length === 0) {
    const why = formatExcluded(r.excluded)
    return {error: why ? `${NO_VALID_STUDENTS} 제외한 행: ${why}` : NO_VALID_STUDENTS}
  }
  return {error: null, students: r.students, excluded: r.excluded}
}

// ── 기록 가져오기 (ImportSection) ──────────────────────────────

export interface ImportColumns extends RosterColumns {
  activityName: number | null
  activityContent: number | null
}

/** 기록 가져오기의 열 자동 인식: 학생 열(학번 포함)과 기록 열. */
export function detectImportColumns(headers: readonly unknown[]): {cols: ImportColumns; idMode: RosterIdMode} {
  const cols = {
    ...detectRosterColumns(headers),
    ...(detectColumns(headers, RECORD_COL_ALIASES) as unknown as Pick<ImportColumns, 'activityName' | 'activityContent'>),
  }
  return {cols, idMode: rosterIdMode(cols)}
}

/** 화면에서 고른 식별 방식에 맞춰 쓰지 않는 식별 열을 지운다. */
export function importIdentityColumns(cols: ImportColumns, idMode: RosterIdMode): RosterColumns {
  return idMode === 'studentId'
      ? {grade: null, classNum: null, number: null, name: cols.name, studentId: cols.studentId}
      : {grade: cols.grade, classNum: cols.classNum, number: cols.number, name: cols.name, studentId: null}
}

/**
 * B타입의 활동 열: 식별 열을 뺀 머리글. 식별 열은 지금 방식에서 지정한 열과, 머리글에서 자동 인식한
 * **두 방식의** 식별 열(학번, 학년·반·번호·이름)이다. 학번과 학년·반·번호가 함께 든 파일에서
 * 쓰지 않는 쪽 열이 활동이 되어 기록으로 들어가지 않게 한다.
 */
export function importActivityColumns(headers: readonly string[], cols: ImportColumns, idMode: RosterIdMode)
    : {name: string; index: number}[] {
  const detected = detectRosterColumns(headers)
  const identity = new Set<number>()
  for (const f of ROSTER_FIELDS) {
    const v = detected[f]
    if (v !== null) identity.add(v)
  }
  for (const v of Object.values(importIdentityColumns(cols, idMode))) {
    if (v !== null) identity.add(v)
  }
  return headers.map((name, index) => ({name, index})).filter(({index}) => !identity.has(index))
}

/** 기록 가져오기의 열 문제. 이름 열은 선택이고, A타입은 활동명·활동내용 열이 필수다. */
export function importColumnProblems(cols: ImportColumns, idMode: RosterIdMode, fileType: 'A' | 'B' | null)
    : {missing: string[]; reused: string[]} {
  // 식별 방식은 화면에서 고른 값이다(열에서 다시 추정하지 않는다).
  const fields: Record<string, number | null> = idMode === 'studentId'
      ? {studentId: cols.studentId, name: cols.name}
      : {grade: cols.grade, classNum: cols.classNum, number: cols.number, name: cols.name}
  if (fileType === 'A') {
    fields.activityName = cols.activityName
    fields.activityContent = cols.activityContent
  }
  return {
    missing: Object.entries(fields).filter(([k, v]) => v === null && k !== 'name').map(([k]) => FIELD_LABELS[k]),
    reused: reusedLabels(fields),
  }
}

export interface ImportTable {
  headers: string[]
  rows: unknown[][]
  rowNumbers: number[]
  /** 나이스 양식일 때만: rows[i][j]가 온 파일 행 번호들 */
  cellRows: number[][][] | null
  idMode: RosterIdMode
  cols: ImportColumns
}

export interface ImportTableResult {
  neisForm: NeisExcelForm | null
  /** 나이스 양식 변환에서 뺀 행 */
  neisExcluded: RosterExcluded[]
  /** 나이스 양식에서 같은 학생·같은 활동의 내용이 다른 행. 가져오지 않는 활동의 것은 무시한다. */
  neisConflicts: TypeBConflict[]
  /** 나이스 양식의 이름 있는 행 전부(이름 판정용) */
  neisNames: TypeBName[]
  /** 나이스 양식의 통일 표기 활동 이름 → 원문 표기들. 기존 활동 매칭(`matchActivity`)에 넘긴다. */
  neisSpellings: Record<string, string[]>
  /** null이면 나이스 양식인데 가져올 행이 없다(가져올 행 없음 배너만 보인다). */
  table: ImportTable | null
}

function neisSkippedToExcluded(skipped: readonly SkippedRow[]): RosterExcluded[] {
  return skipped.map(s => ({fileRow: s.row, issues: [s.reason]}))
}

/** 파일 표(1행 = 머리글)를 가져오기 화면의 표로 바꾼다. 나이스 양식이면 B타입으로 바꾼다. */
export function readImportTable(rows: unknown[][], firstRow: number): ImportTableResult {
  const form = detectNeisForm(rows[0], 'recordImport')
  if (form) {
    const t = toTypeB(form, rows[0], rows.slice(1), firstRow)
    const base = {neisForm: form, neisExcluded: neisSkippedToExcluded(t.skipped), neisConflicts: t.conflicts, neisNames: t.names, neisSpellings: t.spellings}
    if (t.rows.length === 0) return {...base, table: null}
    return {
      ...base,
      table: {
        headers: t.headers,
        rows: t.rows,
        // 학생 한 줄의 대표 행 번호(가장 앞 행). 식별 값은 변환에서 이미 검사했다.
        rowNumbers: t.cellRows.map(cr => Math.min(...cr.flat())),
        cellRows: t.cellRows,
        idMode: 'fields',
        cols: {...NEIS_ROSTER_COLS, activityName: null, activityContent: null},
      },
    }
  }
  const headers = rows[0].map(h => String(h ?? '').trim())
  // 모든 칸이 빈 행은 건너뛰되 파일 행 번호는 함께 둔다.
  const data: unknown[][] = []
  const rowNumbers: number[] = []
  rows.slice(1).forEach((r, i) => {
    if (isBlankRow(r)) return
    data.push(r)
    rowNumbers.push(firstRow + 1 + i)
  })
  return {
    neisForm: null, neisExcluded: [], neisConflicts: [], neisNames: [], neisSpellings: {},
    table: {headers, rows: data, rowNumbers, cellRows: null, ...detectImportColumns(headers)},
  }
}

export interface StudentIdPreviewRow {
  raw: unknown
  grade: number | '?'
  classNum: number | '?'
  number: number | '?'
  error: boolean
}

/** Step 3의 학번 해석 미리보기. */
export function studentIdPreview(rows: readonly Row[], col: number | null): StudentIdPreviewRow[] {
  if (col === null) return []
  return rows.map(row => {
    const raw = row[col]
    const p = parseStudentId(raw)
    if (!p) return {raw, grade: '?', classNum: '?', number: '?', error: true}
    // 파싱은 됐지만 0이 섞인 경우('0101' → 학년 0)도 가져오기에서 빠지므로 오류로 표시한다.
    const ok = [p.grade, p.classNum, p.number].every(isValidIdentityPart)
    return {raw, ...p, error: !ok}
  })
}

export interface ImportPendingRecord {
  grade: number
  class_num: number
  number: number
  /** 이 기록의 첫 행의 이름. 비어 있으면 null(이름 판정은 names와 함께 Rust가 한다). */
  name: string | null
  /** 기존 활동 id, 또는 0(새로 만들 활동) */
  activity_id: number
  activity_name: string
  content: string
  /** 이 기록이 온 파일 행 번호들 */
  rows: number[]
  previewKey: string
}

/** Rust `ImportStudentName`과 같은 꼴. */
export interface ImportStudentName {
  grade: number
  class_num: number
  number: number
  name: string
  row: number
}

export interface ImportCollectParams {
  fileType: 'A' | 'B' | null
  table: Pick<ImportTable, 'rows' | 'rowNumbers' | 'cellRows'>
  cols: ImportColumns
  idMode: RosterIdMode
  /** B타입의 활동 열(식별 열을 뺀 머리글) */
  activityCols: readonly {name: string; index: number}[]
  /** 활동 이름 → 기존 활동 id, 0(새로 만들기), skipActivity(가져오지 않음) */
  matchMap: Readonly<Record<string, number>>
  skipActivity: number
  /** 나이스 엑셀이면 true. 빈 칸도 기록으로 넣는다. */
  keepEmptyContent: boolean
  /** 나이스 양식이면 변환이 모은 이름 행. 없으면 표의 이름 칸에서 모은다. */
  neisNames?: readonly TypeBName[] | null
  /** 기존 활동 id → DB의 활동 이름. 충돌 안내에 파일 열 이름 대신 연결한 활동 이름을 쓴다(Rust와 같은 꼴). */
  activityNames?: Readonly<Record<number, string>>
}

export interface ImportCollectResult {
  records: ImportPendingRecord[]
  /** 학생을 읽을 수 없거나 활동 이름이 빈 행 */
  excluded: RosterExcluded[]
  /** 같은 학생·같은 활동인데 내용이 다른 행. 하나라도 있으면 가져오지 않는다. */
  conflicts: RosterDuplicate[]
  /** 읽을 수 있는 모든 행의 비지 않은 이름(기록이 되지 않는 행 포함) */
  names: ImportStudentName[]
}

/**
 * 파일 행을 가져올 기록으로 모은다(미리보기 전 단계). 중복 키는 학생 + 해석된 활동
 * (기존 활동 id, 또는 새 활동 이름)이고, 가져오지 않는 활동은 빼고 본다.
 */
export function collectImportRecords(p: ImportCollectParams): ImportCollectResult {
  const m = p.cols
  const parsed = parseRoster(p.table, importIdentityColumns(m, p.idMode))
  const excluded = [...parsed.excluded]
  const indexOf = new Map(p.table.rows.map((row, i) => [row as readonly unknown[], i]))

  const names: ImportStudentName[] = p.neisNames
      ? p.neisNames.map(n => ({grade: n.grade, class_num: n.classNum, number: n.number, name: n.name, row: n.row}))
      : parsed.rows.filter(r => r.name).map(r => ({grade: r.grade, class_num: r.classNum, number: r.number, name: r.name, row: r.fileRow}))

  interface Candidate extends RosterRow {
    actName: string
    activity_id: number
    content: string
    fileRows: number[]
  }
  const candidates: Candidate[] = []
  const add = (r: RosterRow, actName: string, content: string, fileRows: number[]) => {
    const activity_id = p.matchMap[actName]
    if (activity_id === undefined || activity_id === p.skipActivity) return
    candidates.push({...r, actName, activity_id, content, fileRow: fileRows[0], fileRows})
  }

  for (const r of parsed.rows) {
    if (p.fileType === 'A') {
      const actName = String(r.cells[m.activityName as number] ?? '').trim()
      const rawContent = String(r.cells[m.activityContent as number] ?? '')
      if (isBlankText(rawContent)) continue // 적을 내용이 없는 행(이름은 names에 들어갔다)
      if (!actName) {
        excluded.push({fileRow: r.fileRow, issues: ['activityNameEmpty']})
        continue
      }
      add(r, actName, rawContent.trim(), [r.fileRow])
    } else {
      const cellRows = p.table.cellRows?.[indexOf.get(r.cells) as number] ?? null
      for (const {name: actName, index} of p.activityCols) {
        const rawContent = String(r.cells[index] ?? '')
        // 공백뿐인 칸은 빈 칸이다(`isBlankText`). 저장 값도 ''이 된다.
        const content = isBlankText(rawContent) ? '' : rawContent.trim()
        // A·B타입 파일의 빈 칸은 "적지 않음"이라 건너뛴다. 나이스 엑셀의 빈 칸은 나이스의
        // 현재 상태라 그대로 넣는다(기존 내용이 지워진다 — Step 5에서 '삭제됨'으로 보인다).
        if (!content && !p.keepEmptyContent) continue
        const fileRows = cellRows ? cellRows[index] : [r.fileRow]
        // 나이스 표에서 그 학생의 행이 없던 칸이다. 파일에 없는 기록은 만들지 않는다.
        if (fileRows.length === 0) continue
        add(r, actName, content, fileRows)
      }
    }
  }

  // 해석된 활동의 이름: 기존 활동은 DB의 이름, 새 활동은 만들 이름(= 파일 열 이름).
  const activityLabelOf = (c: Candidate) =>
      (c.activity_id > 0 ? p.activityNames?.[c.activity_id] : undefined) ?? newActivityName(c)
  // 새 활동은 표기를 맞춘 이름으로 묶는다. 한 파일의 표기만 다른 두 이름이 활동 둘을 만들지 않게,
  // 만들 이름은 그 키에서 처음 나온 이름 하나로 보낸다.
  const firstNameOfKey = new Map<string, string>()
  for (const c of candidates) {
    if (c.activity_id > 0) continue
    const k = activityNameKey(c.actName)
    if (!firstNameOfKey.has(k)) firstNameOfKey.set(k, c.actName)
  }
  const newActivityName = (c: Candidate) => firstNameOfKey.get(activityNameKey(c.actName)) ?? c.actName
  const recordKey = (c: Candidate) =>
      `${studentKey(c)}|${c.activity_id > 0 ? `id:${c.activity_id}` : `new:${activityNameKey(c.actName)}`}`
  const merged = mergeRows(candidates, recordKey, c => c.content, c => `${identityLabel(c)} · ${activityLabelOf(c)}`)
  const records = merged.rows.map(c => ({
    grade: c.grade,
    class_num: c.classNum,
    number: c.number,
    name: c.name || null,
    activity_id: c.activity_id,
    activity_name: c.activity_id > 0 ? c.actName : newActivityName(c),
    content: c.content,
    rows: c.fileRows,
    // 합친 뒤에는 대상마다 하나뿐이라 미리보기 항목의 key로 쓴다.
    previewKey: recordKey(c),
  }))
  return {records, excluded: excluded.sort(byFileRow), conflicts: merged.conflicts, names}
}

/** 나이스 변환 충돌 중 가져오는 활동의 것만(가져오지 않음으로 고른 활동은 빼고 본다). */
export function activeNeisConflicts(conflicts: readonly TypeBConflict[], matchMap: Readonly<Record<string, number>>, skipActivity: number): RosterDuplicate[] {
  return conflicts
      .filter(c => matchMap[c.activity] !== undefined && matchMap[c.activity] !== skipActivity)
      .map(({key, label, fileRows}) => ({key, label, fileRows}))
}

/** Rust 미리보기가 제외한 학생(새 학생인데 이름 없음)을 행 단위 제외 안내로 바꾼다. */
export function studentExclusionsToRows(excluded: readonly {rows: number[]; reason: string}[]): RosterExcluded[] {
  return excluded.flatMap(e => e.rows.map(fileRow => ({fileRow, issues: [e.reason as RosterIssue]})))
}
