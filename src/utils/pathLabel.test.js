import {describe, expect, it} from 'vitest'
import {shortenDir, splitPath} from './pathLabel'

// 글자 수를 폭으로 보는 단순한 잣대. 실제 화면은 픽셀 폭을 잰다.
const within = (n) => (s) => Array.from(s).length <= n

describe('splitPath', () => {
  it('윈도 경로를 이름과 폴더로 나눈다', () => {
    expect(splitPath('C:\\a\\b\\학급.db')).toEqual({name: '학급.db', dir: 'C:\\a\\b'})
  })
  it('유닉스 경로도 나눈다', () => {
    expect(splitPath('/home/t/학급.db')).toEqual({name: '학급.db', dir: '/home/t'})
  })
  it('구분자가 없으면 폴더는 비어 있다', () => {
    expect(splitPath('학급.db')).toEqual({name: '학급.db', dir: ''})
  })
})

describe('splitPath — 파일 이름', () => {
  it.each([
    ['C:\\a\\b.xlsx', 'b.xlsx'],
    ['/a/b.xlsx', 'b.xlsx'],
    ['C:\\a/b\\c/d.db', 'd.db'],
    ['C:/a\\b.db', 'b.db'],
    ['b.db', 'b.db'],
    ['C:\\a\\', ''],
    ['/a/', ''],
    ['', ''],
  ])('%j → %j', (path, name) => {
    expect(splitPath(path).name).toBe(name)
  })
})

describe('shortenDir', () => {
  it('들어가면 그대로 둔다', () => {
    expect(shortenDir('C:\\a\\b', within(20))).toBe('C:\\a\\b')
  })
  it('폴더 구분자 단위로 가운데를 줄이고 끝쪽 폴더를 최대한 남긴다', () => {
    const dir = 'C:\\Users\\teacher\\Documents\\생기부\\2026학년도'
    expect(shortenDir(dir, within(22))).toBe('C:\\…\\생기부\\2026학년도')
  })
  it('끝 폴더 하나도 넘치면 그 이름의 가운데를 줄인다', () => {
    const dir = 'C:\\Users\\아주아주긴학년말창의적체험활동종합정리최종본'
    const got = shortenDir(dir, within(16))
    expect(got.startsWith('C:\\…\\')).toBe(true)
    expect(Array.from(got).length).toBeLessThanOrEqual(16)
    expect(got.slice(5)).toMatch(/^아.*….*본$/)
  })
  it('유닉스 경로는 / 로 자른다', () => {
    expect(shortenDir('/home/teacher/docs/생기부', within(14))).toBe('/…/docs/생기부')
  })
  it('빈 값도 안전하다', () => {
    expect(shortenDir('', within(5))).toBe('')
  })
})
