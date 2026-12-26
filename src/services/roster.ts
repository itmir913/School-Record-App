/**
 * 학생 명단(학년·반·번호·이름) 해석.
 *
 * 지금은 세 화면(기록 가져오기·학생 일괄 추가·영역 일괄 배정)의 해석을 **각 화면 그대로**
 * 옮겨 둔 단계다(docs/plans/roster-service.md 커밋 1). 화면마다 빈 행·빈 이름·중복을 다르게
 * 다루는 것도 현행 그대로이고, `roster.test.ts`가 그 동작을 고정한다. 통일 규칙은 다음 단계에서
 * 이 함수들을 공용 함수로 합치며 적용한다.
 *
 * DB·Store를 읽거나 쓰지 않는 순수 함수만 둔다.
 */

import {RECORD_COL_ALIASES, STUDENT_COL_ALIASES} from '../data/columnAliases'
import type {NeisExcelForm} from '../data/neisExcelForms'
import {isValidIdentityPart, parseStudentId} from './studentId'
import {detectColumns, isBlankRow} from './spreadsheet'
import {detectNeisForm, toRosterTable, toTypeB, type SkippedRow} from './neisImport'

type Row = readonly unknown[]
type ColMap = Record<string, number | null>

// ── 기록 가져오기 (ImportSection) ──────────────────────────────

export type ImportIdMode = 'fields' | 'studentId'

export interface ImportColMap {
  grade: number | null
  classNum: number | null
  number: number | null
  name: number | null
  activityName: number | null
  activityContent: number | null
  studentId: number | null
}

const IMPORT_COL_ALIASES = {...STUDENT_COL_ALIASES, ...RECORD_COL_ALIASES}

/** 열 자동 인식. 학번 열만 있고 학년·반·번호 열이 하나도 없으면 학번 방식으로 바꾼다. */
export function importDetectColumns(headers: readonly unknown[]): {colMap: ImportColMap; idMode: ImportIdMode} {
  const map = detectColumns(headers, IMPORT_COL_ALIASES) as unknown as ImportColMap
  if (map.studentId !== null && map.grade === null && map.classNum === null && map.number === null) {
    return {colMap: map, idMode: 'studentId'}
  }
  return {colMap: map, idMode: 'fields'}
}

export interface ImportTableResult {
  neisForm: NeisExcelForm | null
  neisSkipped: SkippedRow[]
  /** null이면 나이스 양식인데 가져올 행이 없다(가져올 행 없음 배너만 보인다). */
  table: null | {
    headers: string[]
    data: unknown[][]
    idMode: ImportIdMode
    colMap: ImportColMap
  }
}

/** 파일 표(1행 = 머리글)를 가져오기 화면의 표로 바꾼다. 나이스 양식이면 B타입으로 바꾼다. */
export function importReadTable(rows: unknown[][], firstRow: number): ImportTableResult {
  // 1행을 한 번 들여다본다. 나이스 양식이면 B타입으로 바꿔 넣고, 아니면 기존 길.
  const form = detectNeisForm(rows[0], 'recordImport')
  if (form) {
    const t = toTypeB(form, rows[0], rows.slice(1), firstRow)
    if (t.rows.length === 0) return {neisForm: form, neisSkipped: t.skipped, table: null}
    return {
      neisForm: form,
      neisSkipped: t.skipped,
      table: {
        headers: t.headers,
        data: t.rows,
        idMode: 'fields',
        colMap: {
          grade: 0, classNum: 1, number: 2, name: 3,
          activityName: null, activityContent: null, studentId: null,
        },
      },
    }
  }
  const headers = rows[0].map(h => String(h ?? '').trim())
  // 빈 행은 건너뛴다. 남기면 "학년·반·번호를 읽을 수 없는 행"으로 세어진다.
  const data = rows.slice(1).filter(r => !isBlankRow(r))
  return {neisForm: null, neisSkipped: [], table: {headers, data, ...importDetectColumns(headers)}}
}

export interface ImportIdentity {
  grade: number
  class_num: number
  number: number
}

