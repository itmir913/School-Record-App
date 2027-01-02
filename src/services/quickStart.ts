/**
 * 빠른 시작: 나이스 엑셀 파일 여러 개 → 영역·활동·학생 배정·기록의 최종 계획(docs/plans/quick-start.md).
 *
 * 새 해석 규칙을 만들지 않는다. 파일 해석은 가져오기·학생 일괄 추가와 같은 공용 함수
 * (`readRosterTable`·`parseRoster`·`resolveNames`·`mergeRows`·`readImportTable`·`collectImportRecords`·
 * `activeNeisConflicts`·`matchActivity`)를 부르고, 여기서는 **파일 하나 = 영역 하나 + 활동 하나**로 묶고
 * 파일을 가로지르는 판정(같은 학번·다른 이름, 같은 학생·같은 활동·다른 내용, 영역 이름)만 한다.
 * 저장은 Rust `quick_start` 한 번(한 트랜잭션)이다.
 *
 * 모두 순수 함수다. 화면은 표시와 상태만 갖는다.
 */
import {
  activeNeisConflicts, collectImportRecords, formatDuplicates, formatExcluded, identityLabel, mergeRows,
  parseRoster, readImportTable, readRosterTable, resolveNames, studentKey,
  type RosterDuplicate, type RosterExcluded, type RosterIssue,
} from './roster'
import {detectNeisForm, readActivityNames} from './neisImport'
import {activityNameKey, isAmbiguousActivityMatch, matchActivity} from './notation'
import {classifyPreviewItem, type PreviewKind} from './importPreview'
import {cellByteLength} from './recordText'
import {DEFAULT_AREAS, DEFAULT_BYTE_LIMIT} from '../data/defaultAreas'
import type {NeisExcelForm, NeisFormScreen} from '../data/neisExcelForms'

export const NOT_NEIS_FILE = '나이스에서 다운로드 받은 엑셀 파일이 아닙니다.'

// ── 파일 하나 해석 ─────────────────────────────────────────────

export interface QsStudent {
  grade: number
  classNum: number
  number: number
  /** 앞뒤 공백을 지운 이름. 파일에 이름이 없으면 ''. */
  name: string
  fileRows: number[]
}

export interface QsRecord {
  grade: number
  classNum: number
  number: number
  /** 내용 있는 칸만(빈 칸은 건너뛴다 — 소유자 결정 5) */
  content: string
  fileRows: number[]
}

export interface ParsedNeisFile {
  form: NeisExcelForm
  /** 통일 표기의 활동 이름들(나온 순서). 하나여야 쓸 수 있다. */
  activityNames: string[]
  /** 활동 이름의 원문 표기들(기존 활동 매칭용) */
  spellings: string[]
  students: QsStudent[]
  records: QsRecord[]
  /** 내용이 빈 칸 수(학생 단위, 충돌 칸 제외) */
  blank: number
  excluded: RosterExcluded[]
  /** 파일 안 충돌. 하나라도 있으면 그 파일은 쓸 수 없다. */
  errors: string[]
}

export type ParseResult = {error: string} | {error: null; file: ParsedNeisFile}

/**
 * 빠른 시작이 알아보는 양식의 판별 범위, 판별 순서대로: 기록 양식(가져오기 판별) → 명단 전용 양식(출결).
 * 화면의 안내 카드(NeisFileCard)도 이 값으로 목록을 그린다 — 받는 양식과 안내하는 양식이 갈라지지 않게.
 */
export const QUICK_START_FORM_SCREENS: readonly NeisFormScreen[] = ['recordImport', 'studentRoster']

export function detectQuickStartForm(headerRow: readonly unknown[]): NeisExcelForm | null {
  for (const screen of QUICK_START_FORM_SCREENS) {
    const form = detectNeisForm(headerRow, screen)
    if (form) return form
  }
  return null
}

