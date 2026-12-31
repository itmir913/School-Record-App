<script setup>
/**
 * 앱 최상단 띠 — 운영체제 제목 표시줄을 대신한다.
 *
 * [신호등 자리(맥)] [☰ 사이드바] 앱 이름 · 파일 이름 ……… [trailing 슬롯] [테마] [창 단추(Windows)]
 *
 * - 창 단추를 그릴지, 신호등 자리를 비울지는 `useWindowFrame` 한 곳이 판정한다.
 * - 끌기 영역(`data-tauri-drag-region`)은 **빈 자리와 글자에만** 붙인다. 단추에 붙이면
 *   누르는 즉시 창이 끌려 단추가 눌리지 않는다.
 * - 브라우저(미리보기·테스트)에서는 창 단추도 신호등 자리도 그리지 않는다.
 */
import {Menu, Minus, Moon, Square, Sun, X} from '@lucide/vue'
import {ref, watch} from 'vue'
import {useConfigStore} from '../stores/configStore'
import {
  alignTrafficLights,
  closeWindow,
  minimizeWindow,
  onTitleBarDoubleClick,
  toggleMaximizeWindow,
  useWindowFrame,
} from '../composables/useWindowFrame'

const props = defineProps({
  /** 사이드바 개폐 단추. 사이드바가 있는 화면에서만 그린다. */
  showMenu: {type: Boolean, default: false},
  menuExpanded: {type: Boolean, default: true},
  /** 테마 전환. 정본은 파일(DB)이지만 홈에서도 바꿀 수 있다 — 연 파일이 없으면
   *  브라우저 저장소에만 남고, 파일을 열면 그 파일의 값이 덮는다(configStore). */
  showTheme: {type: Boolean, default: false},
  fileName: {type: String, default: ''},
})

const emit = defineEmits(['toggle-menu', 'error'])

const {showsWindowButtons, reservesTrafficLights, frameError} = useWindowFrame()

// 창 조작 실패는 조용히 넘기지 않는다 — Windows에서는 이 단추들이 유일한 창 조작 수단이다.
async function windowAction(fn, what) {
  try {
    await fn()
  } catch (e) {
    emit('error', `${what}하지 못했습니다: ${e}`)
  }
}

watch(frameError, (msg) => { if (msg) emit('error', msg) }, {immediate: true})

const bar = ref(null)
watch([reservesTrafficLights, bar], ([reserves, el]) => {
  if (reserves && el) windowAction(() => alignTrafficLights(el), '창 단추 위치를 맞추지')
}, {immediate: true, flush: 'post'})
const config = useConfigStore()

// setTheme은 저장에 실패하면 되돌리고 던진다. 알림은 부르는 화면의 배너가 맡는다.
async function toggleTheme() {
  try {
    await config.setTheme(config.theme === 'dark' ? 'light' : 'dark')
  } catch (e) {
    emit('error', `테마 설정을 저장하지 못했습니다: ${e}`)
  }
}

function onDouble(ev) {
  windowAction(() => onTitleBarDoubleClick(ev), '창 크기를 바꾸지')
}
</script>

<template>
  <header ref="bar" class="titlebar" @dblclick="onDouble">
    <span v-if="reservesTrafficLights" class="titlebar-lights" aria-hidden="true" data-tauri-drag-region/>

    <button
        v-if="showMenu"
        type="button"
        class="titlebar-ic"
        :aria-expanded="menuExpanded"
        :aria-label="menuExpanded ? '사이드바 접기' : '사이드바 펼치기'"
        :title="menuExpanded ? '사이드바 접기' : '사이드바 펼치기'"
        @click="emit('toggle-menu')"
    >
      <Menu :size="18"/>
    </button>

    <!-- 앱 전체 이름. 운영체제 제목 표시줄이 보여 주던 것과 같은 이름이라 창틀을
         바꿔도 앱의 이름이 달라지지 않는다. 장식(배지·아이콘)은 두지 않는다. -->
    <p class="titlebar-name" data-tauri-drag-region>All-in-One 학교생활기록부 에디터</p>
    <p v-if="fileName" class="titlebar-file" :title="fileName" data-tauri-drag-region>{{ fileName }}</p>
    <span class="flex-1 self-stretch" data-tauri-drag-region/>

    <!-- 화면별 조작부(예: 기록 화면의 영역 선택). 무엇을 넣을지는 부르는 화면이 정한다. -->
    <slot name="trailing"/>

    <button
        v-if="showTheme"
        type="button"
        class="titlebar-ic"
        :aria-label="config.theme === 'dark' ? '라이트 모드로 전환' : '다크 모드로 전환'"
        :title="config.theme === 'dark' ? '라이트 모드로 전환' : '다크 모드로 전환'"
        @click="toggleTheme"
    >
      <Sun v-if="config.theme === 'dark'" :size="17"/>
      <Moon v-else :size="17"/>
    </button>

    <span v-if="showsWindowButtons" class="wc">
      <button type="button" class="wc-btn" aria-label="최소화" title="최소화" @click="windowAction(minimizeWindow, '최소화')">
        <Minus :size="16" :stroke-width="1.5"/>
      </button>
      <!-- 창 조작은 화면에 따라 변하지 않는다(#52). 홈도 작업 화면도 같은 세 단추다. -->
      <button type="button" class="wc-btn" aria-label="최대화/복원" title="최대화/복원" @click="windowAction(toggleMaximizeWindow, '창 크기를 바꾸지')">
        <Square :size="13" :stroke-width="1.5"/>
      </button>
      <!-- 되돌릴 수 없는 조작이 셋 중 이것뿐이라 hover에서만 붉게 가른다. -->
      <button type="button" class="wc-btn" data-close aria-label="닫기" title="닫기" @click="windowAction(closeWindow, '창을 닫지')">
        <X :size="17" :stroke-width="1.5"/>
      </button>
    </span>
  </header>
</template>
