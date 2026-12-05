/**
 * 영역 이름을 앞 절반(head)과 뒤 절반(tail)으로 나눈다 — 가운데를 줄이기 위한 것이다.
 *
 * 이름의 구조(괄호·구분자)는 보지 않는다. 사용자가 이름을 어떻게 짓는지 앱이 알 수
 * 없으므로, 폭이 모자라면 가운데만 줄여 앞과 끝을 함께 남긴다.
 * 글자 단위로 나누되 서로게이트 쌍이 갈라지지 않게 코드 포인트로 센다.
 */
export function splitMiddle(name) {
  const chars = Array.from(String(name ?? ''))
  const mid = Math.ceil(chars.length / 2)
  return {head: chars.slice(0, mid).join(''), tail: chars.slice(mid).join('')}
}
