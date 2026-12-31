/**
 * CSV·엑셀 파일을 행 배열(string[][])로 읽는다.
 *
 * 활동 기록 가져오기, 학생 일괄 추가, 영역 학생 배정이 같은 파일을 받으므로
 * 읽기 규칙을 한곳에 둔다. 따로 두면 한쪽만 고쳐져 같은 파일이 화면마다
 * 다르게 읽힌다.
 */

import {Workbook} from 'exceljs'
import * as XLSX from 'xlsx'

/**
 * CSV 바이트를 문자열로 푼다. BOM이 있으면 UTF-8로 읽고 떼어낸다(떼지 않으면
 * 첫 헤더가 '﻿학년'이 되어 열 자동 인식에서 빠진다). BOM이 없으면 UTF-8을
 * 먼저 시도하고, 실패하면 한국어 엑셀의 기본 저장 형식인 EUC-KR로 읽는다.
 */
export function decodeCsvBytes(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer)
  if (bytes[0] === 0xEF && bytes[1] === 0xBB && bytes[2] === 0xBF)
    return new TextDecoder('utf-8').decode(bytes.subarray(3))
  for (const enc of ['utf-8', 'euc-kr'])
    try { return new TextDecoder(enc, { fatal: true }).decode(bytes) } catch {}
  return new TextDecoder('utf-8').decode(bytes)
}

/**
 * CSV 문자열을 행 배열로 나눈다.
 *
 * 문자 단위로 읽어 **따옴표 안의 줄바꿈은 필드 내용으로** 남긴다. 예전에는 줄
 * 단위로 먼저 쪼갠 뒤 따옴표를 봐서, 셀 안에서 줄을 바꾼 기록이 첫 줄에서 잘리고
 * 나머지 줄은 학년을 읽을 수 없는 행으로 버려졌다. 기존 기록이 있으면 잘린 내용이
 * 덮어쓰기 대상이 됐다. 필드 안의 CRLF·CR은 LF로 통일한다.
 *
 * 따옴표는 **필드의 첫 글자일 때만**(앞 공백·탭은 건너뛰고) 인용 시작으로 본다.
 * 필드 중간의 따옴표(`키 170" 정도`)까지 인용으로 보면, 짝이 없는 따옴표 하나가
 * 파일 끝까지를 한 칸으로 삼켜 뒤 학생 행이 경고 없이 사라지고 앞 학생의 기록에
 * 섞인다. 첫 글자에서 연 따옴표가 파일 끝까지 닫히지 않으면 같은 일이 생기므로
 * 조용히 넘기지 않고 연 위치를 알려주며 실패한다.
 *
 * 따옴표 밖의 빈 줄(공백뿐인 줄 포함)도 행으로 남긴다. 버리면 그 뒤 행의 번호가
 * 파일과 어긋나 오류 안내가 엉뚱한 행을 가리킨다. 거를지는 쓰는 쪽이 정한다.
 * 파일 끝의 개행 하나는 행을 만들지 않는다.
 */
export function parseCsv(text: string): string[][] {
  const rows: string[][] = []
  let row: string[] = []
  let field = ''
  // 이 행에서 읽은 원문. 마지막 줄에 개행이 없는지 판정에만 쓴다.
  let raw = ''
  let inQuotes = false
  let atFieldStart = true
  // 파일의 몇 번째 줄인가(1부터). 닫히지 않은 따옴표의 위치 안내에만 쓴다.
  let line = 1
  let quoteLine = 0

  const endRecord = () => {
    row.push(field)
    rows.push(row)
    row = []
    field = ''
    raw = ''
    atFieldStart = true
  }

  for (let i = 0; i < text.length; i++) {
    const ch = text[i]
    if (inQuotes) {
      if (ch === '"') {
        if (text[i + 1] === '"') {
          field += '"'
          raw += '""'
          i++
        } else {
          inQuotes = false
          raw += ch
        }
      } else if (ch === '\r' || ch === '\n') {
        field += '\n'
        raw += ch
        if (ch === '\r' && text[i + 1] === '\n') i++
        line++
      } else {
        field += ch
        raw += ch
      }
    } else if (ch === '"' && atFieldStart) {
      inQuotes = true
      atFieldStart = false
      quoteLine = line
      raw += ch
    } else if (ch === ',') {
      row.push(field)
      field = ''
      raw += ch
      atFieldStart = true
    } else if (ch === '\r' || ch === '\n') {
      if (ch === '\r' && text[i + 1] === '\n') i++
      line++
      endRecord()
    } else {
      field += ch
      raw += ch
      // 앞 공백(`1, "내용, 쉼표"`)은 아직 필드 시작으로 본다. 공백은 예전 파서처럼
      // 내용에 남긴다.
      if (ch !== ' ' && ch !== '\t') atFieldStart = false
    }
  }
  if (inQuotes) {
    throw new Error(
        `따옴표가 닫히지 않은 칸이 있습니다(${quoteLine}행 부근). ` +
        '칸 안에서 따옴표로 시작했다면 닫는 따옴표가 있는지 확인해 주세요.')
  }
  // 마지막 줄에 개행이 없는 경우
  if (raw !== '') endRecord()
  return rows
}

