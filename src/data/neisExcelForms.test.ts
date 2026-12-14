import {describe, expect, it} from 'vitest'
import {NEIS_EXCEL_FORMS, type CellSource} from './neisExcelForms'
import {headerKey} from '../services/neisImport'

// 양식 정의 자체의 오타·모순을 잡는다. 정의가 틀리면 그 양식은 조용히 판별되지 않거나
// 변환 중에 예외가 난다.
const headerOf = (src: CellSource) => (typeof src === 'string' ? src : src.header)

describe('NEIS_EXCEL_FORMS', () => {
  it.each(NEIS_EXCEL_FORMS.map(f => [f.id, f] as const))('%s: 쓰는 머리글이 모두 1행에 있다', (_id, f) => {
    const keys = f.expectedHeaderRow.map(headerKey)
    const used = [
      headerOf(f.student.grade), headerOf(f.student.classNum), headerOf(f.student.number), f.student.nameHeader,
      ...(f.recordFields ? [f.recordFields.activityNameHeader, f.recordFields.contentHeader] : []),
    ]
    for (const h of used) expect(keys).toContain(headerKey(h))
  })

  it('가져오기에서 알아보는 양식은 기록 칸이 있다', () => {
    for (const f of NEIS_EXCEL_FORMS) {
      if (f.detectableIn.includes('recordImport')) expect(f.recordFields, f.id).toBeDefined()
    }
  })

  it('양식끼리 1행이 같지 않다', () => {
    const rows = NEIS_EXCEL_FORMS.map(f => f.expectedHeaderRow.map(headerKey).join('|'))
    expect(new Set(rows).size).toBe(rows.length)
  })

  it('id가 겹치지 않는다', () => {
    const ids = NEIS_EXCEL_FORMS.map(f => f.id)
    expect(new Set(ids).size).toBe(ids.length)
  })
})
