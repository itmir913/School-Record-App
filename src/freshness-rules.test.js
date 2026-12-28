/**
 * 화면·명령을 더할 때 무효화를 빠뜨리지 않게 하는 규칙(#133). 실패하면 규칙에 맞추고, 검사를 고치지 말 것.
 */
import {describe, expect, it, vi} from 'vitest'
import {readdirSync, readFileSync} from 'node:fs'
import {join} from 'node:path'

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), Channel: class {}}))

const {COMMANDS} = await import('./stores/ipc.js')
const {KEEP_ALIVE, SCREEN_STATE, STORE_RESET_ON_UNMOUNT} = await import('./views/keepAlive.js')

const read = p => readFileSync(p, 'utf8')
const sources = readdirSync('src', {recursive: true})
    .map(p => join('src', p).replaceAll('\\', '/'))
    .filter(p => /\.(js|ts|vue)$/.test(p) && !/\.test\.(js|ts)$/.test(p))

// ── 1. Rust 호출은 ipc.js만 ───────────────────────────────
const usesCore = source => /['"]@tauri-apps\/api\/core['"]/.test(source)

// ── 2. 명령 분류 ─────────────────────────────────────────
function handlerNames(rust) {
  const list = rust.match(/generate_handler!\[([\s\S]*?)\]/)[1]
  return list.replace(/\/\/.*$/gm, '').split(',').map(s => s.trim().split('::').pop()).filter(Boolean)
}

// ── 3. KeepAlive 화면 상태 ───────────────────────────────
function topLevelRefs(source) {
  return [...source.matchAll(/^const (\w+)\s*=\s*(?:ref|shallowRef)\((.*)$/gm)].map(([, name, init]) => ({name, init}))
}

function stateProblems(source, table) {
  const problems = []
  const refs = topLevelRefs(source)
  for (const {name, init} of refs) {
    const entry = table[name]
    if (!entry) { problems.push(`${name}: 분류 없음`); continue }
    const [kind, why] = Array.isArray(entry) ? entry : [entry]
    if (!['selection', 'result', 'ui'].includes(kind)) problems.push(`${name}: 알 수 없는 분류`)
    if (kind === 'selection' && !source.includes(`useLiveSelection(${name}`)) problems.push(`${name}: useLiveSelection 없음`)
    if (kind === 'result' && !why) problems.push(`${name}: 새로 고치는 방식을 적을 것`)
    if (kind === 'ui' && !why && /^(null|\[\])\)/.test(init)) problems.push(`${name}: ref(null)·ref([])는 사유를 적을 것`)
  }
  for (const name of Object.keys(table)) {
    if (!refs.some(r => r.name === name)) problems.push(`${name}: 선언만 있고 화면에 없음`)
  }
  return problems
}

// ── 4. 진행 중 잠금 ──────────────────────────────────────
// 저장·적용이 없는 모달만 넣는다.
const NO_BUSY = {
  'ActivityRecordModal.vue': '읽기만 한다',
  'ReleaseNotesModal.vue': '읽기만 한다',
  'StudentOverviewModal.vue': '읽기만 한다',
  'SynonymLocationModal.vue': '읽기만 한다',
  'UpdateModal.vue': '시작 화면 전용이라 잃을 입력이 없고, 막으면 창 단추까지 덮는다',
  'UpdateStatusPanel.vue': '설치 전 확인창. 설치 중 잠금은 작업 화면이 한다',
}

function missingBusy(source) {
  return [...source.matchAll(/<(WizardLayout|BaseModal)\b((?:[^>"']|"[^"]*"|'[^']*')*)>/g)]
      .filter(([, , attrs]) => !/(^|\s):busy=/.test(attrs))
      .map(([, tag]) => tag)
}

describe('무효화 규칙(#133)', () => {
  it('@tauri-apps/api/core는 stores/ipc.js만 쓴다', () => {
    expect(sources.filter(p => p !== 'src/stores/ipc.js' && usesCore(read(p)))).toEqual([])
    for (const bad of ["import {invoke} from '@tauri-apps/api/core'", "import * as core from '@tauri-apps/api/core'",
      "const m = await import('@tauri-apps/api/core')"]) expect(usesCore(bad)).toBe(true)
  })

  it('Rust 명령 목록과 COMMANDS가 일치한다', () => {
    expect(handlerNames(read('src-tauri/src/main.rs')).sort()).toEqual(Object.keys(COMMANDS).sort())
    expect(handlerNames('generate_handler![a, // 설명\n commands::b,\n ]')).toEqual(['a', 'b'])
  })

  it('KeepAlive 화면의 모든 ref가 분류돼 있다', () => {
    for (const name of KEEP_ALIVE) {
      const source = read(`src/sections/${name}.vue`)
      expect({name, problems: stateProblems(source, SCREEN_STATE[name] ?? {})}).toEqual({name, problems: []})
      expect(source, name).toMatch(/onActivated\(/)
      for (const [, body] of source.matchAll(/onBeforeUnmount\(\(\) => (\w+\.reset\(\))/g)) {
        expect(STORE_RESET_ON_UNMOUNT[name], name).toBe(body)
      }
    }
    expect(stateProblems('const a = ref([])\nconst b = ref(1)\n', {b: 'selection', c: 'ui'}))
        .toEqual(['a: 분류 없음', 'b: useLiveSelection 없음', 'c: 선언만 있고 화면에 없음'])
    expect(stateProblems('const a = ref(null)\n', {a: 'ui'})).toEqual(['a: ref(null)·ref([])는 사유를 적을 것'])
  })

  it('WizardLayout·BaseModal은 :busy를 넘기거나 예외 목록에 있다', () => {
    for (const p of sources.filter(p => p.endsWith('.vue') && !p.endsWith('/BaseModal.vue'))) {
      const file = p.split('/').pop()
      const missing = missingBusy(read(p))
      // 예외 파일은 실제로 :busy가 없는 사용처가 있어야 한다(목록이 낡지 않게).
      if (NO_BUSY[file]) expect(missing.length, file).toBeGreaterThan(0)
      else expect({file, missing}).toEqual({file, missing: []})
    }
    expect(missingBusy('<BaseModal title="a>b" @close="x()">')).toEqual(['BaseModal'])
    expect(missingBusy('<BaseModal :busy="x">')).toEqual([])
  })
})
