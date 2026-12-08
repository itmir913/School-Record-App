import {describe, it, expect, vi} from 'vitest'

vi.mock('@tauri-apps/plugin-dialog', () => ({save: vi.fn()}))

import {buildSimilarityWorkbook, entryText, SIMILARITY_HEADERS, similarityRows, type ExportGroup} from './similarityExport'
import {readSheet} from './spreadsheet'

const stu = (number: number, name: string) => ({grade: 2, class_num: 3, number, name})
const part = (...texts: string[]) => ({segs: texts.map(text => ({text}))})

const GROUP: ExportGroup = {
  place: '창의적 체험활동 · 진로활동',
  n: 1,
  rep: {student: stu(3, '김민준'), parts: [part('가나 ', '다라')]},
  members: [{student: stu(7, '이서연'), parts: [part('가나'), part('마바')], overlap: 92, cosine: 81, run: 9, overlap_chars: 34}],
}

describe('유사도 엑셀 행', () => {
  it('조각을 이어 한 글로 만든다(조각 사이는 공백 하나)', () => {
    expect(entryText(GROUP.members[0])).toBe('가나 마바')
    expect(entryText(GROUP.rep)).toBe('가나 다라')
  })

  it('대표 행은 점수 칸이 비고, 그룹원 행은 대표와의 점수를 가진다', () => {
    const rows = similarityRows([GROUP])
    expect(rows).toHaveLength(2)
    expect(rows[0]).toEqual(['창의적 체험활동 · 진로활동', 1, '대표', 2, 3, 3, '김민준', '', '', '', '', '가나 다라'])
    expect(rows[1]).toEqual(['창의적 체험활동 · 진로활동', 1, '그룹원', 2, 3, 7, '이서연', 92, 81, 9, 34, '가나 마바'])
    expect(rows.every(r => r.length === SIMILARITY_HEADERS.length)).toBe(true)
  })

  it('만든 파일을 다시 읽으면 머리글과 행이 그대로다', async () => {
    const buffer = await buildSimilarityWorkbook(similarityRows([GROUP]))
    const {rows} = await readSheet(buffer, 'xlsx')
    expect(rows[0]).toEqual(SIMILARITY_HEADERS)
    expect(rows[2][6]).toBe('이서연')
    expect(rows[2][11]).toBe('가나 마바')
  })
})
