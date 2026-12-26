import {save} from '@tauri-apps/plugin-dialog'
import {Workbook} from 'exceljs'
import {SAMPLE_CSV} from '../data/sampleStudentCsv'
import {bufferToBase64, parseCsv} from './spreadsheet'

/** 저장 위치를 묻고 샘플 명렬표를 쓴다. 고르지 않으면 null. 실패는 던진다. */
export async function saveSampleRoster(write: (path: string, data: string) => Promise<void>): Promise<string | null> {
  const path = await save({
    title: '샘플 파일 저장',
    defaultPath: '예시_학생_명렬표.xlsx',
    filters: [{name: 'Excel 파일', extensions: ['xlsx']}],
  })
  if (!path) return null
  const workbook = new Workbook()
  const worksheet = workbook.addWorksheet('예시')
  for (const row of parseCsv(SAMPLE_CSV)) worksheet.addRow(row)
  const buffer = await workbook.xlsx.writeBuffer()
  await write(path, bufferToBase64(buffer as ArrayBuffer))
  return path
}
