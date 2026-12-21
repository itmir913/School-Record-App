import {describe, expect, it} from 'vitest'
import {readdirSync, readFileSync, statSync} from 'node:fs'
import {dirname, join, relative} from 'node:path'
import {fileURLToPath} from 'node:url'

/**
 * 눈으로만 보이던 UI 결함을 굳힌다.
 *
 * 여기 모은 것은 전부 **실제로 한 번씩 났던 결함**이다. 빌드도 테스트도 통과하고
 * 화면을 직접 열어 그 상태를 만들어야만 보이는 종류라, 고친 뒤 다시 들어오기 쉽다.
 * 그래서 소스를 글자로 훑어 규칙을 지키는지 본다 — 렌더링 테스트로는 "라이트 테마에서
 * 색이 같아 안 보인다" 같은 것을 잡지 못한다.
 *
 * 규칙을 바꾸기로 했다면 이 파일을 함께 고쳐라. 통과시키려고 예외만 늘리지 말 것.
 */

const SRC = dirname(fileURLToPath(import.meta.url))

function walk(dir, out = []) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name)
    if (statSync(p).isDirectory()) walk(p, out)
    else out.push(p)
  }
  return out
}

const vueFiles = walk(SRC).filter((p) => p.endsWith('.vue'))
const styleCss = readFileSync(join(SRC, 'style.css'), 'utf8')
const rel = (p) => relative(SRC, p).replace(/\\/g, '/')

describe('알림 띠 여백', () => {
  /**
   * `.msg-error`는 바깥 여백을 갖지 않는다(부모가 gap을 가진 곳에서 두 번 더해진다).
   * 그래서 쓰는 쪽이 여백을 주는데, `mt-`만 주면 **바로 아래 요소에 띠가 붙는다.**
   * 내보내기 Step 2·3과 체크리스트 Step 3이 그랬다.
   */
  it('mt-만 주고 아래 여백이 없는 msg-error가 없다', () => {
    const offenders = []
    for (const file of vueFiles) {
      const text = readFileSync(file, 'utf8')
      for (const m of text.matchAll(/class="([^"]*\bmsg-error\b[^"]*)"/g)) {
        const cls = m[1]
        const hasTop = /\bmt-\d/.test(cls)
        const hasBottom = /\b(mb-\d|my-\d)/.test(cls)
        if (hasTop && !hasBottom) offenders.push(`${rel(file)}: ${cls}`)
      }
    }
    expect(offenders, 'mt-만 있으면 아래가 붙는다. my-로 바꾸거나 mb-를 더하라').toEqual([])
  })
})