/**
 * exceljs 셀 값을 문자열로 바꾼다.
 *
 * - 수식 셀(`{formula|sharedFormula, result}`)은 계산 결과를 쓴다. 객체를 그대로
 *   문자열로 만들면 '[object Object]'가 되어, 번호 열이면 행이 전부 빠지고 내용
 *   열이면 그 문자열이 기록으로 저장됐다.
 * - 오류 셀(`{error}`)은 엑셀 화면에 보이는 오류값('#N/A' 등)을 그대로 남긴다.
 *   빈 값으로 바꾸면 "비어 있음"과 구분되지 않는다. 식별 열이면 해석할 수 없는
 *   행으로 제외 안내에 잡히고, 내용 열이면 미리보기에 그대로 보인다.
 */
export function cellValue(v: any): string {
  if (v === null || v === undefined) return ''
  if (typeof v === 'object') {
    if (v instanceof Date) return v.toLocaleDateString()
    if (v.richText) return v.richText.map((r: { text: string }) => r.text).join('')
    if ('formula' in v || 'sharedFormula' in v) return cellValue(v.result)
    if (v.error !== undefined) return String(v.error)
    if (v.text !== undefined) return cellValue(v.text)
  }
  return String(v)
}

/** 머리글·별칭 비교용 정규화: 소문자, 공백 제거. */
export function normalizeHeader(h: unknown): string {
  return String(h ?? '').toLowerCase().replace(/\s/g, '')
}

/**
 * 머리글을 보고 필드별 열 번호를 고른다. 못 찾은 필드는 null. 같은 필드에 맞는 열이
 * 여럿이면 왼쪽 열을 쓴다. 가져오기 화면들이 모두 이 규칙 하나로 열을 알아본다 —
 * 화면마다 따로 두면 같은 머리글이 화면마다 다르게 인식된다.
 */
export function detectColumns(headers: readonly unknown[], aliases: Record<string, readonly string[]>): Record<string, number | null> {
  const map: Record<string, number | null> = {}
  const norm: Record<string, string[]> = {}
  for (const [k, list] of Object.entries(aliases)) {
    map[k] = null
    norm[k] = list.map(normalizeHeader)
  }
  headers.forEach((header, idx) => {
    const h = normalizeHeader(header)
    if (h === '') return
    for (const k of Object.keys(norm)) {
      if (map[k] === null && norm[k].includes(h)) map[k] = idx
    }
  })
  return map
}

/** 모든 칸이 비었거나 공백뿐인 행. */
export function isBlankRow(row: readonly unknown[]): boolean {
  return row.every(v => v == null || String(v).trim() === '')
}

/**
 * xlsx 첫 시트를 행 배열로 읽는다. exceljs가 못 읽는 파일은 SheetJS로 다시 읽는다.
 *
 * **`rows[i]`는 시트의 i+1행이다.** 빈 행도 자리를 지킨다(빈 배열). 건너뛰면 그 뒤
 * 행의 번호가 시트와 어긋난다. 짧은 행 채우기와 앞뒤 빈 행 정리는 `readSheet`가 한다.
 */
export async function loadXlsxRows(buffer: ArrayBuffer): Promise<string[][]> {
  let rows: string[][]
  try {
    const workbook = new Workbook()
    await workbook.xlsx.load(buffer)
    const worksheet = workbook.worksheets[0]
    rows = []
    // includeEmpty 없이도 행 번호로 자리를 잡으므로 사이의 빈 행이 빠지지 않는다.
    worksheet.eachRow((row, n) => {
      rows[n - 1] = Array.from((row.values as unknown[]).slice(1), cellValue)
    })
  } catch {
    rows = sheetJsRows(buffer)
  }
  for (let i = 0; i < rows.length; i++) rows[i] ??= []
  return rows
}

