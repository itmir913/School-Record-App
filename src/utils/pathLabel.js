/**
 * 파일 경로를 폴더 이름과 그 폴더가 든 경로로 나누고, 좁은 칸에 맞게 줄인다.
 * 파일 경로를 다루는 화면들이 함께 쓰는 헬퍼다.
 */

/** 경로가 쓰는 구분자. 윈도는 `\`, 그 밖은 `/`. 섞여 있으면 `\`를 따른다. */
export function pathSeparator(path) {
  return String(path ?? '').includes('\\') ? '\\' : '/'
}

/** `C:\a\b\파일.db` → {name: '파일.db', dir: 'C:\a\b'} */
export function splitPath(path) {
  const p = String(path ?? '')
  const i = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'))
  if (i < 0) return {name: p, dir: ''}
  return {name: p.slice(i + 1), dir: p.slice(0, i)}
}

/**
 * 폴더 경로를 `fits(후보)`가 참이 되도록 줄인다.
 *
 * 1. 다 들어가면 그대로.
 * 2. 폴더 구분자 단위로 자른다 — 맨 앞(드라이브·루트)과 끝쪽 폴더들을 남기고 가운데를 `…`로.
 *    끝쪽은 들어가는 만큼 많이 남긴다.
 * 3. 끝 폴더 하나만 남겨도 넘치면 그 이름의 가운데를 줄인다(앞…끝).
 *
 * 폭을 재는 일은 부르는 쪽이 맡는다(`fits`). 글자 수로 어림하면 한글·영문 폭이 달라 틀린다.
 */
export function shortenDir(dir, fits) {
  const d = String(dir ?? '')
  if (!d || fits(d)) return d
  const sep = pathSeparator(d)
  const parts = d.split(sep)
  if (parts.length < 2) return middleCut(d, fits)

  const head = parts[0]
  const prefix = head + sep + '…' + sep
  // 끝쪽 폴더를 가장 많이 남기는 후보부터 시험한다.
  for (let from = 1; from < parts.length; from++) {
    const candidate = prefix + parts.slice(from).join(sep)
    if (fits(candidate)) return candidate
  }
  // 끝 폴더 하나도 넘친다: 그 이름의 가운데를 줄인다.
  const last = parts[parts.length - 1]
  return prefix + middleCut(last, (s) => fits(prefix + s))
}

/** 앞과 끝을 남기고 가운데를 `…`로 줄인다. 코드 포인트 단위라 서로게이트 쌍을 가르지 않는다. */
function middleCut(text, fits) {
  const chars = Array.from(text)
  // 남길 글자 수를 이분 탐색한다. 0이면 '…'만 남는다.
  let lo = 0
  let hi = chars.length - 1
  let best = '…'
  while (lo <= hi) {
    const keep = Math.floor((lo + hi) / 2)
    const front = Math.ceil(keep / 2)
    const back = keep - front
    const candidate = chars.slice(0, front).join('') + '…' + (back ? chars.slice(-back).join('') : '')
    if (fits(candidate)) {
      best = candidate
      lo = keep + 1
    } else {
      hi = keep - 1
    }
  }
  return best
}