/** 파일 표(1행 = 머리글)를 해석한다. 원본 행은 보관하지 않는다(KeepAlive 메모리). */
export function parseNeisFile(rows: unknown[][], firstRow: number): ParseResult {
  const form = detectQuickStartForm(rows[0])
  if (!form) return {error: NOT_NEIS_FILE}

  const acts = readActivityNames(form, rows[0], rows.slice(1), firstRow)
  const errors: string[] = []
  const excluded: RosterExcluded[] = acts.emptyRows.map(fileRow => ({fileRow, issues: ['activityNameEmpty']}))

  // 학생: 학생 일괄 추가와 같은 해석(나이스 양식이면 학년·반·번호·이름 4열 표).
  // 활동 이름 칸이 빈 행은 명단을 만들기 **전에** 비운다(그 행은 제외 행이다). 명단 표는 같은 학생의
  // 같은 행을 첫 행 하나로 줄이므로, 줄인 뒤에 거르면 첫 행이 빈 행인 학생이 통째로 빠진다 — 그런데
  // 그 학생의 뒤 행 기록은 남아 Rust가 "배정되지 않은 학생의 기록"으로 전체를 거부한다.
  // 빈 배열로 바꾸면 빈 행으로 건너뛰어지고 뒤 행의 번호는 그대로다.
  const emptyRows = new Set(acts.emptyRows)
  const rosterRows = rows.map((row, i) => (i > 0 && emptyRows.has(firstRow + i) ? [] : row))
  const rt = readRosterTable(rosterRows, firstRow)
  const parsed = parseRoster(rt, rt.cols)
  excluded.push(...parsed.excluded)
  const merged = mergeRows(resolveNames(parsed.rows), studentKey, r => r.name, identityLabel)
  if (merged.conflicts.length > 0) errors.push(formatDuplicates(merged.conflicts, 'roster'))
  const students: QsStudent[] = merged.rows
      .map(r => ({grade: r.grade, classNum: r.classNum, number: r.number, name: r.name, fileRows: r.fileRows}))

  // 기록: 가져오기 화면과 같은 호출. 빈 칸은 넣지 않는다(keepEmptyContent: false).
  let records: QsRecord[] = []
  let blank = 0
  if (form.recordFields && acts.names.length === 1) {
    const imp = readImportTable(rows, firstRow)
    excluded.push(...imp.neisExcluded)
    if (imp.table) {
      const act = acts.names[0]
      const matchMap = {[act]: 0}
      const collected = collectImportRecords({
        fileType: 'B', table: imp.table, cols: imp.table.cols, idMode: 'fields',
        activityCols: imp.table.headers.slice(4).map((name, i) => ({name, index: i + 4})),
        matchMap, skipActivity: -1, keepEmptyContent: false, neisNames: imp.neisNames,
      })
      const conflicts: RosterDuplicate[] = [...activeNeisConflicts(imp.neisConflicts, matchMap, -1), ...collected.conflicts]
      if (conflicts.length > 0) errors.push(formatDuplicates(conflicts, 'record'))
      records = collected.records.map(r => ({
        grade: r.grade, classNum: r.class_num, number: r.number, content: r.content, fileRows: r.rows,
      }))
      blank = Math.max(0, imp.table.rows.length - records.length - conflicts.length)
    }
  }

  return {
    error: null,
    file: {
      form, activityNames: acts.names, spellings: acts.names.flatMap(n => acts.spellings[n] ?? []),
      students, records, blank, excluded: mergeExcluded(excluded), errors,
    },
  }
}

// ── 제외 행 합치기 ─────────────────────────────────────────────

const IDENTITY_ISSUES: RosterIssue[] = ['gradeInvalid', 'classInvalid', 'numberInvalid', 'studentIdUnreadable', 'identityUnreadable']
const NAME_ISSUES: RosterIssue[] = ['nameEmpty', 'newStudentNameEmpty']
const rank = (e: RosterExcluded) =>
    e.issues.some(i => IDENTITY_ISSUES.includes(i)) ? 0 : e.issues.some(i => NAME_ISSUES.includes(i)) ? 1 : 2

/**
 * 같은 행이 명단 쪽·기록 쪽에서 따로 제외될 수 있다. 행 번호로 합치고 사유는 하나만 남긴다.
 * 우선순위: 학년·반·번호를 읽을 수 없음 > 이름 없음 > 활동 이름 칸이 빔.
 */
