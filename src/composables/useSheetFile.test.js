import {afterEach, beforeEach, describe, expect, it} from 'vitest'
import {useSheetFile} from './useSheetFile'

// node 환경이라 FileReader가 없다. 읽기 완료 시점을 테스트가 정하는 가짜를 쓴다.
let readers = []
class FakeReader {
  constructor() { readers.push(this) }
  readAsArrayBuffer(file) { this.file = file }
  finish() { return this.onload({target: {result: this.file.buffer}}) }
  fail() { this.onerror() }
}
const csvFile = (name, text) => ({name, buffer: new TextEncoder().encode(text).buffer})

function setup(extra = {}) {
  const log = {tables: [], errors: [], starts: 0}
  const s = useSheetFile({
    onTable: t => { log.tables.push(t) },
    onError: m => { log.errors.push(m) },
    onStart: () => { log.starts++ },
    ...extra,
  })
  return {s, log}
}

beforeEach(() => { readers = []; globalThis.FileReader = FakeReader })
afterEach(() => { delete globalThis.FileReader })

describe('useSheetFile', () => {
  it('2행 이상 CSV를 표로 넘기고 읽기 표시를 끈다', async () => {
    const {s, log} = setup()
    expect(s.readFile(csvFile('a.csv', 'h1,h2\n1,2'))).toBe(true)
    expect(s.reading.value).toBe(true)
    await readers[0].finish()
    expect(log.tables[0].rows).toEqual([['h1', 'h2'], ['1', '2']])
    expect(s.reading.value).toBe(false)
  })

  it('읽는 중 들어온 파일은 무시한다(먼저 넣은 파일이 이긴다)', async () => {
    const {s, log} = setup()
    s.readFile(csvFile('first.csv', 'a\n1'))
    expect(s.readFile(csvFile('second.csv', 'b\n2'))).toBe(false)
    expect(readers).toHaveLength(1)
    expect(log.starts).toBe(1)
    await readers[0].finish()
    expect(log.tables).toHaveLength(1)
    expect(s.readFile(csvFile('third.csv', 'c\n3'))).toBe(true)
  })

  it('호출부가 바쁘면 받지 않는다', () => {
    const {s, log} = setup({isBusy: () => true})
    expect(s.readFile(csvFile('a.csv', 'a\n1'))).toBe(false)
    expect(log.starts).toBe(0)
  })

  it('확장자 오류는 읽기 표시를 켜지 않는다', () => {
    const {s, log} = setup()
    s.readFile(csvFile('a.xls', ''))
    s.readFile(csvFile('a.txt', ''))
    expect(log.errors).toEqual([
      'XLS 형식은 지원되지 않습니다. XLSX 형식으로 변환 후 다시 시도해주세요.',
      'CSV(.csv) 또는 엑셀(.xlsx) 파일만 지원합니다.',
    ])
    expect(s.reading.value).toBe(false)
  })

  it('dragover·dragleave가 강조 상태를 바꾸고 dragover는 기본 동작을 막는다', () => {
    const {s} = setup()
    let prevented = 0
    s.onDragOver({preventDefault: () => { prevented++ }})
    expect(s.dragging.value).toBe(true)
    expect(prevented).toBe(1)
    s.onDragLeave()
    expect(s.dragging.value).toBe(false)
  })

  it('drop은 첫 파일을 읽고 강조를 끈다. 파일이 없으면 읽지 않는다', () => {
    const {s, log} = setup()
    let prevented = 0
    const drop = files => ({preventDefault: () => { prevented++ }, dataTransfer: {files}})
    s.dragging.value = true
    s.onDrop(drop([]))
    expect(s.dragging.value).toBe(false)
    expect(log.starts).toBe(0)
    s.onDrop(drop([csvFile('a.csv', 'a\n1')]))
    expect(log.starts).toBe(1)
    expect(prevented).toBe(2)
  })

  it('change는 첫 파일을 읽고 입력 값을 비운다(같은 파일 다시 고르기)', () => {
    const {s, log} = setup()
    const empty = {target: {files: [], value: 'x'}}
    s.onFileChange(empty)
    expect(empty.target.value).toBe('')
    expect(log.starts).toBe(0)
    const picked = {target: {files: [csvFile('a.csv', 'a\n1')], value: 'x'}}
    s.onFileChange(picked)
    expect(picked.target.value).toBe('')
    expect(log.starts).toBe(1)
  })

  it('호출부가 바쁘면 drop도 무시한다', () => {
    const {s, log} = setup({isBusy: () => true})
    s.onDrop({preventDefault: () => {}, dataTransfer: {files: [csvFile('a.csv', 'a\n1')]}})
    expect(log.starts).toBe(0)
    expect(readers).toHaveLength(0)
  })

  it('2행 미만·읽기 실패·처리 예외 모두 오류를 알리고 읽기 표시를 끈다', async () => {
    const {s, log} = setup()
    s.readFile(csvFile('a.csv', 'only'))
    await readers[0].finish()
    s.readFile(csvFile('b.csv', 'a\n1'))
    readers[1].fail()
    const bad = setup({onTable: () => { throw new Error('boom') }})
    bad.s.readFile(csvFile('c.csv', 'a\n1'))
    await readers[2].finish()
    expect(log.errors).toEqual([
      '데이터가 없습니다. 헤더 행 포함 최소 2행이 필요합니다.',
      '파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.',
    ])
    expect(bad.log.errors).toEqual(['파일을 파싱하는 중 오류가 발생했습니다: boom'])
    expect(s.reading.value).toBe(false)
    expect(bad.s.reading.value).toBe(false)
  })

  it('multiple이면 넣은 파일을 모두 차례로 읽고, 다 읽을 때까지 읽기 표시를 켜 둔다', async () => {
    const got = []
    const s = useSheetFile({
      multiple: true,
      onTable: (t, f) => { got.push([f.name, t.rows[1][0]]) },
      onError: (m, f) => { got.push([f.name, 'error']) },
    })
    const tick = () => new Promise(r => setTimeout(r, 0))
    const p = s.readFiles([csvFile('a.csv', 'h\n1'), csvFile('b.txt', ''), csvFile('c.csv', 'h\n3')])
    expect(s.reading.value).toBe(true)
    await readers[0].finish()
    expect(s.reading.value).toBe(true) // 한 파일이 끝나도 내리지 않는다
    await tick()
    await readers[1].finish()
    expect(await p).toBe(true)
    expect(got).toEqual([['a.csv', '1'], ['b.txt', 'error'], ['c.csv', '3']])
    expect(s.reading.value).toBe(false)
    expect(await s.readFiles([])).toBe(false)
  })

  it('multiple이 아니면 드롭한 첫 파일만 읽는다(기존 화면 동작)', () => {
    const {s, log} = setup()
    s.onDrop({preventDefault() {}, dataTransfer: {files: [csvFile('a.csv', 'a\n1'), csvFile('b.csv', 'b\n2')]}})
    expect(readers).toHaveLength(1)
    expect(log.starts).toBe(1)
  })
})
