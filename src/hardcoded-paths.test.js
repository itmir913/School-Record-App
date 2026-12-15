import {describe, expect, it} from 'vitest'
import {existsSync, readdirSync, readFileSync, statSync} from 'node:fs'
import {dirname, join, relative} from 'node:path'
import {fileURLToPath} from 'node:url'

/**
 * 앱에 하드코딩된 폴더 경로가 없어야 한다(#120).
 *
 * 이 앱은 Windows와 macOS에 배포된다. `%TEMP%`나 `C:\...`를 적으면 다른 쪽에서는
 * 없는 폴더가 되는데, 개발한 운영체제에서는 잘 돌아 테스트로 드러나지 않는다.
 * 그래서 소스를 글자로 훑는다.
 *
 * 폴더가 필요하면 Tauri에 묻는다: Rust는 `app.path().temp_dir()` 등(`tauri::Manager`).
 * 빌드 스크립트(Node)는 `os.tmpdir()`을 쓴다.
 *
 * 테스트 코드와 한 줄 전체가 주석인 줄은 보지 않는다(예시 경로를 적는 자리다).
 */

const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const rel = (p) => relative(ROOT, p).replace(/\\/g, '/')

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

const WIN_VARS = 'TEMP|TMP|APPDATA|LOCALAPPDATA|USERPROFILE|HOMEPATH|HOMEDRIVE|PROGRAMFILES|PROGRAMDATA|PUBLIC|SYSTEMROOT|WINDIR'
const ENV_VARS = `${WIN_VARS}|TMPDIR|HOME`

const RULES = [
  ['드라이브 경로', /(?<![A-Za-z])[A-Za-z]:(?:\\|\/(?!\/))/],
  ['Windows 폴더 변수', new RegExp(`%(?:${WIN_VARS})%`, 'i')],
  ['유닉스 절대 경로', /["'`]\/(?:(?:tmp|var|private|usr|etc|opt|Library|Applications|Volumes)(?=[/"'`])|(?:Users|home)\/)/],
  ['홈 폴더 줄임(~)', /["'`]~[/\\]/],
  ['운영체제 고유 폴더 이름', /["'`/\\]AppData["'`/\\]|Program Files|Library\/(?:Application Support|Caches|Preferences|Logs)/],
  ['폴더 환경변수 직접 읽기', new RegExp(`(?:var|var_os)\\(\\s*"(?:${ENV_VARS})"|process\\.env(?:\\.|\\[["'])(?:${ENV_VARS})\\b`, 'i')],
]
/** 앱의 Rust 코드는 std가 아니라 Tauri에 묻는다. */
const RUST_RULES = [
  ...RULES,
  ['std의 폴더 함수(app.path()를 쓸 것)', /\benv::(?:temp_dir|home_dir)\b/],
]

/** 한 줄 전체가 주석인가. Rust 역참조(`*x = …`)와 섞이지 않게 `*` 뒤의 빈칸까지 본다. */
const isCommentLine = (line) => /^\s*(?:\/\/|\*(?:\s|\/|$)|\/\*(?!.*\*\/\s*\S)|<!--(?!.*-->\s*\S))/.test(line)

function findPaths(text, rules) {
  const hits = []
  text.split(/\r?\n/).forEach((line, i) => {
    if (isCommentLine(line)) return
    for (const [name, re] of rules) {
      if (re.test(line)) hits.push(`${i + 1}: [${name}] ${line.trim()}`)
    }
  })
  return hits
}

const rustFiles = walk(join(ROOT, 'src-tauri/src'))
  .filter((p) => p.endsWith('.rs') && !rel(p).startsWith('src-tauri/src/tests/'))
const otherFiles = [
  ...walk(join(ROOT, 'src')).filter((p) => /\.(?:js|ts|vue)$/.test(p) && !/\.test\.(?:js|ts)$/.test(p)),
  ...walk(join(ROOT, 'scripts')).filter((p) => p.endsWith('.mjs')),
  ...readdirSync(join(ROOT, 'src-tauri'))
    .filter((n) => n === 'build.rs' || /^tauri.*\.conf\.json$/.test(n))
    .map((n) => join(ROOT, 'src-tauri', n)),
]

describe('하드코딩된 폴더 경로', () => {
  it('앱 코드에 없다', () => {
    const scan = (files, rules) =>
      files.flatMap((p) => findPaths(readFileSync(p, 'utf8'), rules).map((h) => `${rel(p)}:${h}`))
    expect(
      [...scan(rustFiles, RUST_RULES), ...scan(otherFiles, RULES)],
      '운영체제마다 다른 경로다. Tauri의 app.path()로 얻을 것',
    ).toEqual([])
  })

  /** 폴더 구조가 바뀌어 아무것도 훑지 않은 채 통과하는 일을 막는다. */
  it('훑는 대상이 비어 있지 않다', () => {
    expect(existsSync(join(ROOT, 'src-tauri/src/lib.rs'))).toBe(true)
    expect(rustFiles.map(rel)).toContain('src-tauri/src/commands/update.rs')
    expect(otherFiles.map(rel)).toEqual(expect.arrayContaining([
      'src/main.js', 'scripts/release.mjs', 'src-tauri/tauri.conf.json',
    ]))
  })

  it.each([
    String.raw`let p = "C:\\Temp\\a";`,
    String.raw`let p = r"D:\data";`,
    `const p = 'C:/Users/a'`,
    `let p = "%TEMP%";`,
    `const p = '%LocalAppData%/x'`,
    `let p = Path::new("/tmp");`,
    `let p = "/Applications/App.app";`,
    `const p = '/Users/teacher/a.db'`,
    `const p = '~/Documents'`,
    `home.join("AppData")`,
    `home.join("Library/Caches")`,
    `std::env::var("TEMP")`,
    `std::env::var_os("HOME")`,
    `process.env.TMPDIR`,
    `process.env['APPDATA']`,
    `let d = std::env::temp_dir();`,
    `*slot = "C:/a";`,
  ])('잡는다: %s', (line) => {
    expect(findPaths(line, RUST_RULES)).not.toEqual([])
  })

  it.each([
    `let d = app.path().temp_dir()?;`,
    `const u = 'https://github.com/a/b'`,
    `Local::now().format("%y%m%d-%H%M%S")`,
    `router.push('/home')`,
    `import x from '../stores/area'`,
    String.raw`// 예: C:\Users\a`,
    `std::env::var("SRA_UPDATER_ENDPOINT")`,
  ])('잡지 않는다: %s', (line) => {
    expect(findPaths(line, RUST_RULES)).toEqual([])
  })
})
