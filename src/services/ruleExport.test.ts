import {describe, it, expect, vi} from 'vitest'

vi.mock('@tauri-apps/plugin-dialog', () => ({save: vi.fn()}))

import {REPLACE_IMPORT_SPEC, SYNONYM_IMPORT_SPEC, type RuleImportSpec} from '../data/ruleImport'
import {buildWorkbook, replaceRuleRows, synonymRows} from './ruleExport'
import {detectColumns, normalizeHeader, readSheet} from './spreadsheet'

// 내보내기 ↔ 일괄 추가가 같은 열을 지나는지 잠근다(#76 계획 §5).
const SPECS: [string, RuleImportSpec][] = [['치환 규칙', REPLACE_IMPORT_SPEC], ['유의어', SYNONYM_IMPORT_SPEC]]
const aliasMap = (spec: RuleImportSpec) => Object.fromEntries(spec.fields.map(f => [f.key, f.aliases]))

describe.each(SPECS)('%s 열 명세', (_, spec) => {
  it('header를 자동 인식 규칙으로 바꾼 값이 첫 별칭이다', () => {
    for (const f of spec.fields) expect(f.aliases[0]).toBe(normalizeHeader(f.header))
  })

  it('별칭이 필드끼리 겹치지 않는다', () => {
    const seen = new Map<string, string>()
    for (const f of spec.fields) {
      for (const a of f.aliases.map(normalizeHeader)) {
        expect(seen.get(a), `${a}: ${seen.get(a)} / ${f.key}`).toBeUndefined()
        seen.set(a, f.key)
      }
    }
  })
})

// 내보낸 버퍼를 일괄 추가와 같은 경로(readSheet → detectColumns)로 읽어 행 객체로.
async function roundTrip(spec: RuleImportSpec, rows: (string | number | boolean)[][]) {
  const buffer = await buildWorkbook(spec, rows)
  const {rows: read, firstRow} = await readSheet(buffer, 'xlsx')
  const map = detectColumns(read[0], aliasMap(spec))
  for (const f of spec.fields) expect(map[f.key], f.key).not.toBeNull()
  return {firstRow, data: read.slice(1).map(r => Object.fromEntries(spec.fields.map(f => [f.key, r[map[f.key]!]])))}
}

describe('왕복', () => {
  it('치환 규칙: 공백 하나·수식처럼 보이는 값·줄바꿈·참거짓·0이 그대로 돌아온다', async () => {
    const rules = [
      {old_text: '\\s{2,}', new_text: ' ', is_regex: true, enabled: true, priority: 0},
      {old_text: '=a', new_text: '+b', is_regex: false, enabled: false, priority: 3},
      {old_text: '줄\n바꿈', new_text: '', is_regex: false, enabled: true, priority: 12},
    ]
    const {firstRow, data} = await roundTrip(REPLACE_IMPORT_SPEC, replaceRuleRows(rules))
    expect(firstRow).toBe(1)
    expect(data).toEqual([
      {oldText: '\\s{2,}', newText: ' ', isRegex: 'true', enabled: 'true', priority: '0'},
      {oldText: '=a', newText: '+b', isRegex: 'false', enabled: 'false', priority: '3'},
      {oldText: '줄\n바꿈', newText: '', isRegex: 'false', enabled: 'true', priority: '12'},
    ])
  })

  it('유의어: 빈 그룹은 단어 칸이 빈 행으로 돌아온다', async () => {
    const groups = [
      {name: '성실', items: [{word: '근면'}, {word: ' 꾸준 '}]},
      {name: '빈 그룹', items: []},
    ]
    const {data} = await roundTrip(SYNONYM_IMPORT_SPEC, synonymRows(groups))
    expect(data).toEqual([
      {group: '성실', word: '근면'},
      {group: '성실', word: ' 꾸준 '},
      {group: '빈 그룹', word: ''},
    ])
  })
})

describe('detectColumns', () => {
  it('대소문자·공백을 무시하고, 같은 필드에 맞는 열이 여럿이면 왼쪽 열', () => {
    expect(detectColumns(['Old Text', ' 찾을 텍스트 ', '바꿀  텍스트'], {old: ['oldtext', '찾을텍스트'], neu: ['바꿀텍스트']}))
        .toEqual({old: 0, neu: 2})
  })

  it('못 찾은 필드는 null, 빈 머리글은 무시', () => {
    expect(detectColumns(['', '이름'], {name: ['이름'], grade: ['학년']})).toEqual({name: 1, grade: null})
  })

  it('별칭에 공백이 있어도 같은 규칙으로 비교한다', () => {
    expect(detectColumns(['활동명'], {a: ['활동 명']})).toEqual({a: 0})
  })
})