export function mergeExcluded(list: readonly RosterExcluded[]): RosterExcluded[] {
  const byRow = new Map<number, RosterExcluded>()
  for (const e of list) {
    const prev = byRow.get(e.fileRow)
    if (!prev || rank(e) < rank(prev)) byRow.set(e.fileRow, e)
  }
  return [...byRow.values()].sort((a, b) => a.fileRow - b.fileRow)
}

// ── 초안(파일별로 사용자가 바꿀 수 있는 것) ────────────────────────

/** 양식이 제안하는 바이트 수 제한(기본 영역 목록의 값). */
export function defaultByteLimit(form: NeisExcelForm): number {
  return DEFAULT_AREAS.find(a => a.name === form.defaultAreaName)?.byteLimit ?? DEFAULT_BYTE_LIMIT
}

/** 영역 이름 제안: 활동 이름(활동이 하나가 아니면 빈 값 — 어차피 막힌다). */
export function defaultAreaName(file: ParsedNeisFile): string {
  return file.activityNames.length === 1 ? file.activityNames[0] : ''
}

// ── 계획 ──────────────────────────────────────────────────────

export interface QsFile {
  key: string
  fileName: string
  parsed: ParsedNeisFile
  areaName: string
  /** 입력칸 값. 1 이상의 정수여야 한다. */
  byteLimit: unknown
}

export interface QsDb {
  students: readonly {grade: number; class_num: number; number: number; name: string}[]
  areas: readonly {name: string}[]
  activities: readonly {id: number; name: string}[]
}

/** Rust `ImportRecordInput` 꼴(미리보기에 보낸다). */
export interface QsPreviewRecord {
  grade: number
  class_num: number
  number: number
  name: string | null
  activity_id: number
  activity_name: string
  content: string
  rows: number[]
}

/** Rust 미리보기 항목에서 쓰는 것만 */
export interface QsPreviewItem {
  grade: number
  class_num: number
  number: number
  student_name: string
  existing_content: string
  new_content: string
  input_index: number
}

export interface QsSample {
  who: string
  kind: PreviewKind
  before: string
  after: string
  bytes: number
}

export interface QsCard {
  key: string
  fileName: string
  formName: string
  /** 영역 이름·바이트 칸의 오류(이름을 고치면 풀린다) */
  areaError: string | null
  /** 파일을 고쳐야 하는 오류 */
  errors: string[]
  activityName: string
  /** 연결할 기존 활동. null이면 새로 만든다. */
  activityExistingId: number | null
  /** 활동 판정이 끝났으면 'id:N' 또는 'new:키', 아니면 '' */
  activityKey: string
  students: {grade: number; class_num: number; number: number}[]
  classes: string
  newStudents: number
  renamed: {who: string; prev: string; name: string}[]
  excludedText: string
  /** 기록 칸이 있는 양식인가(출결은 아니다) */
  hasRecordField: boolean
  blank: number
  counts: {new: number; changed: number; same: number}
  over: number
  samples: QsSample[]
}

export interface QsPlan {
  cards: QsCard[]
  /** 막는 오류가 있는 파일 수 */
  blockers: number
  totals: {areas: number; newActivities: number; students: number; newStudents: number; records: number}
  /** 미리보기에 보낼 합친 기록 목록 */
  previewRecords: QsPreviewRecord[]
  /** previewRecords[i]가 어느 파일들(key)에서 왔는가 */
  previewOwners: string[][]
  /** previewRecords[i]의 활동 key */
  previewActivityKeys: string[]
  /** Rust 입력을 만들 재료 */
  activities: {key: string; existing_id: number | null; new_name: string | null}[]
  namedStudents: {grade: number; class_num: number; number: number; name: string}[]
}

