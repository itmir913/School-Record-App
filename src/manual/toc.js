// 설명서 목차: 부 → 장. 장 본문은 chapters/<file>.html 이고, 절 목록은 그 파일의 <h2>에서 읽는다
// (목차와 본문이 갈라지지 않게 절 제목은 한 곳에만 적는다).
const raw = import.meta.glob('./chapters/*.html', {query: '?raw', import: 'default', eager: true})

export const PARTS = [
  {part: '제1부 — 시작하기', chs: [
    {file: 'intro', t: '프로그램 소개'},
    {file: 'install', t: '설치와 업데이트'},
    {file: 'files', t: '파일 만들기·열기'},
    {file: 'concepts', t: '기본 개념: 영역과 활동'},
  ]},
  {part: '제2부 — 준비하기', chs: [
    {file: 'quickstart', t: '빠른 시작'},
    {file: 'students', t: '학생 관리'},
    {file: 'areas', t: '영역 구성'},
    {file: 'activities', t: '활동 관리'},
    {file: 'import', t: '가져오기'},
  ]},
  {part: '제3부 — 작성하기', chs: [
    {file: 'record', t: '생기부 작성 화면'},
    {file: 'live-synonym', t: '실시간 유의어 탐지'},
    {file: 'snapshot', t: '스냅샷'},
  ]},
  {part: '제4부 — 점검하기', chs: [
    {file: 'spellcheck', t: '맞춤법 검사'},
    {file: 'similarity', t: '문장 유사도 검증'},
    {file: 'inspect', t: '기재 유의어 점검'},
    {file: 'replace', t: '텍스트 일괄 치환'},
  ]},
  {part: '제5부 — 내보내기', chs: [
    {file: 'export', t: 'NEIS 입력용 내보내기'},
    {file: 'checklist', t: '활동 체크리스트 내보내기'},
  ]},
  {part: '부록', chs: [
    {file: 'settings', t: '프로그램 설정'},
    {file: 'shortcuts', t: '단축키'},
    {file: 'faq', t: '자주 묻는 질문'},
  ]},
]

/** 장 본문의 <h2>에 차례로 s1, s2 … id를 달고, 그 제목들을 절 목록으로 낸다. */
function withSections(html, n) {
  const secs = []
  const body = html.replace(/<h2>([\s\S]*?)<\/h2>/g, (_, title) => {
    secs.push(title.replace(/<[^>]+>/g, '').trim())
    return `<h2 id="s${secs.length}"><span class="n">${n}.${secs.length}</span>${title}</h2>`
  })
  return {body, secs}
}

/** 전체 장을 순서대로 펼친 목록. 본문 파일이 없으면 시작할 때 바로 드러나게 던진다. */
export const CHAPTERS = PARTS.flatMap((p) => p.chs.map((c) => ({...c, part: p.part}))).map((c, i) => {
  const html = raw[`./chapters/${c.file}.html`]
  if (html === undefined) throw new Error(`설명서 본문 파일이 없습니다: chapters/${c.file}.html`)
  return {...c, n: i + 1, ...withSections(html, i + 1), text: html.replace(/<[^>]+>/g, ' ')}
})
