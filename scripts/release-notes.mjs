// 릴리스 본문(마크다운)을 만든다. **변경 내역 문구의 정의는 src/data/releaseNotes.ts
// 하나다** — 앱의 새 소식 창과 GitHub 릴리스 본문이 같은 내역을 보여 준다. 제목·안내·다운로드
// 틀은 릴리스 본문에만 있다. GitHub 워크플로
// (publish.yml)와 로컬 릴리스(scripts/release.mjs)가 같이 부른다.
//
//   node scripts/release-notes.mjs <버전> <출력 파일>
//
// 그 버전의 노트가 없으면 실패한다. 본문 없는 릴리스를 만들지 않는다 — 앱의 새 소식 창도
// 같은 노트를 찾으므로, 노트를 빠뜨린 채 배포하면 사용자에게도 빈 소식이 간다.
// .ts를 그대로 import한다(Node 23.6+의 타입 제거). 워크플로는 Node 24를 쓴다.
import {writeFileSync} from 'node:fs'
import {pathToFileURL} from 'node:url'

const SECTIONS = [
  ['breaking', '주의'],
  ['features', '새 기능'],
  ['improvements', '개선'],
  ['bugFixes', '버그 수정'],
]

// 요약 문단은 노트에 없다. 초안에서 이 자리를 직접 고쳐 쓴 뒤 공개한다.
export const SUMMARY_PLACEHOLDER = '(여기에 이번 업데이트 요약 문장을 적어 주세요)'

// macos: 로컬 릴리스(release.mjs)는 macOS 파일을 굽지 않으므로 false를 넘긴다.
export async function releaseNotesMarkdown(version, {macos = true} = {}) {
  const {RELEASE_NOTES} = await import(new URL('../src/data/releaseNotes.ts', import.meta.url).href)
  const note = RELEASE_NOTES.find(n => n.version === version)
  if (!note) {
    throw new Error(`src/data/releaseNotes.ts에 ${version}의 릴리즈 노트가 없습니다. 노트를 먼저 작성해 주세요.`)
  }
  const file = suffix => `\`school-record-app-${version}-${suffix}\``
  const downloads = [
    ...(macos ? [`- **macOS:** ${file('macos-setup.dmg')}`] : []),
    `- **Windows 설치형:** ${file('windows-x64-setup.zip')}`,
    `- **Windows 무설치형:** ${file('windows-x64-portable.zip')}`,
  ]
  const sections = []
  for (const [key, title] of SECTIONS) {
    const items = note[key]
    if (items?.length) sections.push(`## ${title}\n\n${items.map(s => `- ${s}`).join('\n')}`)
  }
  if (!sections.length) throw new Error(`${version}의 릴리즈 노트에 항목이 하나도 없습니다.`)
  const parts = [
    `# 🚀 v${version} 업데이트 안내`,
    SUMMARY_PLACEHOLDER,
    '설치형은 앱 안에서 바로 업데이트할 수 있습니다(Windows는 0.4.0부터, macOS는 0.4.7부터). 그보다 이전 버전과 포터블은 새 파일을 내려받아 주세요. 업데이트하기 전에는 **DB 파일을 반드시 안전한 곳에 백업**해 주세요.',
    `## 다운로드\n\n${downloads.join('\n')}`,
    ...sections,
  ]
  parts.push('---\n\n아래 Assets에서 운영체제에 맞는 파일을 내려받아 설치하세요.')
  return parts.join('\n\n') + '\n'
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [version, out] = process.argv.slice(2)
  if (!version || !out) {
    console.error('usage: node scripts/release-notes.mjs <버전> <출력 파일>')
    process.exit(1)
  }
  try {
    writeFileSync(out, await releaseNotesMarkdown(version))
    console.log(`릴리스 본문을 ${out}에 썼습니다(${version}).`)
  } catch (e) {
    console.error(`::error::${e.message}`)
    process.exit(1)
  }
}
