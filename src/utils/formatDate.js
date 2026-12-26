/** DB의 UTC 시각('YYYY-MM-DD HH:MM:SS')을 이 PC의 시간대로 보여 준다. */
export function formatDate(str) {
  const d = new Date(str.replace(' ', 'T') + 'Z')
  return d.toLocaleString('ko-KR', {
    year: 'numeric', month: '2-digit', day: '2-digit',
    hour: '2-digit', minute: '2-digit',
  })
}
