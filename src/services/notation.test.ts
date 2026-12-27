import {describe, expect, it} from 'vitest'
import {activityNameKey, matchActivity, sameNameActivityId, unifyNotation} from './notation'

const NFD = (s: string) => s.normalize('NFD')

describe('unifyNotation', () => {
  it('NFC로 합치고 가운데점 변형을 U+00B7로 바꾼다', () => {
    expect(unifyNotation(NFD('자율'))).toBe('자율')
    expect(unifyNotation('자율ㆍ자치∙진로・봉사')).toBe('자율·자치·진로·봉사')
  })
})

describe('activityNameKey', () => {
  it('앞뒤 공백을 빼고 표기를 맞춘다', () => {
    expect(activityNameKey('  자율ㆍ자치 ')).toBe('자율·자치')
  })
})

describe('matchActivity', () => {
  const db = [{id: 1, name: '자율·자치'}, {id: 2, name: '봉사'}]

  it('① 글자까지 같은 활동', () => {
    expect(matchActivity(['봉사'], db)).toBe(2)
  })

  it('② 표기만 다른 활동이 하나면 연결한다(NFD·가운데점)', () => {
    expect(matchActivity(['자율ㆍ자치'], db)).toBe(1)
    expect(matchActivity([NFD('봉사')], db)).toBe(2)
  })

  it('③ 일치가 없으면 null', () => {
    expect(matchActivity(['진로'], db)).toBeNull()
  })

  it('DB에 표기만 다른 둘이 있으면 글자까지 같은 쪽', () => {
    const two = [{id: 1, name: '자율ㆍ자치'}, {id: 3, name: '자율·자치'}]
    expect(matchActivity(['자율·자치'], two)).toBe(3)
    expect(matchActivity(['자율ㆍ자치'], two)).toBe(1)
  })

  it('DB에 표기만 다른 둘이 있고 글자까지 같은 쪽이 없으면 여러 개라 null', () => {
    const two = [{id: 1, name: '자율ㆍ자치'}, {id: 3, name: '자율·자치'}]
    expect(matchActivity(['자율∙자치'], two)).toBeNull()
  })

  it('나이스: 원문 표기들이 서로 다른 DB 활동에 글자까지 같으면 여러 개라 null', () => {
    const two = [{id: 1, name: '자율ㆍ자치'}, {id: 3, name: '자율·자치'}]
    expect(matchActivity(['자율ㆍ자치', '자율·자치'], two)).toBeNull()
    // 원문 표기 하나만 글자까지 같으면 그쪽(나머지 표기는 정규화로 맞는 데 그친다)
    expect(matchActivity(['자율∙자치', '자율·자치'], two)).toBe(3)
  })
})

describe('sameNameActivityId — 새로 만들 이름이 기존 활동과 같은가', () => {
  const db = [{id: 1, name: '봉사'}, {id: 2, name: '자율·자치'}, {id: 3, name: '독서'}]

  it('글자까지 같으면 그 활동, 다르면 null', () => {
    expect(sameNameActivityId(['봉사'], db)).toBe(1)
    expect(sameNameActivityId(['축제'], db)).toBeNull()
  })

  it('파일 이름은 트림해 비교한다(Rust와 같은 기준)', () => {
    expect(sameNameActivityId([' 봉사 '], db)).toBe(1)
  })

  it('원문 표기 중 하나만 같아도 찾는다', () => {
    expect(sameNameActivityId(['자율ㆍ자치', '자율·자치'], db)).toBe(2)
  })

  it('names 순서대로 처음 찾은 활동을 돌려준다', () => {
    expect(sameNameActivityId(['독서', '봉사'], db)).toBe(3)
  })

  it('표기만 다른 이름은 같은 이름이 아니다', () => {
    expect(sameNameActivityId(['자율ㆍ자치'], db)).toBeNull()
  })

  it('빈 목록', () => {
    expect(sameNameActivityId([], db)).toBeNull()
    expect(sameNameActivityId(['봉사'], [])).toBeNull()
  })
})