export function importResolveIdentity(row: Row, m: ImportColMap, idMode: ImportIdMode): ImportIdentity | null {
  let identity: ImportIdentity
  if (idMode === 'studentId') {
    const p = parseStudentId(row[m.studentId as number])
    if (!p) return null
    identity = {grade: p.grade, class_num: p.classNum, number: p.number}
  } else {
    identity = {
      grade: Number(row[m.grade as number]),
      class_num: Number(row[m.classNum as number]),
      number: Number(row[m.number as number]),
    }
  }
  // 두 경로 모두 1 이상의 정수만 허용한다. 학번 '0101'처럼 0이 나오는 경우,
  // 음수(백엔드 CHECK 제약), 소수(i64 역직렬화 실패)가 모두 여기서 걸린다.
  if (!Object.values(identity).every(isValidIdentityPart)) return null
  return identity
}

export interface StudentIdPreviewRow {
  raw: unknown
  grade: number | '?'
  classNum: number | '?'
  number: number | '?'
  error: boolean
}

/** Step 3의 학번 해석 미리보기. */
export function importStudentIdPreview(rows: readonly Row[], col: number | null): StudentIdPreviewRow[] {
  if (col === null) return []
  return rows.map(row => {
    const raw = row[col]
    const p = parseStudentId(raw)
    if (!p) return {raw, grade: '?', classNum: '?', number: '?', error: true}
    // 파싱은 됐지만 0이 섞인 경우('0101' → 학년 0)도 임포트에서 빠지므로 오류로 표시한다.
    const ok = [p.grade, p.classNum, p.number].every(isValidIdentityPart)
    return {raw, ...p, error: !ok}
  })
}

export interface ImportPendingRecord {
  grade: number
  class_num: number
  number: number
  name: string | null
  activity_id: number
  activity_name: string
  content: string
  previewKey: string
}

export interface ImportCollectParams {
  fileType: 'A' | 'B' | null
  rows: readonly Row[]
  colMap: ImportColMap
  idMode: ImportIdMode
  /** B타입의 활동 열(식별 열을 뺀 머리글) */
  activityCols: readonly {name: string; index: number}[]
  /** 활동 이름 → 기존 활동 id, 0(새로 만들기), skipActivity(가져오지 않음) */
  matchMap: Readonly<Record<string, number>>
  skipActivity: number
  /** 나이스 엑셀이면 true. 빈 칸도 기록으로 넣는다. */
  keepEmptyContent: boolean
}

export interface ImportCollectResult {
  records: ImportPendingRecord[]
  /** 학번을 해석하지 못해 빠진 행 수 */
  skippedRowCount: number
  /** 같은 학생·같은 활동이 다시 나와 앞 행을 대신한 수 */
  duplicateRowCount: number
}

/** 파일 행을 가져올 기록으로 모은다(미리보기 전 단계). */
export function importCollectRecords(p: ImportCollectParams): ImportCollectResult {
  const m = p.colMap
  let skippedRowCount = 0
  let duplicateRowCount = 0
  // 같은 학생·같은 활동은 하나만 남긴다(파일에서 뒤에 나온 행). 둘 다 보내면 미리보기 체크가
  // 하나로 묶이고 저장에서 뒤 행이 앞 행을 조용히 덮는다 — 그 수를 화면에 알린다.
  const byKey = new Map<string, ImportPendingRecord>()
  function pushRec(rec: ImportPendingRecord) {
    if (byKey.has(rec.previewKey)) duplicateRowCount++
    byKey.set(rec.previewKey, rec)
  }

  function buildPending(row: Row, identity: ImportIdentity, actName: string, activity_id: number, content: string): ImportPendingRecord {
    const name = m.name !== null ? (String(row[m.name] ?? '').trim() || null) : null
    const previewKey = activity_id > 0
        ? `${activity_id}-${identity.grade}-${identity.class_num}-${identity.number}`
        : `new-${actName}-${identity.grade}-${identity.class_num}-${identity.number}`
    return {
      grade: identity.grade,
      class_num: identity.class_num,
      number: identity.number,
      name,
      activity_id,
      activity_name: actName,
      content,
      previewKey
    }
  }

  if (p.fileType === 'A') {
    for (const row of p.rows) {
      const identity = importResolveIdentity(row, m, p.idMode)
      if (!identity) {
        skippedRowCount++
        continue
      }
      const actName = String(row[m.activityName as number] ?? '').trim()
      const content = String(row[m.activityContent as number] ?? '').trim()
      if (!actName || !content) continue
      const activity_id = p.matchMap[actName]
      if (activity_id === undefined || activity_id === p.skipActivity) continue
      pushRec(buildPending(row, identity, actName, activity_id, content))
    }
  } else {
    for (const row of p.rows) {
      const identity = importResolveIdentity(row, m, p.idMode)
      if (!identity) {
        skippedRowCount++
        continue
      }
      for (const {name: actName, index} of p.activityCols) {
        const content = String(row[index] ?? '').trim()
        // A·B타입 파일의 빈 칸은 "적지 않음"이라 건너뛴다. 나이스 엑셀의 빈 칸은 나이스의
        // 현재 상태라 그대로 넣는다(기존 내용이 지워진다 — Step 5에서 '삭제됨'으로 보인다).
        if (!content && !p.keepEmptyContent) continue
        const activity_id = p.matchMap[actName]
        if (activity_id === undefined || activity_id === p.skipActivity) continue
        pushRec(buildPending(row, identity, actName, activity_id, content))
      }
    }
  }

  return {records: [...byKey.values()], skippedRowCount, duplicateRowCount}
}

