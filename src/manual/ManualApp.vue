<script setup>
// 사용 설명서(#57): 왼쪽 위키형 목차 + 한 장 = 한 페이지. 인쇄하면 표지·목차·전 장을 A4로 이어 찍는다.
// 이 창은 DB를 읽지 않는 정적 문서라 스토어·invoke가 없다.
import {computed, nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {ChevronLeft, ChevronRight, Menu, Moon, Printer, Search, Sun} from '@lucide/vue'
import {CHAPTERS, PARTS} from './toc.js'
import tauriConf from '../../src-tauri/tauri.conf.json'

const VERSION = tauriConf.version
const THEME_STORAGE_KEY = 'school-record-app:theme_mode' // configStore·theme-boot.js와 같은 키

const cur = ref(0)
const activeSec = ref(1)
const tocOpen = ref(true)
const query = ref('')
const pageWrap = ref(null)
const dark = ref(document.documentElement.dataset.theme !== 'light')

const chapter = computed(() => CHAPTERS[cur.value])
const prev = computed(() => CHAPTERS[cur.value - 1])
const next = computed(() => CHAPTERS[cur.value + 1])

// 찾기: 본문에 그 낱말이 든 장만 목차에 남긴다. 대소문자는 가리지 않는다.
const q = computed(() => query.value.trim().toLowerCase())
const visibleParts = computed(() => PARTS.map((p) => ({
  part: p.part,
  chs: CHAPTERS.filter((c) => c.part === p.part && (!q.value || c.text.toLowerCase().includes(q.value) || c.t.toLowerCase().includes(q.value))),
})).filter((p) => p.chs.length))

function go(i, sec = 0) {
  cur.value = i
  activeSec.value = 1
  nextTick(() => {
    const el = sec ? pageWrap.value?.querySelector(`#s${sec}`) : null
    if (el) el.scrollIntoView({block: 'start'})
    else if (pageWrap.value) pageWrap.value.scrollTop = 0
  })
}

// 스크롤 위치에 맞춰 목차의 현재 절을 표시한다: 위쪽 1/4선을 지난 마지막 h2.
function onScroll() {
  const wrap = pageWrap.value
  if (!wrap) return
  const line = wrap.getBoundingClientRect().top + wrap.clientHeight / 4
  let on = 1
  wrap.querySelectorAll('h2[id]').forEach((h, k) => { if (h.getBoundingClientRect().top <= line) on = k + 1 })
  activeSec.value = on
}

// 인쇄 전용 영역은 늘 DOM에 있어 Ctrl+P로 인쇄해도 전체가 나온다.
function printAll() {
  window.print()
}

function toggleTheme() {
  dark.value = !dark.value
}
watch(dark, (d) => {
  if (d) delete document.documentElement.dataset.theme
  else document.documentElement.dataset.theme = 'light'
})
// 앱 창에서 테마를 바꾸면 설명서도 따라간다(같은 출처라 storage 이벤트가 온다).
function onStorage(e) {
  if (e.key === THEME_STORAGE_KEY && (e.newValue === 'light' || e.newValue === 'dark')) dark.value = e.newValue === 'dark'
}

function onKey(e) {
  if (e.altKey || e.ctrlKey || e.metaKey) return
  if (/^(INPUT|TEXTAREA)$/.test(e.target?.tagName)) return
  if (e.key === 'ArrowLeft' && prev.value) go(cur.value - 1)
  else if (e.key === 'ArrowRight' && next.value) go(cur.value + 1)
}

onMounted(() => {
  window.addEventListener('storage', onStorage)
  window.addEventListener('keydown', onKey)
})
onBeforeUnmount(() => {
  window.removeEventListener('storage', onStorage)
  window.removeEventListener('keydown', onKey)
})
</script>

<template>
  <div class="mm">
    <header class="mm-top">
      <button type="button" class="titlebar-ic" :title="tocOpen ? '목차 접기' : '목차 펼치기'" :aria-label="tocOpen ? '목차 접기' : '목차 펼치기'" @click="tocOpen = !tocOpen">
        <Menu :size="17" aria-hidden="true"/>
      </button>
      <span class="mm-title">사용 설명서</span>
      <span class="mm-sub">All-in-One 학교생활기록부 에디터 · v{{ VERSION }}</span>
      <label class="mm-search">
        <Search :size="16" class="mm-search-ic" aria-hidden="true"/>
        <input v-model="query" type="search" placeholder="설명서에서 찾기 (예: 바이트, 암호)" aria-label="설명서에서 찾기">
      </label>
      <button type="button" class="titlebar-ic" title="이전 장" aria-label="이전 장" :disabled="!prev" @click="go(cur - 1)">
        <ChevronLeft :size="17" aria-hidden="true"/>
      </button>
      <button type="button" class="titlebar-ic" title="다음 장" aria-label="다음 장" :disabled="!next" @click="go(cur + 1)">
        <ChevronRight :size="17" aria-hidden="true"/>
      </button>
      <button type="button" class="titlebar-ic" :title="dark ? '라이트 모드로 전환' : '다크 모드로 전환'" :aria-label="dark ? '라이트 모드로 전환' : '다크 모드로 전환'" @click="toggleTheme">
        <Sun v-if="dark" :size="17" aria-hidden="true"/>
        <Moon v-else :size="17" aria-hidden="true"/>
      </button>
      <button type="button" class="titlebar-ic" aria-label="전체 인쇄"
              title="전체 인쇄 — 표지·목차·모든 장을 이어 인쇄합니다. 인쇄 창에서 'PDF로 저장'을 선택하면 배포용 PDF가 됩니다."
              @click="printAll">
        <Printer :size="17" aria-hidden="true"/>
      </button>
    </header>

    <div class="mm-main" :class="{'toc-hidden': !tocOpen}">
      <nav class="mm-toc" aria-label="목차">
        <p v-if="!visibleParts.length" class="mm-empty">‘{{ query }}’이(가) 들어간 장이 없습니다.</p>
        <template v-for="p in visibleParts" :key="p.part">
          <div class="mm-part">{{ p.part }}</div>
          <template v-for="c in p.chs" :key="c.file">
            <button type="button" class="mm-ch" :class="{'is-on': c.n - 1 === cur}" @click="go(c.n - 1)">
              <span class="n">{{ c.n }}.</span><span>{{ c.t }}</span>
            </button>
            <div v-if="c.n - 1 === cur" class="mm-secs">
              <a v-for="(s, k) in c.secs" :key="s" class="mm-sec" :class="{'is-on': k + 1 === activeSec}"
                 :href="`#s${k + 1}`" @click.prevent="go(cur, k + 1)">{{ c.n }}.{{ k + 1 }} {{ s }}</a>
            </div>
          </template>
        </template>
      </nav>

      <div ref="pageWrap" class="mm-page-wrap" @scroll.passive="onScroll">
        <article class="mm-page">
          <div class="mm-crumb">{{ chapter.part }} › {{ chapter.n }}. {{ chapter.t }}</div>
          <h1>{{ chapter.n }}. {{ chapter.t }}</h1>
          <div v-html="chapter.body"/>
          <nav class="mm-pager">
            <a v-if="prev" href="#" @click.prevent="go(cur - 1)"><small>‹ 이전 장</small>{{ prev.n }}. {{ prev.t }}</a>
            <span v-else/>
            <a v-if="next" class="next" href="#" @click.prevent="go(cur + 1)"><small>다음 장 ›</small>{{ next.n }}. {{ next.t }}</a>
          </nav>
        </article>
      </div>
    </div>
  </div>

  <!-- 인쇄 전용: 표지 → 목차 → 1장부터 끝까지, 장마다 새 쪽. 화면에는 보이지 않는다. -->
  <div class="mm-print" aria-hidden="true">
    <section class="mm-cover">
      <h1>All-in-One 학교생활기록부 에디터</h1>
      <p>사용 설명서 · v{{ VERSION }}</p>
    </section>
    <section class="mm-ptoc">
      <h1>목차</h1>
      <template v-for="p in PARTS" :key="p.part">
        <div class="p">{{ p.part }}</div>
        <div v-for="c in CHAPTERS.filter((x) => x.part === p.part)" :key="c.file" class="c">
          <span>{{ c.n }}.</span><span>{{ c.t }}</span>
        </div>
      </template>
    </section>
    <section v-for="c in CHAPTERS" :key="c.file">
      <article class="mm-page">
        <h1>{{ c.n }}. {{ c.t }}</h1>
        <div v-html="c.body"/>
      </article>
    </section>
  </div>
</template>
