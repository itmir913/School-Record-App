import {describe, expect, it} from 'vitest'
import * as XLSX from 'xlsx'
import {sheetJsRows} from './spreadsheet'

function read(cells: (string | null)[][], merges: string[], origin = 'A1'): string[][] {
  const ws = XLSX.utils.aoa_to_sheet(cells, {origin})
  ws['!merges'] = merges.map(m => XLSX.utils.decode_range(m))
  const wb = XLSX.utils.book_new()
  XLSX.utils.book_append_sheet(wb, ws, 's')
  return sheetJsRows(XLSX.write(wb, {type: 'array', bookType: 'xlsx'}))
}

describe('sheetJsRows: 병합 칸', () => {
  it('세로·가로 병합은 첫 칸의 값으로 채운다', () => {
    expect(read([['10203', '홍'], ['', '가']], ['A1:A2'])[1]).toEqual(['10203', '가'])
    expect(read([['제목', '']], ['A1:B1'])[0]).toEqual(['제목', '제목'])
  })

  it('시트가 C3에서 시작해도 같은 칸을 채운다', () => {
    const rows = read([['10203'], ['']], ['C3:C4'], 'C3')
    // 앞쪽 빈 열은 병합과 무관하게 원래 남는다.
    expect(rows[3]).toEqual(['', '', '10203'])
  })

  it('첫 칸이 비었으면 가려진 값도 지운다', () => {
    // null은 칸 자체가 없다(빈 글이 든 칸과 다르다).
    expect(read([[null, 'x'], ['10204', 'y']], ['A1:A2'])[1][0]).toBe('')
  })

  it('가려진 값은 첫 칸의 값으로 덮는다', () => {
    expect(read([['10203'], ['10204']], ['A1:A2'])[1][0]).toBe('10203')
  })

  it('겹친 병합은 앞선 것이 이긴다', () => {
    const rows = read([['번호', ''], ['10203', '홍'], ['', '']], ['A2:A3', 'A2:B2'])
    expect(rows[1]).toEqual(['10203', '홍'])
  })

  it('시트 범위 밖의 병합은 행을 늘리지 않는다', () => {
    expect(read([['a']], ['A1:A100'])).toHaveLength(1)
  })
})