const NEIS_SKIP_LABELS: Record<string, string> = {
  identityUnreadable: '학년·반·번호를 읽을 수 없는 행',
  activityNameEmpty: '활동 이름 칸이 빈 행',
  duplicateStudentActivity: '같은 학생·같은 활동이 두 번 이상 나온 행',
}
const SKIP_ROWS_SHOWN = 5

/** 나이스 양식에서 뺀 행을 이유별 한 줄로: '라벨: 4행, 9행 … 외 N행' */
export function formatNeisSkipLines(skipped: readonly SkippedRow[]): string[] {
  const byReason = new Map<string, number[]>()
  for (const s of skipped) {
    if (!byReason.has(s.reason)) byReason.set(s.reason, [])
    byReason.get(s.reason)!.push(s.row)
  }
  return [...byReason].map(([reason, rows]) => {
    const shown = rows.slice(0, SKIP_ROWS_SHOWN).map(r => `${r}행`).join(', ')
    const more = rows.length > SKIP_ROWS_SHOWN ? ` 외 ${rows.length - SKIP_ROWS_SHOWN}행` : ''
    return `${NEIS_SKIP_LABELS[reason] ?? reason}: ${shown}${more}`
  })
}

// ── 학생 일괄 추가 (StudentBulkImportModal) ─────────────────────

const NO_VALID_STUDENTS = '유효한 학생 데이터가 없습니다. 학년·반·번호·이름을 모두 확인해 주세요.'

export interface StudentBulkTableResult {
  neisForm: NeisExcelForm | null
  /** 있으면 화면에 오류로 보이고 표는 없다. */
  error: string | null
  table: null | {
    headers: string[]
    data: unknown[][]
    /** 나이스 양식일 때만. data[i]의 파일 행 번호 */
    rowNumbers: number[] | null
    /** 일반 파일일 때만. 데이터 첫 행의 파일 행 번호 */
    dataFirstRow: number | null
    colMap: ColMap
  }
}

export function studentBulkReadTable(rows: unknown[][], firstRow: number): StudentBulkTableResult {
  // 1행을 한 번 들여다본다. 나이스 엑셀이면 학년·반·번호·이름만 뽑은 4열 표로 바꿔
  // 넘긴다. 검증·미리보기·저장은 일반 파일과 같은 길이다.
  const form = detectNeisForm(rows[0], 'studentRoster')
  if (form) {
    const t = toRosterTable(form, rows[0], rows.slice(1), firstRow)
    if (t.rows.length === 0) {
      // 비어 있는 화면만 남기지 않는다(영역 일괄배정과 같은 문구).
      return {neisForm: form, error: NO_VALID_STUDENTS, table: null}
    }
    return {
      neisForm: form,
      error: null,
      table: {
        headers: t.headers,
        data: t.rows,
        rowNumbers: t.rowNumbers,
        dataFirstRow: null,
        colMap: {grade: 0, classNum: 1, number: 2, name: 3},
      },
    }
  }
  const headers = rows[0].map(h => String(h ?? '').trim())
  return {
    neisForm: null,
    error: null,
    table: {
      headers,
      data: rows.slice(1),
      rowNumbers: null,
      dataFirstRow: firstRow + 1,
      colMap: detectColumns(headers, STUDENT_COL_ALIASES),
    },
  }
}

export interface StudentBulkParsedRow {
  grade: number
  classNum: number
  number: number
  name: string
  _row: number
  _error: string | null
}

