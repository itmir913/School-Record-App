import { describe, it, expect } from 'vitest'
import { performInspection, buildSynonymMatcher, detectInText, matchRanges } from './synonymService'

const group = (id: number, name: string, words: string[]) => ({
  id, name, created_at: '', items: words.map((word, i) => ({id: i + 1, group_id: id, word})),
})

const record = (id: number, content: string) => ({
  id, activity_name: '활동', student_name: '홍길동', area_name: '영역',
  grade: 1, class_num: 1, number: 1, content,
  activity_id: 1, student_id: id, areas: [{id: 1, name: '영역'}],
})

describe('performInspection', () => {
  it('선택한 그룹의 단어만 찾는다', () => {
    const groups = [group(1, '노력', ['노력', '열심']), group(2, '기타', ['협동'])]
    const records = [record(1, '노력하고 협동함')]

    const result = performInspection([1], groups, records)
    expect(result).toHaveLength(1)
    expect(result[0].detectedWords).toEqual(['노력'])
  })

  it('선택한 그룹이 없으면 빈 배열', () => {
    expect(performInspection([], [group(1, 'g', ['노력'])], [record(1, '노력함')])).toEqual([])
  })

  it('단어가 없는 그룹만 선택하면 빈 배열', () => {
    expect(performInspection([1], [group(1, 'g', [])], [record(1, '노력함')])).toEqual([])
  })

  it('공백뿐인 단어는 무시한다', () => {
    expect(performInspection([1], [group(1, 'g', ['  '])], [record(1, '노력함')])).toEqual([])
  })

  it('매칭되지 않은 기록은 결과에서 빠진다', () => {
    const result = performInspection([1], [group(1, 'g', ['노력'])], [
      record(1, '노력함'),
      record(2, '전혀 다른 내용'),
    ])
    expect(result.map(r => r.record.id)).toEqual([1])
  })

  it('같은 단어가 여러 번 나와도 한 번만 보고한다', () => {
    const result = performInspection([1], [group(1, 'g', ['노력'])], [record(1, '노력 노력 노력')])
    expect(result[0].detectedWords).toEqual(['노력'])
  })

  it('여러 그룹의 단어를 함께 찾는다', () => {
    const groups = [group(1, 'a', ['노력']), group(2, 'b', ['협동'])]
    const result = performInspection([1, 2], groups, [record(1, '노력하고 협동함')])
    expect(result[0].detectedWords.sort()).toEqual(['노력', '협동'])
  })

  it('정규식 특수문자가 단어에 있어도 문자 그대로 찾는다', () => {
    // escapeRegex가 없으면 '(' 하나로 정규식이 깨지거나 엉뚱하게 매칭된다.
    const result = performInspection([1], [group(1, 'g', ['C++', 'a.b'])], [
      record(1, 'C++를 배우고 a.b를 씀'),
    ])
    expect(result[0].detectedWords.sort()).toEqual(['C++', 'a.b'])
  })

  it('정규식 특수문자가 임의 문자로 매칭되지 않는다', () => {
    // 'a.b'가 이스케이프되지 않으면 'axb'에도 매칭된다.
    expect(performInspection([1], [group(1, 'g', ['a.b'])], [record(1, 'axb')])).toEqual([])
  })

  it('영문 단어는 대소문자를 구분한다', () => {
    expect(performInspection([1], [group(1, 'g', ['AI'])], [record(1, 'ai 활용')])).toEqual([])
  })

  it('중복 단어는 한 번만 검사한다', () => {
    const groups = [group(1, 'a', ['노력']), group(2, 'b', ['노력'])]
    const result = performInspection([1, 2], groups, [record(1, '노력함')])
    expect(result[0].detectedWords).toEqual(['노력'])
  })

  it('겹치는 단어는 입력 순서와 무관하게 긴 단어가 먼저 잡힌다', () => {
    // 2026-12-26 소유자 결정: 긴 단어 우선. 구글이 먼저 입력돼 있어도 구글문서는 구글문서로 잡힌다.
    const groups = [group(1, 'g', ['구글', '구글문서', '문서'])]
    const result = performInspection([1], groups, [record(1, '구글문서와 문서와 구글')])
    expect(result[0].detectedWords).toEqual(['구글문서', '문서', '구글'])
  })
})

