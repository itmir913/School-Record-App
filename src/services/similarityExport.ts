/**
 * 유사도 검증 결과의 엑셀 내보내기(#59).
 *
 * 화면에 보이는(기준을 넘은) 그룹만 내보낸다. 행은 그룹의 기록마다 하나이고, 대표 행은 점수 칸이 비어 있다.
 * 점수는 모두 대표와의 값이다.
 */
import {Workbook} from 'exceljs'
import {save} from '@tauri-apps/plugin-dialog'
import {bufferToBase64} from './spreadsheet'

type Cell = string | number
type Writer = (path: string, data: string) => Promise<void>

interface StudentLike {
  grade: number
  class_num: number
  number: number
  name: string
}

interface EntryLike {
  student: StudentLike
  parts: { segs: { text: string }[] }[]
  overlap?: number
  cosine?: number
  run?: number
  overlap_chars?: number
  /** 기록마다 위치를 따로 적을 때(여러 활동을 모아 비교) 그룹의 범위 이름 대신 쓴다. */
  place?: string
}

/** 화면이 들고 있는 그룹: 범위 이름표, 범위 안 그룹 번호, 대표, 기준을 넘은 그룹원. */
export interface ExportGroup {
  place: string
  n: number
  rep: EntryLike
  members: EntryLike[]
}

export const SIMILARITY_HEADERS = ['범위', '그룹', '구분', '학년', '반', '번호', '이름', '포함도(%)', '코사인(%)', '연속(어절)', '중복(자)', '기록']

/** 조각을 화면과 같은 글로 잇는다(조각 사이는 공백 하나 — 비교할 때와 같다). */
export function entryText(e: EntryLike): string {
  return e.parts.map(p => p.segs.map(s => s.text).join('')).join(' ')
}

export function similarityRows(groups: ExportGroup[]): Cell[][] {
  const out: Cell[][] = []
  for (const g of groups) {
    const row = (e: EntryLike, isRep: boolean): Cell[] => [
      e.place ?? g.place, g.n, isRep ? '대표' : '그룹원',
      e.student.grade, e.student.class_num, e.student.number, e.student.name,
      isRep ? '' : e.overlap ?? '', isRep ? '' : e.cosine ?? '', isRep ? '' : e.run ?? '', isRep ? '' : e.overlap_chars ?? '',
      entryText(e),
    ]
    out.push(row(g.rep, true))
    for (const m of g.members) out.push(row(m, false))
  }
  return out
}

export async function buildSimilarityWorkbook(rows: Cell[][]): Promise<ArrayBuffer> {
  const wb = new Workbook()
  const ws = wb.addWorksheet('유사도 검증')
  ws.addRow(SIMILARITY_HEADERS)
  ws.getRow(1).font = {bold: true}
  for (const r of rows) ws.addRow(r)
  const widths = [28, 6, 8, 6, 6, 6, 12, 10, 10, 10, 10, 100]
  ws.columns.forEach((c, i) => { c.width = widths[i] })
  ws.getColumn(SIMILARITY_HEADERS.length).alignment = {wrapText: true, vertical: 'top'}
  return await wb.xlsx.writeBuffer() as ArrayBuffer
}

/** 저장 위치를 묻고 쓴다. 고르지 않고 닫으면 null. 같은 이름의 파일이 있으면 쓰기가 실패한다(#55). */
export async function exportSimilarity(groups: ExportGroup[], defaultPath: string, write: Writer): Promise<string | null> {
  const path = await save({defaultPath, filters: [{name: 'Excel 파일', extensions: ['xlsx']}]})
  if (!path) return null
  await write(path, bufferToBase64(await buildSimilarityWorkbook(similarityRows(groups))))
  return path
}
