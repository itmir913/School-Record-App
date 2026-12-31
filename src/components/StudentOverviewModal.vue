<script setup>
import UiLoading from './ui/UiLoading.vue'
/**
 * 학생 한 명의 전체 기록 미리보기(#78). 보기 전용 — 편집은 기록 화면에서 한다.
 *
 * 이전/다음 학생은 ←/→ 키로도 넘긴다. 단추는 포커스를 받지 않는다(tabindex=-1,
 * mousedown 기본 동작 차단): 단추에 포커스가 남으면 키 입력이 단추로 가고 테두리가 남는다.
 */
import {computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref, watch} from 'vue'
import {ChevronLeft, ChevronRight, ExternalLink} from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import UiBytePie from './ui/UiBytePie.vue'
import {useStudentStore} from '../stores/student'
import {useAreaStore} from '../stores/area'
import {byteLength, isBlankText, joinActivityTexts} from '../services/recordText'
import {useConfigStore} from '../stores/configStore'
import {openCellTitle, openInRecord} from '../services/openInRecord'

const props = defineProps({
  /** 넘겨 볼 학생 목록(명단 순서). */
  students: {type: Array, required: true},
  startId: {type: Number, required: true},
})
const emit = defineEmits(['close', 'navigate'])

const studentStore = useStudentStore()
const areaStore = useAreaStore()
const configStore = useConfigStore()
const index = ref(Math.max(0, props.students.findIndex(s => s.id === props.startId)))
const current = computed(() => props.students[index.value])
const bodyRef = ref(null)

watch(current, (s) => {
  if (!s) return
  studentStore.fetchStudentOverview(s.id)
  if (bodyRef.value) bodyRef.value.scrollTop = 0
}, {immediate: true})

function go(step) {
  const next = index.value + step
  if (next >= 0 && next < props.students.length) index.value = next
}

function onKey(e) {
  if (e.altKey || e.ctrlKey || e.metaKey) return
  const t = e.target
  if (t && (t.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(t.tagName))) return
  if (e.key === 'ArrowLeft') { e.preventDefault(); go(-1) }
  else if (e.key === 'ArrowRight') { e.preventDefault(); go(1) }
}
onMounted(() => window.addEventListener('keydown', onKey))
onBeforeUnmount(() => window.removeEventListener('keydown', onKey))
// 학생 화면은 KeepAlive라 모달을 연 채 기록 화면에 다녀올 수 있다.
// 숨은 동안 ←/→가 학생을 넘기지 않게 키를 떼고, 돌아오면 그사이 고친 기록을 DB에서 다시 읽는다.
onDeactivated(() => window.removeEventListener('keydown', onKey))
onActivated(() => {
  window.addEventListener('keydown', onKey)
  if (current.value) studentStore.fetchStudentOverview(current.value.id)
})

/** 영역별 요약. 표시용 계산(작성 수·바이트)만 한다. */
const areas = computed(() => (studentStore.overview?.areas ?? []).map(a => {
  const written = a.activities.filter(x => !isBlankText(x.content)).length
  // 기록 화면의 합계·[복사]와 같은 글로 센다(활동 구분자 포함, joinActivityTexts 참고).
  const bytes = byteLength(joinActivityTexts(a.activities.map(x => x.content), configStore.exportCSeparator ?? ' '))
  const ratio = a.byte_limit ? bytes / a.byte_limit : null
  return {...a, written, bytes, ratio}
}))

const totals = computed(() => {
  let written = 0, all = 0
  for (const a of areas.value) { written += a.written; all += a.activities.length }
  // 영역이 지정되지 않은 활동은 내용이 있는 것만 오므로 모두 작성된 것으로 센다.
  return {written: written + unassigned.value.length, all: all + unassigned.value.length}
})

/** 영역에 속하지 않은 활동의 기록. 내용이 있는 것만 온다(Rust가 거른다). */
const unassigned = computed(() => studentStore.overview?.unassigned ?? [])

