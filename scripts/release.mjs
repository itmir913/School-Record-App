// `npm run release` — 로컬에서 Windows 산출물을 굽고 GitHub 릴리스로 올린다(#80).
//
//   npm run release -- --key <개인키 파일> [--prerelease]
//
// 1. 설치 파일(NSIS, 업데이터 서명 포함)과 포터블 실행 파일을 굽는다 — `scripts/build.mjs`.
// 2. 올릴 파일을 `src-tauri/target/release-upload/<버전>/`에 모은다. 이름·구성은 GitHub
//    워크플로(build.yml·publish.yml)가 올리는 것과 같다.
//    - 압축한 설치 파일·포터블(내려받는 사람용), 압축하지 않은 설치 파일과 .sig(업데이터용),
//      latest.json(`scripts/latest-json.mjs` — 워크플로와 공용).
// 3. `gh release create <버전>`으로 올린다. 태그는 지금 커밋에 만든다.
//    - 기본은 **초안**이다. 초안은 어느 설치본에도 보이지 않는다.
//    - `--prerelease`는 **공개 프리릴리스**로 올린다. 파일은 누구나 받을 수 있지만 GitHub의
//      "latest"가 아니므로, 설치된 앱(`releases/latest/download/latest.json`을 본다)은
//      업데이트로 받지 않는다. 업데이터를 시험할 때 쓴다.
//
// macOS 산출물은 만들지 않는다(로컬 Windows 전용). 정식 배포는 지금처럼 publish 워크플로가 맡는다.
import {spawnSync} from 'node:child_process'
import {copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync} from 'node:fs'
import {join} from 'node:path'
import {tmpdir} from 'node:os'
import {writeFileSync} from 'node:fs'
import {releaseNotesMarkdown} from './release-notes.mjs'
import {installerName, writeLatestJson} from './latest-json.mjs'

const REPO = 'itmir913/School-Record-App'

function fail(message) {
  console.error(`\n릴리스를 멈췄습니다: ${message}`)
  process.exit(1)
}

function run(cmd, args, opts = {}) {
  const r = spawnSync(cmd, args, {stdio: 'inherit', shell: true, ...opts})
  if (r.status !== 0) fail(`${cmd} ${args.join(' ')} 가 실패했습니다(종료 코드 ${r.status}).`)
}

function capture(cmd, args) {
  const r = spawnSync(cmd, args, {encoding: 'utf8', shell: true})
  return {ok: r.status === 0, out: (r.stdout ?? '').trim()}
}

if (process.platform !== 'win32') fail('Windows에서만 돌립니다(NSIS 설치 파일을 굽습니다).')

const args = process.argv.slice(2)
const keyAt = args.indexOf('--key')
const keyPath = keyAt === -1 ? null : args[keyAt + 1]
if (!keyPath || keyPath.startsWith('--')) fail('--key <개인키 파일> 이 필요합니다.')
if (!existsSync(keyPath)) fail(`개인키 파일이 없습니다: ${keyPath}`)
const prerelease = args.includes('--prerelease')

const version = JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).version

// ── 올리기 전에 확인할 것 ───────────────────────────────
if (!capture('gh', ['--version']).ok) fail('gh(GitHub CLI)가 없습니다.')
if (capture('git', ['status', '--porcelain', '--untracked-files=no']).out) {
  fail('커밋하지 않은 변경이 있습니다. 올린 파일과 태그의 커밋이 어긋나지 않게 먼저 커밋해 주세요.')
}
// 릴리스 본문은 앱의 릴리즈 노트에서 만든다(워크플로와 같다). 노트가 없으면 굽기 전에 멈춘다.
const notesFile = join(tmpdir(), 'school-record-app-release-notes-' + version + '.md')
try {
  writeFileSync(notesFile, await releaseNotesMarkdown(version, {macos: false}))
} catch (e) {
  fail(e.message)
}
const sha = capture('git', ['rev-parse', 'HEAD']).out
// gh는 태그를 원격 저장소의 커밋에 만든다. 지금 커밋이 원격에 없으면 태그를 못 만든다.
if (!capture('git', ['branch', '-r', '--contains', sha]).out) {
  fail(`지금 커밋(${sha.slice(0, 7)})이 원격에 없습니다. 먼저 push해 주세요.`)
}
if (capture('gh', ['release', 'view', version, '--repo', REPO]).ok) {
  fail(`릴리스 ${version}이 이미 있습니다. tauri.conf.json의 버전을 올리거나 기존 릴리스를 정리해 주세요.`)
}

// ── 굽기 ───────────────────────────────────────────────
run('node', ['scripts/build.mjs', '--key', `"${keyPath}"`, '--bundles', 'nsis'])
run('node', ['scripts/build.mjs', '--no-bundle'])

// ── 올릴 파일 모으기 ────────────────────────────────────
const nsisDir = 'src-tauri/target/release/bundle/nsis'
const built = readdirSync(nsisDir).find(f => f.endsWith('.exe') && f.includes(version))
if (!built || !existsSync(join(nsisDir, `${built}.sig`))) fail(`${nsisDir}에서 ${version} 설치 파일과 .sig를 찾지 못했습니다.`)

const out = join('src-tauri/target/release-upload', version)
rmSync(out, {recursive: true, force: true})
mkdirSync(out, {recursive: true})

const setup = installerName(version)
copyFileSync(join(nsisDir, built), join(out, setup))
copyFileSync(join(nsisDir, `${built}.sig`), join(out, `${setup}.sig`))
const portable = `school-record-app-${version}-windows-x64-portable.exe`
copyFileSync('src-tauri/target/release/school-record-app.exe', join(out, portable))

// 서명하지 않은 Windows 실행 파일을 그대로 올리면 내려받는 쪽에 보안 경고가 뜬다 — 워크플로와 같이 압축본을 둔다.
for (const exe of [setup, portable]) {
  run('powershell', ['-NoProfile', '-Command',
    `Compress-Archive -Force -Path '${join(out, exe)}' -DestinationPath '${join(out, exe.replace(/\.exe$/, '.zip'))}'`])
}
// 포터블은 압축본만 올린다(워크플로와 같다). 설치 파일은 업데이터가 받으므로 압축하지 않은 것도 올린다.
rmSync(join(out, portable))

try {
  writeLatestJson(version, REPO, out, {macos: false})
} catch (e) {
  fail(e.message)
}

// ── 올리기 ─────────────────────────────────────────────
const files = readdirSync(out).map(f => `"${join(out, f)}"`)
run('gh', ['release', 'create', version, '--repo', REPO, '--target', sha, '--title', version,
  '--notes-file', '"' + notesFile + '"',
  prerelease ? '--prerelease' : '--draft', ...files])

console.log(`\n릴리스 ${version}을 ${prerelease ? '공개 프리릴리스' : '초안'}로 올렸습니다.`)
if (prerelease) {
  console.log(`업데이터 시험용 주소: https://github.com/${REPO}/releases/download/${version}/latest.json`)
}