/** 전체 파싱 결과. 네 열이 모두 지정됐을 때만 계산한다. `rowNo(i)`는 data[i]의 파일 행 번호. */
export function studentBulkParseRows(data: readonly Row[], colMap: ColMap, rowNo: (i: number) => number): StudentBulkParsedRow[] {
  const allMapped = Object.values(colMap).every(v => v !== null)
  if (!allMapped || data.length === 0) return []
  const {grade: gi, classNum: ci, number: ni, name: nmi} = colMap as Record<string, number>
  const result: StudentBulkParsedRow[] = []
  data.forEach((row, i) => {
    const grade = Number(row[gi])
    const classNum = Number(row[ci])
    const number = Number(row[ni])
    const name = String(row[nmi] ?? '').trim()
    const isEmpty = (v: unknown) => v == null || String(v).trim() === ''
    if (isEmpty(row[gi]) && isEmpty(row[ci]) && isEmpty(row[ni]) && !name) return
    const errs: string[] = []
    // 정수 판정까지 공용 규칙으로 통일한다. 예전에는 >= 1만 봐서 1.5 같은 값이
    // 프론트를 통과한 뒤 백엔드 i64 역직렬화에서 영문 오류로 배치 전체가 실패했다.
    if (!isValidIdentityPart(grade)) errs.push('학년 오류')
    if (!isValidIdentityPart(classNum)) errs.push('반 오류')
    if (!isValidIdentityPart(number)) errs.push('번호 오류')
    if (!name) errs.push('이름 없음')
    result.push({
      grade, classNum, number, name,
      _row: rowNo(i),
      _error: errs.length > 0 ? errs.join(', ') : null,
    })
  })
  return result
}

// ── 영역 일괄 배정 (AreaStudentModal) ──────────────────────────

export interface AreaRosterStudent {
  grade: number
  classNum: number
  number: number
  name: string
}

export type AreaRosterResult =
    | {error: string}
    | {error: null; rows: AreaRosterStudent[]; skipped: number}

/** 파일 표(1행 = 머리글)에서 배정할 학생을 뽑는다. 못 읽은 행은 개수만 센다. */
export function areaParseRoster(fileRows: unknown[][], firstRow: number): AreaRosterResult {
  // 1행을 한 번 들여다본다. 나이스 엑셀이면 학년·반·번호·이름만 뽑은 4열 표로 바꿔
  // 아래의 기존 길(검증·저장·선택)에 그대로 넘긴다.
  const form = detectNeisForm(fileRows[0], 'studentRoster')
  const roster = form ? toRosterTable(form, fileRows[0], fileRows.slice(1), firstRow) : null
  const rows: unknown[][] = roster ? [roster.headers, ...roster.rows] : fileRows
  const headers = rows[0].map(h => String(h ?? '').trim())
  const colMap: ColMap = roster ? {grade: 0, classNum: 1, number: 2, name: 3} : detectColumns(headers, STUDENT_COL_ALIASES)

  const labels: Record<string, string> = {grade: '학년', classNum: '반', number: '번호', name: '이름'}
  const missing = Object.entries(colMap)
      .filter(([, v]) => v === null)
      .map(([k]) => labels[k])

  if (missing.length > 0) {
    return {error: `열 자동 감지 실패: [${missing.join(', ')}] 열을 찾을 수 없습니다. 샘플 파일 양식을 확인해 주세요.`}
  }

  const {grade: gi, classNum: ci, number: ni, name: nmi} = colMap as Record<string, number>
  // 네 칸이 모두 빈 행은 셀 서식만 남은 행이므로 제외 안내에서도 뺀다.
  const isBlank = (v: unknown) => v == null || String(v).trim() === ''
  const dataRows = rows.slice(1)
      .filter(row => ![gi, ci, ni, nmi].every(i => isBlank(row[i])))
  const parsedRows = dataRows
      .map(row => ({
        grade: Number(row[gi]),
        classNum: Number(row[ci]),
        number: Number(row[ni]),
        name: String(row[nmi] ?? '').trim(),
      }))
      .filter(r => isValidIdentityPart(r.grade) && isValidIdentityPart(r.classNum)
          && isValidIdentityPart(r.number) && r.name)
  // 버린 행을 알리지 않으면 명단 일부가 빠진 줄 모른 채 배정을 저장한다.
  const skipped = dataRows.length - parsedRows.length

  if (parsedRows.length === 0) return {error: NO_VALID_STUDENTS}
  return {error: null, rows: parsedRows, skipped}
}
