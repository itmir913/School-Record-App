/** 검사 중인 글 한 건의 상태 문구와 색. `clean`은 남은 지적이 없다는 뜻이다. 맞춤법 검사 화면과 기록 셀의 검사 창이 함께 쓴다. */
export function spellState(item) {
    if (item.active) return {text: '검사 중', class: 'text-ink'}
    if (item.suggestions.length) return {text: '수정 필요', class: 'is-fix'}
    if (item.error) return {text: '오류', class: 'is-fix'}
    if (item.checking) return {text: '대기', class: 'text-ink-5'}
    if (item.unchecked) return {text: '미검사', class: 'text-ink-5'}
    if (item.edited) return {text: '✓ 수정함', class: 'text-green', clean: true}
    return {text: '✓ 이상 없음', class: 'text-green', clean: true}
}
