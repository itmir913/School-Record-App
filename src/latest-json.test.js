import {mkdtempSync, readFileSync, rmSync, writeFileSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join} from 'node:path'
import {afterEach, beforeEach, describe, expect, it} from 'vitest'
import {installerName, macArchiveName, writeLatestJson} from '../scripts/latest-json.mjs'

const V = '9.9.9'
const sig = version => Buffer.from(`untrusted comment: x\nsig\ntrusted comment: t\tversion:${version}\n`).toString('base64')

describe('latest.json', () => {
  let dir
  const put = (name, version = V) => {
    writeFileSync(join(dir, name), 'x')
    writeFileSync(join(dir, `${name}.sig`), sig(version))
  }
  const platforms = out => JSON.parse(readFileSync(out, 'utf8')).platforms
  beforeEach(() => { dir = mkdtempSync(join(tmpdir(), 'latest-json-')) })
  afterEach(() => rmSync(dir, {recursive: true, force: true}))

  it('Windows와 macOS 항목을 함께 쓴다', () => {
    put(installerName(V))
    put(macArchiveName(V))
    const p = platforms(writeLatestJson(V, 'o/r', dir))
    expect(p['windows-x86_64'].url).toBe(`https://github.com/o/r/releases/download/${V}/${installerName(V)}`)
    expect(p['darwin-aarch64'].url).toBe(`https://github.com/o/r/releases/download/${V}/${macArchiveName(V)}`)
    expect(p['darwin-x86_64']).toEqual(p['darwin-aarch64'])
  })

  it('macOS 파일이 빠지면 조용히 넘어가지 않는다', () => {
    put(installerName(V))
    expect(() => writeLatestJson(V, 'o/r', dir)).toThrow(macArchiveName(V))
  })

  it('macOS를 굽지 않는 로컬 릴리스는 Windows만 쓴다', () => {
    put(installerName(V))
    expect(Object.keys(platforms(writeLatestJson(V, 'o/r', dir, {macos: false})))).toEqual(['windows-x86_64', 'windows-x86_64-nsis'])
  })

  it('서명의 버전이 다르면 멈춘다', () => {
    put(installerName(V))
    put(macArchiveName(V), '1.0.0')
    expect(() => writeLatestJson(V, 'o/r', dir)).toThrow('묶여 있지 않습니다')
  })
})
