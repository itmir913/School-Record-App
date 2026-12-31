// 실제 앱(맥 WKWebView + 실제 Rust)을 자동으로 재는 도우미. 방법은 docs/plans/webdriver-measure.md.
//
//   node scripts/webdriver.mjs <시나리오.mjs>
//
// 시나리오는 `export default async (app) => {…}` 하나다. `app`이 주는 것:
//   app.js(본문, ...인자)   화면에서 실행. 본문은 async 함수 몸통이고 `args[0]`처럼 인자를 읽는다.
//   app.wait(식, 이름)      식이 참이 될 때까지 기다린다.
//   app.click(글자)         그 글자가 든, 눌 수 있는 단추를 누른다.
//   app.size(너비, 높이)    창 크기를 바꾼다.
//   app.reload()            새로 고치고 숨은 창 우회를 다시 넣는다.
//   app.dir                 이번 실행의 임시 폴더. **시험 파일은 여기에만 만든다.**
//
// 이 도우미는 npm 진입점이 아니다(CLAUDE.md의 명령은 넷).
import {spawn, execFileSync} from 'node:child_process'
import {mkdtempSync, rmSync} from 'node:fs'
import {tmpdir} from 'node:os'
import {join, resolve} from 'node:path'
import {pathToFileURL} from 'node:url'

const PORT = Number(process.env.TAURI_WEBDRIVER_PORT ?? 4445)
const DEV_PORT = 1420
const BASE = `http://127.0.0.1:${PORT}`

const sleep = (ms) => new Promise((done) => setTimeout(done, ms))

/** 그 포트를 듣는 PID. 없으면 빈 배열. */
function listeners(port) {
  try {
    return execFileSync('lsof', ['-nP', '-t', `-iTCP:${port}`, '-sTCP:LISTEN'], {encoding: 'utf8'})
      .split('\n').filter(Boolean).map(Number)
  } catch (e) {
    if (e.status === 1) return [] // 듣는 것이 없으면 lsof는 1로 끝난다.
    throw e
  }
}

const groupOf = (pid) => Number(execFileSync('ps', ['-o', 'pgid=', '-p', String(pid)], {encoding: 'utf8'}))

async function request(method, path, body) {
  const res = await fetch(BASE + path, {
    method,
    headers: {'Content-Type': 'application/json'},
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(120_000),
  })
  const {value} = await res.json()
  if (!res.ok) throw new Error(`${method} ${path}: ${JSON.stringify(value).slice(0, 500)}`)
  return value
}

// 창이 가려지면 requestAnimationFrame이 멈춰 화면 전환이 끝나지 않는다. 그래서 전환 모습과
// rAF 타이밍은 이 도우미로 검증할 수 없다.
const HIDDEN_WINDOW_FIX = `
window.requestAnimationFrame = (f) => setTimeout(() => f(performance.now()), 16)
const style = document.createElement('style')
style.textContent = '*{transition:none!important;animation:none!important}'
document.head.append(style)`

function client(session, dir) {
  const run = async (body, args) => {
    const script = `const done = arguments[arguments.length - 1]
      const args = Array.from(arguments).slice(0, -1)
      ;(async () => {${body}})().then((v) => done({v}), (e) => done({error: String(e)}))`
    const result = await request('POST', `/session/${session}/execute/async`, {script, args})
    if (result.error !== undefined) throw new Error(`화면 스크립트 실패: ${result.error}`)
    return result.v
  }
  const app = {
    dir,
    js: (body, ...args) => run(body, args),
    async wait(expression, label = expression, seconds = 30) {
      const end = Date.now() + seconds * 1000
      while (Date.now() < end) {
        if (await app.js(`return !!(${expression})`)) return
        await sleep(200)
      }
      throw new Error(`시간 초과: ${label}`)
    },
    async click(text) {
      const find = `[...document.querySelectorAll('button')].find((b) =>
        b.textContent.trim().includes(${JSON.stringify(text)}) && !b.disabled && b.offsetParent)`
      await app.wait(find, `단추 ${text}`)
      await app.js(`${find}.click()`)
      await sleep(400)
    },
    size: (width, height) => request('POST', `/session/${session}/window/rect`, {width, height}),
    async reload() {
      await app.js('setTimeout(() => location.reload(), 0)')
      await sleep(2000)
      await app.js(HIDDEN_WINDOW_FIX)
    },
  }
  return app
}

async function main(scenarioPath) {
  if (process.platform !== 'darwin') throw new Error('맥에서만 확인한 도우미입니다.')
  const scenario = (await import(pathToFileURL(resolve(scenarioPath)))).default
  // 남의 앱이나 남의 화면(다른 작업 폴더의 vite)을 재지 않게, 비어 있지 않으면 시작하지 않는다.
  for (const port of [PORT, DEV_PORT]) {
    if (listeners(port).length) throw new Error(`포트 ${port}을 이미 누가 듣고 있습니다. 먼저 끝내세요.`)
  }

  const dir = mkdtempSync(join(tmpdir(), 'sra-webdriver-'))
  // 새 프로세스 그룹으로 띄워, 끝낼 때 tauri·vite·앱을 함께 끝낸다.
  const child = spawn('npm', ['run', 'dev', '--', '--features', 'webdriver'], {
    detached: true,
    stdio: ['ignore', 'inherit', 'inherit'],
    env: {...process.env, TAURI_WEBDRIVER_PORT: String(PORT), CFFIXED_USER_HOME: dir},
  })
  let exited = false
  child.on('exit', () => { exited = true })

  const stop = () => {
    try {
      process.kill(-child.pid, 'SIGTERM')
    } catch (e) {
      if (e.code !== 'ESRCH') throw e
    }
  }
  for (const signal of ['SIGINT', 'SIGTERM']) process.on(signal, () => { stop(); process.exit(130) })

  try {
    const end = Date.now() + 600_000
    while (!listeners(PORT).length) {
      if (exited) throw new Error('앱을 띄우지 못했습니다. 위 로그를 보세요.')
      if (Date.now() > end) throw new Error('WebDriver 서버가 열리지 않았습니다.')
      await sleep(1000)
    }
    for (const port of [PORT, DEV_PORT]) {
      if (listeners(port).some((pid) => groupOf(pid) !== child.pid)) {
        throw new Error(`포트 ${port}을 듣는 것이 이번에 띄운 프로세스가 아닙니다.`)
      }
    }
    const {sessionId} = await request('POST', '/session', {capabilities: {}})
    const app = client(sessionId, dir)
    await app.wait("document.readyState === 'complete' && document.querySelector('#app')?.__vue_app__", '앱 화면')
    await app.js(HIDDEN_WINDOW_FIX)
    await scenario(app)
  } finally {
    stop()
    for (let i = 0; i < 50 && (listeners(PORT).length || listeners(DEV_PORT).length); i++) await sleep(200)
    for (const port of [PORT, DEV_PORT]) {
      if (listeners(port).length) console.error(`경고: 포트 ${port}이 아직 열려 있습니다.`)
    }
    rmSync(dir, {recursive: true, force: true, maxRetries: 5})
  }
}

if (!process.argv[2]) {
  console.error('사용법: node scripts/webdriver.mjs <시나리오.mjs>')
  process.exit(2)
}
main(process.argv[2]).then(() => process.exit(0), (e) => {
  console.error(e.message)
  process.exit(1)
})
