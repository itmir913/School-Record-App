/**
 * 이름 표기 맞추기와 가져오기의 활동 이름 매칭.
 *
 * 파일의 활동 이름과 DB의 활동 이름은 글자는 같아도 표기(한글 조합 방식, 가운데점 문자)가
 * 다를 수 있다. 가져오기 세 형식(A·B·나이스)이 같은 규칙으로 기존 활동에 연결하도록 여기에 모은다.
 * DB를 읽지도 쓰지 않는 비교다.
 */

/** 가운데점으로 쓰이는 다른 문자들. 손으로 옮겨 적거나 다른 프로그램을 거치면 섞인다. */
const MIDDLE_DOT_VARIANTS = /[∙ㆍ・]/g

/** 표기만 맞춘다(NFC, 가운데점 → U+00B7). 글자는 바꾸지 않는다. */
export function unifyNotation(s: string): string {
  return s.normalize('NFC').replace(MIDDLE_DOT_VARIANTS, '·')
}

/** 활동 이름의 비교 키: 앞뒤 공백을 빼고 표기를 맞춘다. */
export function activityNameKey(s: string): string {
  return unifyNotation(s.trim())
}

/**
 * 파일의 활동 이름(원문 표기들)을 DB 활동에 연결한다. 연결할 활동 id, 자동으로 연결하지 않으면 null.
 *
 * ① 글자까지 같은 DB 활동이 있으면 그것. 원문 표기들이 서로 다른 DB 활동에 글자까지 같으면 '여러 개'라 null.
 * ② 없으면 비교 키(`activityNameKey`)가 같은 DB 활동이 정확히 하나일 때 그것.
 * ③ 0개나 여러 개면 null — 받는 화면이 기본값('새로 만들기')을 정하고 사용자가 바꾼다.
 *
 * 나이스 양식은 열 이름을 통일 표기로 바꾸므로, ①을 판정하려면 원문 표기 목록을 넘겨야 한다.
 */
export function matchActivity(
    spellings: readonly string[],
    dbActivities: readonly {id: number; name: string}[],
): number | null {
  const exact = new Set(dbActivities.filter(a => spellings.includes(a.name)).map(a => a.id))
  if (exact.size === 1) return [...exact][0]
  if (exact.size > 1) return null
  const keys = new Set(spellings.map(activityNameKey))
  const near = new Set(dbActivities.filter(a => keys.has(activityNameKey(a.name))).map(a => a.id))
  return near.size === 1 ? [...near][0] : null
}

/**
 * `matchActivity`가 null을 돌려준 까닭이 '후보가 여럿'인가. 후보가 없으면(새 활동) false.
 * 받는 화면이 고를 수 없을 때(빠른 시작) 그 파일을 막는 데 쓴다. 판정 규칙은 `matchActivity`와 같다.
 */
export function isAmbiguousActivityMatch(
    spellings: readonly string[],
    dbActivities: readonly {id: number; name: string}[],
): boolean {
  if (matchActivity(spellings, dbActivities) !== null) return false
  const exact = new Set(dbActivities.filter(a => spellings.includes(a.name)).map(a => a.id))
  if (exact.size > 1) return true
  const keys = new Set(spellings.map(activityNameKey))
  return new Set(dbActivities.filter(a => keys.has(activityNameKey(a.name))).map(a => a.id)).size > 1
}

/**
 * 새로 만들 활동 이름이 기존 활동과 글자까지 같은가. 같은 활동의 id, 없으면 null.
 *
 * `names`는 파일의 활동 이름과(나이스 양식이면) 그 열의 원문 표기들이다. 각 이름을 **트림해** DB 이름과
 * 비교한다(Rust 미리보기·적용과 같은 기준). `names` 순서대로 처음 찾은 활동을 돌려준다.
 * 같은 이름으로 '새로 만들기'를 보내면 Rust가 거부한다 — 화면이 그 선택을 미리 막는 데 쓴다
 * (docs/plans/import-new-activity-collision.md). 화면은 원문 표기까지 봐서 Rust보다 엄격하다(의도).
 */
export function sameNameActivityId(
    names: readonly string[],
    dbActivities: readonly {id: number; name: string}[],
): number | null {
  for (const n of names) {
    const t = n.trim()
    const hit = dbActivities.find(a => a.name === t)
    if (hit) return hit.id
  }
  return null
}
