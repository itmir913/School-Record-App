interface SynonymWordItem {
  id: number
  group_id: number
  word: string
}

interface SynonymGroupFull {
  id: number
  name: string
  created_at: string
  items: SynonymWordItem[]
}

interface InspectRecord {
  id: number
  activity_name: string
  student_name: string
  area_name: string
  grade: number
  class_num: number
  number: number
  content: string
  activity_id: number
  student_id: number
  areas: {id: number; name: string}[]
}

export interface InspectResult {
  record: InspectRecord
  detectedWords: string[]
}

function escapeRegex(word: string): string {
  return word.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** 유의어 판정 기준. 정규식 원문과 단어 → 그룹 이름 표. 정규식 객체는 쓰는 쪽이 호출마다 만든다. */
export interface SynonymMatcher {
  source: string
  groupOf: Map<string, string>
}

export interface SynonymHit {
  word: string
  group: string
  at: number
}

export interface SynonymRange {
  start: number
  end: number
  word: string
}

/**
 * 켜진 그룹의 단어로 교대 정규식(`w1|w2|…`) 원문을 만든다.
 * 단어가 하나도 없으면 null(검사할 것 없음 — 실패가 아니다).
 * 정규식을 만들 수 없으면 던진다(이것만 실패다).
 * 같은 단어가 여러 그룹에 있으면 먼저 나온 그룹의 이름을 쓴다.
 */
export function buildSynonymMatcher(
  groups: SynonymGroupFull[],
  enabledGroupIds: Iterable<number>,
): SynonymMatcher | null {
  const enabled = new Set(enabledGroupIds)
  const groupOf = new Map<string, string>()
  for (const group of groups) {
    if (!enabled.has(group.id)) continue
    for (const item of group.items) {
      const w = item.word.trim()
      if (w && !groupOf.has(w)) groupOf.set(w, group.name)
    }
  }

  if (groupOf.size === 0) return null

  // 긴 단어부터 둔다. 정규식 선택(|)은 왼쪽 후보가 맞으면 거기서 끝나므로,
  // "성실"이 앞에 있으면 "성실함"이 영영 잡히지 않는다. 그룹 이름은 groupOf가 정한다.
  const source = Array.from(groupOf.keys())
    .sort((a, b) => b.length - a.length)
    .map(escapeRegex)
    .join('|')
  // 검증용. 만들 수 없으면 여기서 던진다.
  new RegExp(source, 'g')
  return { source, groupOf }
}

/** 글에서 찾은 유의어. 같은 단어는 처음 나온 것 하나만, 처음 나온 순서로. */
export function detectInText(text: string, matcher: SynonymMatcher | null): SynonymHit[] {
  if (!matcher || !text) return []
  const hits: SynonymHit[] = []
  const seen = new Set<string>()
  for (const m of text.matchAll(new RegExp(matcher.source, 'g'))) {
    const word = m[0]
    if (seen.has(word)) continue
    seen.add(word)
    hits.push({ word, group: matcher.groupOf.get(word) ?? '', at: m.index ?? 0 })
  }
  return hits
}

/** 글에서 찾은 모든 위치(강조용). detectInText와 같은 정규식이라 어긋나지 않는다. */
export function matchRanges(text: string, matcher: SynonymMatcher | null): SynonymRange[] {
  if (!matcher || !text) return []
  const ranges: SynonymRange[] = []
  for (const m of text.matchAll(new RegExp(matcher.source, 'g'))) {
    const start = m.index ?? 0
    ranges.push({ start, end: start + m[0].length, word: m[0] })
  }
  return ranges
}

/** 글을 [조각, 유의어 여부]로 나눈다. 조각을 이으면 원문이다. */
export function highlightParts(text: string, matcher: SynonymMatcher | null): {text: string, hit: boolean}[] {
  const parts: {text: string, hit: boolean}[] = []
  let pos = 0
  for (const r of matchRanges(text, matcher)) {
    if (r.start > pos) parts.push({text: text.slice(pos, r.start), hit: false})
    parts.push({text: text.slice(r.start, r.end), hit: true})
    pos = r.end
  }
  if (pos < text.length) parts.push({text: text.slice(pos), hit: false})
  return parts
}

export function performInspection(
  selectedGroupIds: number[],
  groups: SynonymGroupFull[],
  records: InspectRecord[],
): InspectResult[] {
  const matcher = buildSynonymMatcher(groups, selectedGroupIds)
  if (!matcher) return []

  const regex = new RegExp(matcher.source, 'g')

  return records.flatMap((record) => {
    const matches = record.content.match(regex)
    if (!matches) return []
    return [{ record, detectedWords: [...new Set(matches)] }]
  })
}