describe('buildSynonymMatcher', () => {
  it('그룹이 없거나 단어가 공백뿐이면 null', () => {
    expect(buildSynonymMatcher([], [1])).toBeNull()
    expect(buildSynonymMatcher([group(1, 'g', ['  ', ''])], [1])).toBeNull()
  })

  it('꺼진(선택하지 않은) 그룹은 제외한다', () => {
    const m = buildSynonymMatcher([group(1, 'a', ['노력']), group(2, 'b', ['협동'])], [2])
    expect([...m!.groupOf.keys()]).toEqual(['협동'])
    expect(buildSynonymMatcher([group(1, 'a', ['노력'])], [])).toBeNull()
  })

  it('정규식 특수문자를 이스케이프한다', () => {
    const m = buildSynonymMatcher([group(1, 'g', ['a.b', 'C++'])], [1])!
    expect(detectInText('axb', m)).toEqual([])
    expect(detectInText('C++ a.b', m).map(h => h.word)).toEqual(['C++', 'a.b'])
  })

  it('단어를 trim하고 단어에서 그룹 이름을 찾을 수 있다', () => {
    const m = buildSynonymMatcher([group(1, '노력군', [' 노력 '])], [1])!
    expect(m.groupOf.get('노력')).toBe('노력군')
  })
})

describe('detectInText', () => {
  const groups = [group(1, '노력군', ['노력', '열심']), group(2, '문서군', ['구글', '구글문서'])]

  it('matcher가 null이면 빈 배열', () => {
    expect(detectInText('노력함', null)).toEqual([])
  })

  it('빈 글이면 빈 배열', () => {
    expect(detectInText('', buildSynonymMatcher(groups, [1, 2]))).toEqual([])
  })

  it('글에 처음 나온 순서로, 같은 단어는 한 번만, 그룹 이름과 위치를 담는다', () => {
    const m = buildSynonymMatcher(groups, [1, 2])
    expect(detectInText('열심히 노력, 노력, 열심', m)).toEqual([
      { word: '열심', group: '노력군', at: 0 },
      { word: '노력', group: '노력군', at: 4 },
    ])
  })

  it('점검과 같은 겹침 처리: 구글이 먼저 입력돼 있어도 구글문서가 잡힌다', () => {
    const m = buildSynonymMatcher(groups, [2])
    expect(detectInText('구글문서', m).map(h => h.word)).toEqual(['구글문서'])
  })

  it('호출을 거듭해도 결과가 같다(lastIndex 공유 없음)', () => {
    const m = buildSynonymMatcher(groups, [1])
    expect(detectInText('노력', m)).toEqual(detectInText('노력', m))
  })
})

describe('matchRanges', () => {
  const groups = [group(1, 'g', ['노력', '열심'])]

  it('matcher가 null이면 빈 배열', () => {
    expect(matchRanges('노력', null)).toEqual([])
  })

  it('여러 번 나온 단어를 모두 돌려준다', () => {
    const m = buildSynonymMatcher(groups, [1])
    expect(matchRanges('노력, 열심, 노력', m)).toEqual([
      { start: 0, end: 2, word: '노력' },
      { start: 4, end: 6, word: '열심' },
      { start: 8, end: 10, word: '노력' },
    ])
  })

  it('첫 위치가 detectInText의 at과 일치한다', () => {
    const m = buildSynonymMatcher(groups, [1])
    const text = '가 열심 나 노력 열심'
    const firsts = new Map<string, number>()
    for (const r of matchRanges(text, m)) if (!firsts.has(r.word)) firsts.set(r.word, r.start)
    for (const h of detectInText(text, m)) expect(firsts.get(h.word)).toBe(h.at)
  })
})
