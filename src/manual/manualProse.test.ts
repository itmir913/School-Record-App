// 사용 설명서 본문에 물러난 순우리말이 없는지 본다(#57). 대상은 매뉴얼 장 파일뿐이다 —
// 앱 화면 문구는 이 검사의 범위가 아니다. 목록과 규칙의 뜻은 retired-words.ts 머리말에 있다.
import {describe, expect, it} from 'vitest'
import {existsSync, readdirSync, readFileSync} from 'node:fs'
import {join} from 'node:path'
import {matches, RETIRED_WORDS, retiredIn} from './retired-words'

// 새 장 파일(src/manual/chapters)이 생기기 전까지는 지금 매뉴얼을 본다.
const CHAPTER_DIR = join(__dirname, '../../public/manual/sections')

/**
 * 장 파일에서 사람이 읽는 본문만 남긴다. 빼는 것: HTML 주석, 태그, 그리고 **앱 화면의 이름표를
 * 그대로 인용한 곳**(`.mm-ui` 단추 이름, `<kbd>`) — 매뉴얼이 앱 이름표를 바꿀 수는 없다.
 */
export function proseOf(html: string): string {
  return html
    .replace(/<!--[\s\S]*?-->/g, ' ')
    .replace(/<kbd\b[\s\S]*?<\/kbd>/gi, ' ')
    .replace(/<span class="mm-ui"[^>]*>[\s\S]*?<\/span>/gi, ' ')
    .replace(/<[^>]+>/g, ' ')
    .replace(/&[a-z]+;/g, ' ')
}

describe('금지어 목록 자기 시험', () => {
  for (const word of RETIRED_WORDS) {
    it(word.retired, () => {
      for (const h of word.hits) expect(matches(word, h), `'${h}'를 잡아야 한다`).toBe(true)
      for (const m of word.misses) expect(matches(word, m), `'${m}'를 잡으면 안 된다`).toBe(false)
    })
  }
})

describe('인용 제거', () => {
  it('단추 이름과 키는 검사하지 않는다', () => {
    expect(retiredIn(proseOf('<span class="mm-ui">최근 목록 비우기</span>를 누릅니다'))).toEqual([])
    expect(retiredIn(proseOf('칸을 비워 둡니다'))).not.toEqual([])
  })
})

describe('매뉴얼 본문', () => {
  const files = existsSync(CHAPTER_DIR) ? readdirSync(CHAPTER_DIR).filter((f) => f.endsWith('.html')) : []
  for (const file of files) {
    it(file, () => {
      const found = proseOf(readFileSync(join(CHAPTER_DIR, file), 'utf8'))
        .split('\n')
        .flatMap((line, i) => retiredIn(line).map((h) => `${i + 1}행 '${h.found}' (${h.retired} → ${h.instead})`))
      expect(found).toEqual([])
    })
  }
})