describe('라이트 테마에서 보이지 않던 색', () => {
  /** 라이트에서 --c-raised와 --c-surface가 모두 #ffffff다. hover로 쓰면 변화가 없다. */
  it('hover 배경으로 bg-raised를 쓰지 않는다', () => {
    const offenders = vueFiles.filter((p) => /hover:bg-raised/.test(readFileSync(p, 'utf8')))
    expect(offenders.map(rel), '유리 위에서도 보이는 --c-glass-hover를 쓸 것').toEqual([])
  })

  /** 쉼이 흰색 82%인데 hover가 #ffffff면 합성 결과가 253 → 255, 대비 1.01이다. */
  it('라이트의 --c-ctl-bg-hover가 순백이 아니다', () => {
    const light = styleCss.slice(styleCss.indexOf('[data-theme="light"]'))
    const m = light.match(/--c-ctl-bg-hover:\s*([^;]+);/)
    expect(m, '라이트 테마에 --c-ctl-bg-hover가 있어야 한다').not.toBeNull()
    expect(m[1].trim().toLowerCase()).not.toMatch(/^#fff(fff)?$/)
  })

  /** 다크 바탕(#0f1115) 위에 검정을 덮으면 변이 바탕보다 어두워져 잘려 보인다. */
  it('다크의 --c-ctl-border-low가 검정 계열이 아니다', () => {
    const dark = styleCss.slice(0, styleCss.indexOf('[data-theme="light"]'))
    const m = dark.match(/--c-ctl-border-low:\s*([^;]+);/)
    expect(m, '다크(:root)에 --c-ctl-border-low가 있어야 한다').not.toBeNull()
    expect(m[1]).not.toMatch(/rgb\(\s*0\s+0\s+0|#000/)
  })
})

describe('모달', () => {
  /**
   * 넷이 같은 마크업을 손으로 들고 있던 때 높이 상한이 80·85·88·95vh로 갈렸다.
   * BaseModal 하나만 오버레이·상자를 그린다.
   */
  it('BaseModal 말고는 modal-overlay/modal-container를 직접 그리지 않는다', () => {
    const offenders = []
    for (const file of vueFiles) {
      if (rel(file) === 'components/BaseModal.vue') continue
      const text = readFileSync(file, 'utf8')
      // 주석에 적힌 언급은 센다고 의미가 없으므로 class 속성 안에 있는 것만 본다.
      if (/class="[^"]*\bmodal-(overlay|container)\b/.test(text)) offenders.push(rel(file))
    }
    expect(offenders, 'BaseModal을 쓰고, 모자란 것은 프로프·슬롯으로 더하라').toEqual([])
  })

  /**
   * 모달 **상자**의 높이 상한은 .modal-container 한 곳에서만 정한다. 모달 안의 스크롤
   * 영역(릴리스 노트 목록 등)이 자기 높이를 갖는 것은 별개라 여기서 보지 않는다 —
   * BaseModal에 넘기는 max-height 프로프와 상자에 직접 붙인 max-h-[...vh]만 본다.
   */
  it('모달 상자에 개별 높이 상한을 주지 않는다', () => {
    const offenders = []
    for (const file of vueFiles) {
      const text = readFileSync(file, 'utf8')
      if (/max-height="[^"]*vh[^"]*"/.test(text)) offenders.push(`${rel(file)} (BaseModal max-height)`)
      if (/class="[^"]*\bmodal-container\b[^"]*max-h-\[/.test(text)) offenders.push(`${rel(file)} (modal-container)`)
    }
    expect(offenders, 'style.css의 .modal-container 상한을 쓸 것').toEqual([])
  })
})

describe('화면 머리', () => {
  /**
   * 설명이 한 줄인 화면과 두 줄인 화면의 위아래 여백은 같아야 한다. 두 줄치를 예약하면
   * (머리나 글 영역에 큰 하한을 걸면) 남는 높이가 전부 아래로 몰려 아래만 떠 보인다.
   */
  it('page-hdr 글 영역에 하한을 걸지 않는다', () => {
    expect(styleCss).not.toMatch(/\.page-hdr\s*>\s*:first-child\s*\{[^}]*min-height/)
  })

  it('page-hdr 하한이 한 줄짜리 자연 높이(6.5rem)다', () => {
    const block = styleCss.slice(styleCss.indexOf('.page-hdr {'))
    expect(block).toMatch(/min-height:\s*6\.5rem/)
  })
})

describe('Esc 키', () => {
  /**
   * preventDefault 없이 Esc를 처리하면 macOS가 창의 전체화면까지 끝낸다.
   * 팝업을 닫을 때마다 전체화면이 꺼졌다. Windows에서는 재현되지 않아 눈으로 잡을 수 없다.
   */
  it('템플릿의 Esc 처리는 keydown이고 .prevent가 붙는다', () => {
    const offenders = []
    for (const file of vueFiles) {
      const text = readFileSync(file, 'utf8')
      for (const m of text.matchAll(/(?:@|v-on:)(key\w+)((?:\.[\w-]+)+)/g)) {
        const mods = m[2].split('.')
        if (!mods.includes('esc') && !mods.includes('escape')) continue
        if (m[1] !== 'keydown' || !mods.includes('prevent')) offenders.push(`${rel(file)}: ${m[0]}`)
      }
    }
    expect(offenders, '@keydown.esc.prevent로 쓸 것').toEqual([])
  })

  it('스크립트에서 Esc를 직접 판정하지 않는다', () => {
    const offenders = walk(SRC)
      .filter((p) => /\.(vue|js|ts)$/.test(p) && !/\.test\.(js|ts)$/.test(p))
      .filter((p) => rel(p) !== 'composables/useEscapeKey.js')
      .filter((p) => /(['"`])Esc(ape)?\1|\b(keyCode|which)\s*={2,3}\s*27\b/.test(readFileSync(p, 'utf8')))
    expect(offenders.map(rel), 'composables/useEscapeKey.js의 takeEscape나 useEscapeKey를 쓸 것').toEqual([])
  })
})