/** 활동 바로가기: 그 영역·활동·학생 셀을 기록 화면에서 연다. 셀 이동은 기록 화면이 한다. */
function openCell(areaId, activityId) {
  openInRecord({areaId, activityId, studentId: current.value.id},
      areaStore.requestOpenCell, screen => emit('navigate', screen))
}

function scrollToArea(id) {
  const smooth = !window.matchMedia('(prefers-reduced-motion: reduce)').matches
  bodyRef.value?.querySelector(`[data-area="${id}"]`)?.scrollIntoView({behavior: smooth ? 'smooth' : 'auto', block: 'start'})
}

</script>

<template>
  <BaseModal
      :label="current ? `${current.grade}학년 ${current.class_num}반 ${current.number}번` : ''"
      :title="current?.name ?? ''"
      max-width="95vw"
      width="95vw"
      height="min(95vh, calc(100vh - 3rem))"
      @close="emit('close')"
  >
    <div class="flex-1 min-h-0 flex">
      <!-- 왼쪽: 영역 목차 + 진행 -->
      <nav class="scrollbar-hidden hidden md:flex w-72 shrink-0 border-r border-line overflow-auto py-3 px-3 flex-col gap-1" aria-label="영역 목차">
        <p class="text-base text-ink-4 px-2 pb-2 m-0">
          작성 <span class="text-ink-2 font-semibold tabular-nums">{{ totals.written }}</span>
          / <span class="tabular-nums">{{ totals.all }}</span> 활동
        </p>
        <button
            v-for="a in areas" :key="a.id"
            type="button" tabindex="-1"
            class="toc-item"
            @mousedown.prevent
            @click="scrollToArea(a.id)"
        >
          <UiBytePie :size="20" :value="a.bytes" :limit="a.byte_limit" aria-hidden="true" class="shrink-0"/>
          <span class="truncate text-ink-2 flex-1 min-w-0" :title="a.name">{{ a.name }}</span>
          <span class="text-ink-4 tabular-nums shrink-0">{{ a.written }}/{{ a.activities.length }}</span>
        </button>
        <div v-if="unassigned.length > 0" class="mt-2 pt-3 border-t border-line">
          <button
              type="button" tabindex="-1"
              class="toc-item w-full"
              @mousedown.prevent
              @click="scrollToArea('unassigned')"
          >
            <span class="w-5 h-5 shrink-0 flex items-center justify-center">
              <span aria-hidden="true" class="size-2 rounded-full bg-ink-4"/>
            </span>
            <span class="truncate text-ink-2 flex-1 min-w-0" title="영역이 지정되지 않은 활동">영역이 지정되지 않은 활동</span>
            <span class="text-ink-4 tabular-nums shrink-0">{{ unassigned.length }}/{{ unassigned.length }}</span>
          </button>
        </div>
      </nav>

      <!-- 오른쪽: 영역별 기록 -->
      <div ref="bodyRef" class="@container scrollbar-hidden flex-1 w-full min-w-0 overflow-auto px-4 md:px-8 py-6">
        <div v-if="studentStore.overviewError"
             class="px-4 py-3 bg-red/[8%] border border-red-edge rounded-btn">
          <p class="text-base text-red m-0">{{ studentStore.overviewError }}</p>
        </div>
        <UiLoading v-else-if="!studentStore.overview && studentStore.overviewLoading" class="py-20"/>
        <p v-else-if="areas.length === 0 && unassigned.length === 0" class="ui-fade-in text-base text-ink-4 py-20 text-center m-0">이 학생의 기록이 없습니다.</p>

        <div v-else class="ui-fade-in flex flex-col gap-8" :class="{'opacity-60': studentStore.overviewLoading}">
          <p class="md:hidden text-base text-ink-4 m-0 -mb-4">
            작성 <span class="text-ink-2 font-semibold tabular-nums">{{ totals.written }}</span>
            / <span class="tabular-nums">{{ totals.all }}</span> 활동
          </p>
          <section v-for="a in areas" :key="a.id" :data-area="a.id" class="scroll-mt-6">
            <header class="flex flex-col items-start gap-1 @2xl:flex-row @2xl:items-end @2xl:justify-between @2xl:gap-4 pb-2 mb-3 border-b border-line">
              <h3 class="text-lg font-semibold text-ink m-0 min-w-0">{{ a.name }}</h3>
              <span class="text-base tabular-nums whitespace-nowrap shrink-0" :class="a.ratio > 1 ? 'text-red' : 'text-ink-4'">
                {{ a.bytes.toLocaleString() }}<template v-if="a.byte_limit"> / {{ a.byte_limit.toLocaleString() }} 바이트</template>
                <template v-else> 바이트</template>
              </span>
            </header>
            <ul class="list-none m-0 p-0 flex flex-col gap-3">
              <li v-for="x in a.activities" :key="x.id" class="grid grid-cols-1 @2xl:grid-cols-[12rem_1fr] gap-1 @2xl:gap-4">
                <span class="pt-0.5"><button type="button" class="act-jump" :title="openCellTitle(a.id, x.name)"
                        @click="openCell(a.id, x.id)"><span class="act-jump-name">{{ x.name }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button></span>
                <p v-if="!isBlankText(x.content)" class="text-base text-ink-2 whitespace-pre-wrap leading-[1.7] m-0">{{ x.content }}</p>
                <p v-else class="text-base text-ink-5 italic m-0">미작성</p>
              </li>
            </ul>
          </section>

          <section v-if="unassigned.length > 0" data-area="unassigned" class="scroll-mt-6">
            <header class="flex items-end justify-between gap-4 pb-2 mb-3 border-b border-line">
              <h3 class="text-lg font-semibold text-ink m-0">영역이 지정되지 않은 활동</h3>
            </header>
            <ul class="list-none m-0 p-0 flex flex-col gap-3">
              <li v-for="x in unassigned" :key="x.id" class="grid grid-cols-1 @2xl:grid-cols-[12rem_1fr] gap-1 @2xl:gap-4">
                <!-- 영역이 없는 활동은 기록 화면에 칸이 없어 열 수 없다 -->
                <span class="pt-0.5"><button type="button" class="act-jump" disabled
                        title="영역이 지정되지 않은 활동이라 기록 화면에 칸이 없습니다."><span class="act-jump-name">{{ x.name }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button></span>
                <p class="text-base text-ink-2 whitespace-pre-wrap leading-[1.7] m-0">{{ x.content }}</p>
              </li>
            </ul>
          </section>
        </div>
      </div>
    </div>

    <template #footer>
      <div class="flex items-center gap-2">
        <button type="button" tabindex="-1" class="btn-secondary" :disabled="index === 0"
                aria-label="이전 학생" @mousedown.prevent @click="go(-1)">
          <ChevronLeft :size="16"/> 이전
        </button>
        <span class="text-base text-ink-4 tabular-nums px-2">{{ index + 1 }} / {{ students.length }}</span>
        <button type="button" tabindex="-1" class="btn-secondary" :disabled="index === students.length - 1"
                aria-label="다음 학생" @mousedown.prevent @click="go(1)">
          다음 <ChevronRight :size="16"/>
        </button>
        <span class="text-base text-ink-5 ml-2">← → 키로 넘길 수 있습니다</span>
      </div>
      <button type="button" class="btn-secondary" @click="emit('close')">닫기</button>
    </template>
  </BaseModal>
</template>

<style scoped>
.toc-item {
  display: flex; align-items: center; gap: 10px;
  padding: 8px 10px; border: none; border-radius: var(--radius-btn);
  background: transparent; text-align: left; cursor: pointer;
  font-size: var(--base-fs, 1rem);
  transition: background-color 150ms ease-out;
}
.toc-item:hover { background-color: var(--c-glass-hover); }
</style>
