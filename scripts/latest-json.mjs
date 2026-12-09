// 업데이터 메타데이터(latest.json)를 만든다(#80). **정의는 여기 하나다** — GitHub 워크플로
// (publish.yml)와 로컬 릴리스(scripts/release.mjs)가 같이 부른다.
//
//   node scripts/latest-json.mjs <버전> <owner/repo> <폴더>
//
// <폴더>에 `school-record-app-<버전>-windows-x64-setup.exe`와 그 `.sig`가 있어야 한다.
// 같은 폴더에 latest.json을 쓴다. url은 같은 이름의 릴리스(태그 = 버전)에 올라갈 그 설치 파일이다.
//
// 앱은 requireSignedVersion으로 서명에 묶인 버전을 요구한다. 서명이 버전을 담지 않거나
// 다른 버전이면 설치본이 모두 거부하므로, 여기서 먼저 멈춘다(릴리스를 만들기 전에).
import {existsSync, readFileSync, writeFileSync} from 'node:fs'
import {join} from 'node:path'
import {pathToFileURL} from 'node:url'

export function installerName(version) {
  return `school-record-app-${version}-windows-x64-setup.exe`
}

export function writeLatestJson(version, repo, dir) {
  const exe = installerName(version)
  const sigPath = join(dir, `${exe}.sig`)
  if (!existsSync(join(dir, exe)) || !existsSync(sigPath)) {
    throw new Error(`${dir}에 ${exe}와 그 .sig가 있어야 합니다.`)
  }
  const signature = readFileSync(sigPath, 'utf8').trim()
  const comment = Buffer.from(signature, 'base64').toString('utf8')
  if (!comment.split(/[\t\r\n]/).includes(`version:${version}`)) {
    throw new Error(`업데이터 서명에 버전 ${version}이 묶여 있지 않습니다. 서명을 다시 만들어 주세요.`)
  }
  const platform = {
    signature,
    url: `https://github.com/${repo}/releases/download/${version}/${exe}`,
  }
  const body = {
    version,
    notes: '',
    pub_date: new Date().toISOString(),
    platforms: {'windows-x86_64': platform, 'windows-x86_64-nsis': platform},
  }
  const out = join(dir, 'latest.json')
  writeFileSync(out, JSON.stringify(body, null, 2))
  return out
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [version, repo, dir] = process.argv.slice(2)
  if (!version || !repo || !dir) {
    console.error('사용법: node scripts/latest-json.mjs <버전> <owner/repo> <폴더>')
    process.exit(2)
  }
  try {
    console.log(readFileSync(writeLatestJson(version, repo, dir), 'utf8'))
  } catch (e) {
    console.error(`::error::${e.message}`)
    process.exit(1)
  }
}
