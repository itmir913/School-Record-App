/**
 * 치환 규칙·유의어 내보내기(#76). 머리글은 가져오기 명세(src/data/ruleImport.ts)의 `header`를
 * 그대로 쓴다 — 내보낸 파일을 일괄 추가에 다시 넣으면 열이 자동으로 짝지어져야 한다.
 *
 * 꺼 둔 규칙·우선순위·정규식 여부까지 모두 쓴다. 하나라도 빠지면 왕복에서 규칙이 달라진다.
 */
import {Workbook} from 'exceljs'
import {save} from '@tauri-apps/plugin-dialog'
import {REPLACE_IMPORT_SPEC, SYNONYM_IMPORT_SPEC, type RuleImportSpec} from '../data/ruleImport'
import {bufferToBase64} from './spreadsheet'

// get_replace_rules가 돌려주는 모양(snake_case) 그대로.
interface ReplaceRuleLike {
  old_text: string
  new_text: string
  is_regex: boolean
  enabled: boolean
  priority: number
}

interface SynonymGroupLike {
  name: string
  items: { word: string }[]
}

/** 규칙 하나를 명세의 열 순서대로 한 행으로. 참/거짓은 boolean 그대로 써서 엑셀의 TRUE/FALSE 값이 되게 한다. */
export function replaceRuleRows(rules: ReplaceRuleLike[]): (string | number | boolean)[][] {
  return rules.map(r => [r.old_text, r.new_text, r.is_regex, r.enabled, r.priority])
}

/** 유의어는 한 행에 단어 하나. 단어가 없는 그룹은 단어 칸을 비운 한 행으로 남긴다. */
export function synonymRows(groups: SynonymGroupLike[]): string[][] {
  const out: string[][] = []
  for (const g of groups) {
    if (!g.items.length) out.push([g.name, ''])
    for (const it of g.items) out.push([g.name, it.word])
  }
  return out
}

/**
 * 저장 위치를 묻고 엑셀로 쓴다. 고르지 않고 닫으면 null.
 * 쓰기는 `write_bytes_file`이 맡으므로 같은 이름의 파일이 있으면 덮어쓰지 않고 실패한다(#55).
 */
async function saveWorkbook(
    spec: RuleImportSpec,
    sheetName: string,
    defaultPath: string,
    rows: (string | number | boolean)[][],
    writeBytesFile: (path: string, data: string) => Promise<void>,
): Promise<string | null> {
  const path = await save({defaultPath, filters: [{name: 'Excel 파일', extensions: ['xlsx']}]})
  if (!path) return null
  const wb = new Workbook()
  const ws = wb.addWorksheet(sheetName)
  ws.addRow(spec.fields.map(f => f.header))
  ws.getRow(1).font = {bold: true}
  for (const row of rows) ws.addRow(row)
  ws.columns.forEach((c, i) => { c.width = i < 2 ? 28 : 10 })
  await writeBytesFile(path, bufferToBase64(await wb.xlsx.writeBuffer() as ArrayBuffer))
  return path
}

export const exportReplaceRules = (rules: ReplaceRuleLike[], write: (p: string, d: string) => Promise<void>) =>
    saveWorkbook(REPLACE_IMPORT_SPEC, '치환 규칙', '치환규칙.xlsx', replaceRuleRows(rules), write)

export const exportSynonyms = (groups: SynonymGroupLike[], write: (p: string, d: string) => Promise<void>) =>
    saveWorkbook(SYNONYM_IMPORT_SPEC, '유의어', '유의어.xlsx', synonymRows(groups), write)
