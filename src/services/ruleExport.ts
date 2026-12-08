/**
 * 치환 규칙·유의어 내보내기와 샘플 파일(#76).
 *
 * **내보내기·샘플·일괄 추가가 같은 열을 지난다.** 머리글은 열 명세(src/data/ruleImport.ts)의
 * `header`에서만 만들고, 샘플도 실제 규칙·그룹과 같은 모양의 데이터를 내보내기와 같은 행 변환
 * (`replaceRuleRows`/`synonymRows`)과 같은 저장 함수(`saveWorkbook`)로 쓴다. 머리글이나 값을
 * 어디서든 손으로 다시 적지 말 것 — 내보낸 파일을 다시 넣었을 때 모르는 열이 생긴다.
 *
 * 꺼 둔 규칙·우선순위·정규식 여부까지 모두 쓴다. 하나라도 빠지면 왕복에서 규칙이 달라진다.
 */
import {Workbook} from 'exceljs'
import {save} from '@tauri-apps/plugin-dialog'
import {REPLACE_IMPORT_SPEC, SYNONYM_IMPORT_SPEC, type RuleImportSpec} from '../data/ruleImport'
import {bufferToBase64} from './spreadsheet'

type Cell = string | number | boolean
type Writer = (path: string, data: string) => Promise<void>

// get_replace_rules가 돌려주는 모양(snake_case) 그대로.
interface ReplaceRuleLike {
  old_text: string
  new_text: string
  is_regex: boolean
  enabled: boolean
  priority: number
}

// get_synonym_groups가 돌려주는 모양 그대로.
interface SynonymGroupLike {
  name: string
  items: { word: string }[]
}

/** 규칙 하나를 명세의 열 순서대로 한 행으로. 참/거짓은 boolean 그대로 써서 엑셀의 TRUE/FALSE 값이 되게 한다. */
export function replaceRuleRows(rules: ReplaceRuleLike[]): Cell[][] {
  return rules.map(r => [r.old_text, r.new_text, r.is_regex, r.enabled, r.priority])
}

/**
 * 유의어는 한 행에 단어 하나. 단어가 없는 그룹은 단어 칸을 비운 한 행으로 남긴다 —
 * 일괄 추가는 이 행을 "그룹만 만든다"로 읽는다(빈 그룹도 왕복된다).
 */
export function synonymRows(groups: SynonymGroupLike[]): Cell[][] {
  const out: Cell[][] = []
  for (const g of groups) {
    if (!g.items.length) out.push([g.name, ''])
    for (const it of g.items) out.push([g.name, it.word])
  }
  return out
}

/** 머리글(명세의 header) + 행으로 엑셀 버퍼를 만든다. 저장과 떼어 둬 왕복 테스트가 같은 경로를 쓴다. */
export async function buildWorkbook(spec: RuleImportSpec, rows: Cell[][]): Promise<ArrayBuffer> {
  const wb = new Workbook()
  const ws = wb.addWorksheet(spec.sheetName)
  ws.addRow(spec.fields.map(f => f.header))
  ws.getRow(1).font = {bold: true}
  for (const row of rows) ws.addRow(row)
  ws.columns.forEach((c, i) => { c.width = i < 2 ? 28 : 12 })
  return await wb.xlsx.writeBuffer() as ArrayBuffer
}

/**
 * 저장 위치를 묻고 엑셀로 쓴다. 고르지 않고 닫으면 null.
 * 쓰기는 `write_bytes_file`이 맡으므로 같은 이름의 파일이 있으면 덮어쓰지 않고 실패한다(#55).
 */
async function saveWorkbook(spec: RuleImportSpec, defaultPath: string, rows: Cell[][], write: Writer): Promise<string | null> {
  const path = await save({defaultPath, filters: [{name: 'Excel 파일', extensions: ['xlsx']}]})
  if (!path) return null
  await write(path, bufferToBase64(await buildWorkbook(spec, rows)))
  return path
}

// ── 샘플 — 실제 데이터와 같은 모양. 내보내기와 같은 변환을 지난다. ──────────────
const REPLACE_SAMPLE: ReplaceRuleLike[] = [
  {old_text: '하였음', new_text: '하였다', is_regex: false, enabled: true, priority: 0},
  {old_text: '\\s{2,}', new_text: ' ', is_regex: true, enabled: true, priority: 1},
  {old_text: '함.', new_text: '함', is_regex: false, enabled: false, priority: 2},
]

const SYNONYM_SAMPLE: SynonymGroupLike[] = [
  {name: '성실', items: [{word: '성실하다'}, {word: '근면하다'}]},
  {name: '적극', items: [{word: '적극적'}, {word: '능동적'}]},
]

export const exportReplaceRules = (rules: ReplaceRuleLike[], write: Writer) =>
    saveWorkbook(REPLACE_IMPORT_SPEC, REPLACE_IMPORT_SPEC.exportFileName, replaceRuleRows(rules), write)

export const exportSynonyms = (groups: SynonymGroupLike[], write: Writer) =>
    saveWorkbook(SYNONYM_IMPORT_SPEC, SYNONYM_IMPORT_SPEC.exportFileName, synonymRows(groups), write)

export const saveReplaceSample = (write: Writer) =>
    saveWorkbook(REPLACE_IMPORT_SPEC, REPLACE_IMPORT_SPEC.sampleFileName, replaceRuleRows(REPLACE_SAMPLE), write)

export const saveSynonymSample = (write: Writer) =>
    saveWorkbook(SYNONYM_IMPORT_SPEC, SYNONYM_IMPORT_SPEC.sampleFileName, synonymRows(SYNONYM_SAMPLE), write)