const AREA_NAME_EMPTY = '영역 이름을 입력해 주세요.'
const AREA_NAME_TAKEN = (n: string) => `'${n}' 영역이 이미 있습니다. 기존 영역에 기록을 다시 가져오려면 '가져오기' 탭을 쓰세요. 새로운 영역으로 생성하려면 다른 이름을 입력해 주세요.`
const AREA_NAME_DUPLICATE = '선택한 파일끼리 영역 이름이 같습니다. 다른 이름을 입력해 주세요.'
const BYTES_INVALID = '바이트 수 제한을 1 이상의 정수로 입력해 주세요.'

export function isValidByteLimit(v: unknown): v is number {
  return typeof v === 'number' && Number.isInteger(v) && v >= 1
}

const tagRows = (fileName: string, rows: readonly number[]) => `${fileName} ${rows.map(r => `${r}행`).join(', ')}`

/** 파일 사이 충돌 문구: '라벨(a.xlsx 3행 ↔ b.xlsx 5행)'. 원래 행(파일 표시 포함)을 충돌 key로 다시 모은다. */
function crossFileLabel<T extends {fileKey: string; fileName: string; fileRows: number[]}>(
    conflict: RosterDuplicate, rows: readonly T[], keyOf: (r: T) => string,
): {text: string; files: string[]} {
  const own = rows.filter(r => keyOf(r) === conflict.key)
  return {
    text: `${conflict.label}(${own.map(r => tagRows(r.fileName, r.fileRows)).join(' ↔ ')})`,
    files: [...new Set(own.map(r => r.fileKey))],
  }
}

/**
 * 파일들과 DB 목록으로 최종 계획을 만든다. `preview`는 `previewRecords`를 보낸 미리보기의 결과다
 * (아직 없으면 null — 기록 집계만 비어 있다). 영역 이름·바이트를 고쳐도 이 함수만 다시 부른다.
 */
