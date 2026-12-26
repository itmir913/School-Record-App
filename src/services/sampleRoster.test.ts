import {beforeEach, describe, expect, it, vi} from 'vitest'
import {Workbook} from 'exceljs'
import {save} from '@tauri-apps/plugin-dialog'
import {SAMPLE_CSV} from '../data/sampleStudentCsv'
import {saveSampleRoster} from './sampleRoster'
import {parseCsv} from './spreadsheet'

vi.mock('@tauri-apps/plugin-dialog', () => ({save: vi.fn()}))

beforeEach(() => { vi.mocked(save).mockReset() })

describe('saveSampleRoster', () => {
  it('저장 위치를 고르지 않으면 쓰지 않고 null', async () => {
    vi.mocked(save).mockResolvedValue(null)
    const write = vi.fn()
    expect(await saveSampleRoster(write)).toBeNull()
    expect(write).not.toHaveBeenCalled()
  })

  it('샘플 CSV의 행을 예시 시트에 담아 쓴다', async () => {
    vi.mocked(save).mockResolvedValue('C:/x/sample.xlsx')
    const write = vi.fn(async (_path: string, _data: string) => {})
    expect(await saveSampleRoster(write)).toBe('C:/x/sample.xlsx')
    const [path, data] = write.mock.calls[0]
    expect(path).toBe('C:/x/sample.xlsx')

    const wb = new Workbook()
    await wb.xlsx.load(Buffer.from(data, 'base64') as any)
    expect(wb.worksheets.map(w => w.name)).toEqual(['예시'])
    const rows: unknown[][] = []
    wb.worksheets[0].eachRow(row => rows.push((row.values as unknown[]).slice(1)))
    expect(rows).toEqual(parseCsv(SAMPLE_CSV))
  })

  it('쓰기 실패는 그대로 던진다', async () => {
    vi.mocked(save).mockResolvedValue('C:/x/sample.xlsx')
    await expect(saveSampleRoster(async () => { throw new Error('boom') })).rejects.toThrow('boom')
  })
})
