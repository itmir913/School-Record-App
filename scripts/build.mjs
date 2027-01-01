// `npm run build` — tauri build에 업데이터 서명 키를 넘기는 얇은 껍데기(#80).
//
//   npm run build -- --key <개인키 파일> [tauri build 옵션…]
//
// - `--key`를 주면 그 파일의 내용을 TAURI_SIGNING_PRIVATE_KEY로 넘긴다. 키는 비밀번호 없이
//   만들었다(소유자 결정).
// - `--key`가 없으면 환경변수 TAURI_SIGNING_PRIVATE_KEY를 그대로 쓴다. GitHub 워크플로는
//   시크릿을 이 환경변수로 넣는다(build.yml).
// - 둘 다 없으면 Windows·macOS 번들 빌드는 서명 파일(.sig)을 못 만들어 tauri가 실패한다
//   (tauri.windows.conf.json·tauri.macos.conf.json의 createUpdaterArtifacts). 그 전에 여기서 할 일을 알려 주고 멈춘다.
//   `--no-bundle`(포터블)은 서명이 필요 없어 그대로 통과한다.
//
// 나머지 인자는 손대지 않고 tauri build에 넘긴다.
import {spawnSync} from 'node:child_process'
import {readFileSync} from 'node:fs'

const args = process.argv.slice(2)
const env = {...process.env}

const keyAt = args.indexOf('--key')
if (keyAt !== -1) {
  const keyPath = args[keyAt + 1]
  if (!keyPath || keyPath.startsWith('--')) {
    console.error('--key 다음에 개인키 파일 경로를 주세요. 예: npm run build -- --key .keys\\updater.key')
    process.exit(2)
  }
  try {
    env.TAURI_SIGNING_PRIVATE_KEY = readFileSync(keyPath, 'utf8').trim()
  } catch (e) {
    console.error(`개인키 파일을 읽지 못했습니다: ${keyPath}\n${e.message}`)
    process.exit(2)
  }
  args.splice(keyAt, 2)
}

// 키는 비밀번호 없이 만들었다. 비밀번호 환경변수가 **아예 없으면** tauri가 입력을 기다리며
// 멈추므로(빈 비밀번호와 "없음"을 가른다) 빈 값을 넣어 둔다. 이미 넣었으면 그 값을 쓴다.
if (env.TAURI_SIGNING_PRIVATE_KEY && env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD === undefined) {
  env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD = ''
}

const bundles = !args.includes('--no-bundle')
if ((process.platform === 'win32' || process.platform === 'darwin') && bundles && !env.TAURI_SIGNING_PRIVATE_KEY) {
  console.error(
    '업데이터 서명 키가 없습니다. 설치 파일은 서명해야 만들 수 있습니다.\n' +
    '  npm run build -- --key <개인키 파일>\n' +
    '서명 없이 실행 파일만 필요하면: npm run build -- --no-bundle',
  )
  process.exit(2)
}

// shell: true — Windows에서 npx는 .cmd라 셸 없이 띄울 수 없다. 인자에 공백이 있으면 따옴표로 감싼다.
const quoted = args.map(a => (/\s/.test(a) ? `"${a}"` : a))
const run = spawnSync('npx', ['tauri', 'build', ...quoted], {stdio: 'inherit', env, shell: true})
if (run.status !== 0) process.exit(run.status ?? 1)

// 앱은 exe에 박힌 묶음 표시로 설치형인지 가린다(commands/update.rs). NSIS 묶기가 도중에 실패하면
// 표시가 박힌 exe가 target에 남아 포터블로 나갈 수 있으므로, 포터블의 표시가 초깃값인지 본다.
const otherOutput = args.some(a => /^(--target|-t|--debug|-d)(=|$)/.test(a))
if (process.platform === 'win32' && !bundles && !otherOutput) {
  const exe = 'src-tauri/target/release/school-record-app.exe'
  if (!readFileSync(exe).includes('__TAURI_BUNDLE_TYPE_VAR_UNK')) {
    console.error(
      `포터블 실행 파일에 설치형 표시가 남아 있습니다: ${exe}\n` +
      '이 파일과 src-tauri/target/release/deps/school_record_app.exe를 지우고 다시 빌드해 주세요.',
    )
    process.exit(1)
  }
}