export function buildPlan(files: readonly QsFile[], db: QsDb, preview: readonly QsPreviewItem[] | null): QsPlan {
  const dbStudents = new Map(db.students.map(s => [`${s.grade}-${s.class_num}-${s.number}`, s]))
  const dbAreaNames = new Set(db.areas.map(a => a.name.trim()))

  // ① 활동: 파일 하나 = 활동 하나. 새 활동은 모든 파일을 통틀어 activityNameKey로 묶는다.
  const activities: QsPlan['activities'] = []
  const cards: QsCard[] = files.map(f => {
    const p = f.parsed
    const errors = [...p.errors]
    let activityName = ''
    let activityExistingId: number | null = null
    let activityKey = ''
    if (p.activityNames.length === 0) {
      errors.push('활동 이름(과목·영역 구분) 칸이 모두 비어 있습니다.')
    } else if (p.activityNames.length > 1) {
      errors.push(`한 파일에 활동이 여러 개 있습니다(${p.activityNames.join(', ')}). '가져오기' 탭을 쓰세요.`)
    } else if (isAmbiguousActivityMatch(p.spellings, db.activities)) {
      errors.push(`같은 이름으로 볼 수 있는 기존 활동이 여럿입니다(${p.activityNames[0]}). '가져오기' 탭에서 선택하세요.`)
      activityName = p.activityNames[0]
    } else {
      activityName = p.activityNames[0]
      activityExistingId = matchActivity(p.spellings, db.activities)
      activityKey = activityExistingId !== null ? `id:${activityExistingId}` : `new:${activityNameKey(activityName)}`
      if (!activities.some(a => a.key === activityKey)) {
        activities.push({
          key: activityKey,
          existing_id: activityExistingId,
          new_name: activityExistingId === null ? activityName : null,
        })
      }
      if (activityExistingId !== null) activityName = db.activities.find(a => a.id === activityExistingId)?.name ?? activityName
    }
    return {
      key: f.key, fileName: f.fileName, formName: p.form.displayName, areaError: null, errors,
      activityName, activityExistingId, activityKey,
      students: [], classes: '', newStudents: 0, renamed: [], excludedText: '',
      hasRecordField: !!p.form.recordFields, blank: p.blank,
      counts: {new: 0, changed: 0, same: 0}, over: 0, samples: [],
    }
  })

  // ② 학생: 이름 없는 학생은 DB에 있으면 배정(이름 유지), 없으면 제외 행.
  interface TaggedStudent extends QsStudent { fileKey: string; fileName: string }
  const named: TaggedStudent[] = []
  const keptRecords: (QsRecord & {fileKey: string; fileName: string; activityKey: string; name: string})[] = []
  files.forEach((f, i) => {
    const card = cards[i]
    const excluded = [...f.parsed.excluded]
    const dropped = new Set<string>()
    const classCount = new Map<string, number>()
    for (const s of f.parsed.students) {
      const k = studentKey(s)
      const stored = dbStudents.get(k)
      if (!s.name && !stored) {
        dropped.add(k)
        for (const fileRow of s.fileRows) excluded.push({fileRow, issues: ['newStudentNameEmpty']})
        continue
      }
      card.students.push({grade: s.grade, class_num: s.classNum, number: s.number})
      const cls = `${s.grade}학년 ${s.classNum}반`
      classCount.set(cls, (classCount.get(cls) ?? 0) + 1)
      if (!stored) card.newStudents++
      else if (s.name && stored.name.trim() !== s.name) {
        card.renamed.push({who: identityLabel(s), prev: stored.name.trim() || '(이름 없음)', name: s.name})
      }
      if (s.name) named.push({...s, fileKey: f.key, fileName: f.fileName})
    }
    card.classes = [...classCount].map(([c, n]) => `${c} ${n}명`).join(', ')
    card.excludedText = formatExcluded(mergeExcluded(excluded))
    if (card.students.length === 0) card.errors.push('가져올 학생이 없습니다. 학년·반·번호·이름을 확인해 주세요.')
    if (!card.activityKey) return
    const nameOf = new Map(f.parsed.students.map(s => [studentKey(s), s.name]))
    for (const r of f.parsed.records) {
      if (dropped.has(studentKey(r))) continue
      keptRecords.push({...r, fileKey: f.key, fileName: f.fileName, activityKey: card.activityKey, name: nameOf.get(studentKey(r)) ?? ''})
    }
  })
  const cardOf = new Map(cards.map(c => [c.key, c]))

  // ③ 파일 사이 충돌: 같은 학번·다른 이름.
  const nameMerge = mergeRows(named.map(s => ({...s, fileRow: s.fileRows[0]})), studentKey, s => s.name, identityLabel)
  for (const c of nameMerge.conflicts) {
    const {text, files: owners} = crossFileLabel(c, named, studentKey)
    for (const k of owners) cardOf.get(k)!.errors.push(`같은 학번에 이름이 다릅니다: ${text}`)
  }

  // ④ 파일 사이 충돌: 같은 학생·같은 활동·다른 내용. 같은 내용이면 하나로 합친다.
  const recordKey = (r: {grade: number; classNum: number; number: number; activityKey: string}) => `${studentKey(r)}|${r.activityKey}`
  const recMerge = mergeRows(keptRecords.map(r => ({...r, fileRow: r.fileRows[0]})), recordKey, r => r.content,
      r => `${identityLabel(r)} · ${cardOf.get(r.fileKey)!.activityName}`)
  for (const c of recMerge.conflicts) {
    const {text, files: owners} = crossFileLabel(c, keptRecords, recordKey)
    for (const k of owners) cardOf.get(k)!.errors.push(`같은 학생·같은 활동에 내용이 다릅니다: ${text}`)
  }
  const previewRecords: QsPreviewRecord[] = []
  const previewOwners: string[][] = []
  const previewActivityKeys: string[] = []
  for (const r of recMerge.rows) {
    const k = recordKey(r)
    const same = keptRecords.filter(x => recordKey(x) === k)
    const act = activities.find(a => a.key === r.activityKey)!
    previewRecords.push({
      grade: r.grade, class_num: r.classNum, number: r.number, name: r.name || null,
      activity_id: act.existing_id ?? 0, activity_name: act.new_name ?? cardOf.get(r.fileKey)!.activityName,
      content: r.content, rows: [...new Set(same.flatMap(x => x.fileRows))].sort((a, b) => a - b),
    })
    previewOwners.push([...new Set(same.map(x => x.fileKey))])
    previewActivityKeys.push(r.activityKey)
  }

  // ⑤ 영역 이름·바이트.
  const nameUse = new Map<string, number>()
  for (const f of files) {
    const n = f.areaName.trim()
    if (n) nameUse.set(n, (nameUse.get(n) ?? 0) + 1)
  }
  files.forEach((f, i) => {
    const n = f.areaName.trim()
    const card = cards[i]
    if (!n) card.areaError = AREA_NAME_EMPTY
    else if (dbAreaNames.has(n)) card.areaError = AREA_NAME_TAKEN(n)
    else if ((nameUse.get(n) ?? 0) > 1) card.areaError = AREA_NAME_DUPLICATE
    else if (!isValidByteLimit(f.byteLimit)) card.areaError = BYTES_INVALID
  })

  // ⑥ 기록 집계(미리보기 결과).
  let records = 0
  for (const item of preview ?? []) {
    const kind = classifyPreviewItem(item.existing_content, item.new_content)
    if (kind === 'new' || kind === 'changed') records++
    for (const k of previewOwners[item.input_index] ?? []) {
      const card = cardOf.get(k)!
      if (kind === 'newEmpty') continue
      card.counts[kind]++
      const limit = files.find(f => f.key === k)!.byteLimit
      const bytes = cellByteLength(item.new_content)
      const over = kind !== 'same' && isValidByteLimit(limit) && bytes > limit
      if (over) card.over++
      if (kind === 'changed' || over) {
        card.samples.push({
          who: `${identityLabel({grade: item.grade, classNum: item.class_num, number: item.number})} · ${item.student_name}`,
          kind, before: item.existing_content, after: item.new_content, bytes,
        })
      }
    }
  }

  // ⑦ 개요.
  const allStudents = new Set<string>()
  const newStudents = new Set<string>()
  for (const c of cards) {
    for (const s of c.students) {
      const k = `${s.grade}-${s.class_num}-${s.number}`
      allStudents.add(k)
      if (!dbStudents.has(k)) newStudents.add(k)
    }
  }
  const namedStudents = nameMerge.rows.map(s => ({grade: s.grade, class_num: s.classNum, number: s.number, name: s.name}))

  return {
    cards,
    blockers: cards.filter(c => c.areaError || c.errors.length > 0).length,
    totals: {
      areas: cards.length,
      newActivities: activities.filter(a => a.existing_id === null).length,
      students: allStudents.size,
      newStudents: newStudents.size,
      records,
    },
    previewRecords, previewOwners, previewActivityKeys, activities, namedStudents,
  }
}