/**
 * 병합 범위의 칸마다 첫 칸의 값을 넣는다. exceljs가 그렇게 읽으므로 두 경로의 병합 값이 같아진다.
 * `!merges`는 시트 절대 좌표다. 시트 범위 밖은 채우지 않고, 겹친 병합은 앞선 것이 이긴다.
 */
function fillMerges(ws: XLSX.WorkSheet, range: XLSX.Range) {
  const done: XLSX.Range[] = []
  for (const m of ws['!merges'] ?? []) {
    if (done.some(d => m.s.r <= d.e.r && d.s.r <= m.e.r && m.s.c <= d.e.c && d.s.c <= m.e.c)) continue
    done.push(m)
    const first = ws[XLSX.utils.encode_cell(m.s)]
    for (let r = Math.max(m.s.r, range.s.r); r <= Math.min(m.e.r, range.e.r); r++) {
      for (let c = Math.max(m.s.c, range.s.c); c <= Math.min(m.e.c, range.e.c); c++) {
        if (r === m.s.r && c === m.s.c) continue
        const at = XLSX.utils.encode_cell({r, c})
        if (first) ws[at] = {...first}
        else delete ws[at]
      }
    }
  }
}

/**
 * 한셀 등 exceljs가 못 읽는 xlsx의 폴백. 시트 범위가 1행보다 아래에서 시작하면
 * 그만큼 빈 행을 앞에 붙여 `rows[i]` = i+1행을 지킨다.
 */
export function sheetJsRows(buffer: ArrayBuffer): string[][] {
  const wb = XLSX.read(buffer, {type: 'array'})
  const ws = wb.Sheets[wb.SheetNames[0]]
  const ref = ws['!ref']
  if (!ref) return []
  fillMerges(ws, XLSX.utils.decode_range(ref))
  const start = XLSX.utils.decode_range(ref).s.r
  const raw = XLSX.utils.sheet_to_json<unknown[]>(ws, {header: 1, defval: '', blankrows: true})
  const lead: string[][] = Array.from({length: start}, () => [])
  return lead.concat(raw.map(row => row.map(v => (v === null || v === undefined) ? '' : String(v))))
}

/** 읽은 표. `rows[0]`이 머리글이고, `firstRow`는 그 머리글의 파일 행 번호(1부터)다. */
export interface SheetTable {
  rows: string[][]
  firstRow: number
}

/**
 * CSV·xlsx 파일을 표로 읽는다. 가져오기 화면들이 모두 이것을 쓴다.
 *
 * - 첫 비지 않은 행을 머리글로 본다. 그 앞의 빈 행은 버리되 `firstRow`로 위치를 남긴다.
 * - 머리글 뒤의 빈 행은 **버리지 않는다** — 데이터 행 i(0부터)는 파일의 `firstRow + 1 + i`행이다.
 *   거를지는 쓰는 쪽이 정한다. 파일 끝의 빈 행만 떼어낸다(엑셀이 서식만 남긴 행).
 * - 짧은 행은 머리글 길이만큼 빈 칸으로 채운다.
 */
export async function readSheet(buffer: ArrayBuffer, ext: string): Promise<SheetTable> {
  const all = ext === 'csv' ? parseCsv(decodeCsvBytes(buffer)) : await loadXlsxRows(buffer)
  let end = all.length
  while (end > 0 && isBlankRow(all[end - 1])) end--
  let start = 0
  while (start < end && isBlankRow(all[start])) start++
  const rows = all.slice(start, end)
  if (rows.length > 0) {
    const headerLen = rows[0].length
    for (const r of rows) while (r.length < headerLen) r.push('')
  }
  return {rows, firstRow: start + 1}
}

/**
 * exceljs가 만든 버퍼를 base64로 바꾼다. 파일 쓰기(write_bytes_file)는 base64를 받는다.
 * 큰 파일에서 String.fromCharCode(...전체)는 인자 수 한도를 넘으므로 나눠서 붙인다.
 */
export function bufferToBase64(buffer: ArrayBuffer): string {
  const bytes = new Uint8Array(buffer)
  let binary = ''
  const chunk = 8192
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}