/** Rust `quick_start`의 입력. 막는 오류가 없는 계획에만 부른다. */
export function buildQuickStartInput(plan: QsPlan, files: readonly QsFile[], preview: readonly QsPreviewItem[]) {
  if (plan.blockers > 0) throw new Error('고쳐야 하는 파일이 있어 가져올 수 없습니다.')
  return {
    students: plan.namedStudents,
    activities: plan.activities,
    areas: plan.cards.map((c, i) => ({
      name: files[i].areaName.trim(),
      byte_limit: files[i].byteLimit as number,
      activity_key: c.activityKey,
      students: c.students,
    })),
    records: preview
        .filter(item => {
          const kind = classifyPreviewItem(item.existing_content, item.new_content)
          return kind === 'new' || kind === 'changed'
        })
        .map(item => ({
          grade: item.grade, class_num: item.class_num, number: item.number,
          activity_key: plan.previewActivityKeys[item.input_index],
          content: item.new_content,
          rows: plan.previewRecords[item.input_index].rows,
        })),
  }
}

/** 같은 파일을 두 번 넣었는가(이름·크기·수정 시각이 모두 같으면 같은 파일). */
export function sameFile(a: {name: string; size: number; lastModified: number}, b: {name: string; size: number; lastModified: number}): boolean {
  return a.name === b.name && a.size === b.size && a.lastModified === b.lastModified
}
