<script setup>
import {computed, nextTick, onMounted, ref, watch} from 'vue'
import {storeToRefs} from 'pinia'
import {Download, ExternalLink, Loader2, ScanSearch, SpellCheck} from '@lucide/vue'
import WizardLayout from '../components/WizardLayout.vue'
import BaseModal from '../components/BaseModal.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import {useSpellcheckStore} from '../stores/spellcheck'
import {useAreaStore} from '../stores/area'
import {useActivityStore} from '../stores/activity'
import {useRecordStore} from '../stores/record'
import {useLiveSelection} from '../composables/freshness'
import {cellLabel, cellTargets, openCellTitle, openInRecord} from '../services/openInRecord'
import {placePopover} from '../services/popoverPosition'

const emit = defineEmits(['navigate'])
const store = useSpellcheckStore()
const areaStore = useAreaStore()
const activityStore = useActivityStore()
const recordStore = useRecordStore()
const {unit, scopeMode, selectedIds} = storeToRefs(store)

const loadError = ref('')
const query = ref('')
const showExceptions = ref(false)
const confirmingRemove = ref(false)
const busy = ref(false)
const dialogError = ref('')
const exceptionsLoaded = ref(false)
// 단위를 바꾸면 검색어도 비운다. 남으면 검색 칸이 꺼진 채 목록만 걸러진다.
watch(unit, () => { query.value = '' })

async function guarded(action, errorRef = loadError) {
  errorRef.value = ''
  try {
    await action()
  } catch (e) {
    errorRef.value = String(e)
  }
}

onMounted(() => guarded(async () => {
  await Promise.all([store.fetchStatus(), areaStore.fetchAreas(), activityStore.fetchActivities()])
}))

// ── Step 2: 범위 ─────────────────────────────────────
const unitWord = computed(() => unit.value === 'area' ? '영역' : '활동')
const downloadSize = computed(() => store.status?.download_mb ? `약 ${store.status.download_mb}MB` : '')
function activityDesc(act) {
  const where = act.areas.length ? act.areas.map(a => a.name).join(', ') : '영역 없음'
  return where + (act.record_count >= 1 ? ' · 기록 ' + act.record_count + '명' : ' · 기록 없음')
}
const items = computed(() => unit.value === 'area'
    ? areaStore.areas.map(a => ({id: a.id, name: a.name, desc: '활동 ' + a.activities.length + '개', selectable: true}))
    : activityStore.activities.map(a => ({id: a.id, name: a.name, desc: activityDesc(a), selectable: a.record_count >= 1})))
useLiveSelection(selectedIds, () => {
  const source = unit.value === 'area' ? areaStore : activityStore
  return source.loading || source.error ? null : items.value.filter(it => it.selectable).map(it => it.id)
})
const visibleItems = computed(() => {
  const q = query.value.trim()
  return q ? items.value.filter(it => it.name.includes(q)) : items.value
})
const selectableVisible = computed(() => visibleItems.value.filter(it => it.selectable).map(it => it.id))
const allVisibleSelected = computed(() =>
    selectableVisible.value.length > 0 && selectableVisible.value.every(id => selectedIds.value.includes(id)))
function toggleAllVisible() {
  const vis = new Set(selectableVisible.value)
  selectedIds.value = allVisibleSelected.value
      ? selectedIds.value.filter(id => !vis.has(id))
      : [...new Set([...selectedIds.value, ...vis])]
}
// ── Step 0: 검사 도구 ─────────────────────────────────
const usable = computed(() => store.status?.state === 'ready' || store.status?.state === 'update')
const canDownload = computed(() => !!store.status?.download_mb || store.status?.installed)
const toolTitle = computed(() => ({
  missing: '맞춤법 검사 도구 설치',
  required: '맞춤법 검사 도구 업데이트',
  update: '맞춤법 검사 도구 업데이트',
  ready: '맞춤법 검사 도구',
})[store.status?.state])
const toolDesc = computed(() => ({
  missing: '최초 1회 검사 도구 다운로드가 필요합니다.',
  required: '검사 도구의 새 버전이 있습니다. 업데이트한 후 검사할 수 있습니다.',
  update: '검사 도구의 새 버전이 있습니다.',
  ready: '이 PC에 맞춤법 검사 도구가 설치되어 있습니다.',
})[store.status?.state])
const canStart = computed(() => !store.running && !store.installing && (scopeMode.value === 'all' || selectedIds.value.length > 0))

function start() {
  return guarded(async () => {
    // 기록 화면에서 맡긴 저장이 끝난 뒤에 읽는다.
    await recordStore.waitLeavingSave()
    await store.run()
  })
}

// ── Step 3: 결과 ─────────────────────────────────────
const needsFix = computed(() => store.items.filter(i => i.suggestions.length || i.error))
const rows = computed(() => store.filter === 'fix' ? needsFix.value : store.items)
const tabs = computed(() => [
  {value: 'all', label: '전체', count: store.items.length},
  {value: 'fix', label: '수정 필요', count: needsFix.value.length},
])
const who = item => [item.grade, item.class_num, item.number].filter(Boolean).join('-')
function state(item) {
  if (item.active) return {text: '검사 중', class: 'text-blue'}
  if (item.suggestions.length) return {text: '수정안 ' + item.suggestions.length, class: 'is-fix'}
  if (item.error) return {text: '오류', class: 'is-fix'}
  if (item.checking) return {text: '대기', class: 'text-ink-5'}
  if (item.unchecked) return {text: '미검사', class: 'text-ink-5'}
  return {text: '✓ 이상 없음', class: 'text-green'}
}

const root = ref(null)
// scrollIntoView는 바깥의 숨김 상자까지 밀 수 있어 본문만 움직인다.
async function showActive() {
  store.filter = 'all'
  await nextTick()
  const card = root.value.querySelector('.spell-card.is-active')
  if (!card) return
  const body = card.closest('.page-body')
  const offset = card.getBoundingClientRect().top - body.getBoundingClientRect().top
  // 검사 중인 카드를 위쪽에 둔다.
  body.scrollTo({top: body.scrollTop + offset - 16, behavior: 'smooth'})
}

// 글을 밑줄 구간과 나머지로 나눈다. 위치는 글자 단위다.
function segments(item) {
  const chars = Array.from(item.content)
  const out = []
  let at = 0
  for (const s of [...item.suggestions].sort((a, b) => a.start - b.start)) {
    out.push({text: chars.slice(at, s.start).join('')})
    out.push({text: chars.slice(s.start, s.end).join(''), suggestion: s})
    at = s.end
  }
  out.push({text: chars.slice(at).join('')})
  return out
}

// 수정안 팝업이 본문 밖으로 잘리지 않게, 열릴 때(마우스·키보드) 위치를 잰다.
function placePop(event) {
  const mark = event.currentTarget
  const pop = mark.querySelector('.spell-pop')
  pop.style.removeProperty('--pop-x')
  pop.style.removeProperty('--pop-y')
  const body = mark.closest('.page-body')
  const box = body.getBoundingClientRect()
  const left = box.left + body.clientLeft
  const top = box.top + body.clientTop
  const {x, y} = placePopover(mark.getClientRects()[0], pop.getBoundingClientRect(),
      {left, top, right: left + body.clientWidth, bottom: top + body.clientHeight})
  pop.style.setProperty('--pop-x', x + 'px')
  pop.style.setProperty('--pop-y', y + 'px')
}

function openCell(item, areaId) {
  openInRecord({areaId, activityId: item.activity_id, studentId: item.student_id},
      areaStore.requestOpenCell, screen => emit('navigate', screen))
}

// ── 예외 목록·검사 도구 삭제 ──────────────────────────
function openExceptions() {
  showExceptions.value = true
  exceptionsLoaded.value = false
  return guarded(async () => {
    await store.fetchDismissed()
    exceptionsLoaded.value = true
  }, dialogError)
}

function askRemove() {
  dialogError.value = ''
  confirmingRemove.value = true
}

async function restore(rule) {
  busy.value = true
  await guarded(() => store.restore(rule), dialogError)
  busy.value = false
}

async function remove() {
  busy.value = true
  await guarded(store.removeEngine, dialogError)
  busy.value = false
  if (!dialogError.value) confirmingRemove.value = false
}
</script>

<template>
  <div ref="root" class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">맞춤법 검사(Spell Check)</h2>
        <p class="page-desc">학교생활기록부 문장의 맞춤법과 띄어쓰기를 검사합니다.</p>
      </div>
      <div class="flex gap-2 shrink-0">
        <!-- Step 0에서만 보인다. 왼쪽에 두어 나타나고 사라져도 "예외 목록"은 움직이지 않는다. -->
        <button v-if="store.step === 0 && store.status?.installed" type="button" class="btn-danger"
                :disabled="store.installing" @click="askRemove">검사 도구 삭제</button>
        <button type="button" class="btn-secondary" :disabled="!store.status?.installed || store.step === 3" @click="openExceptions">예외 목록</button>
      </div>
    </div>

    <div v-if="!store.status" class="page-body">
      <p v-if="loadError" role="alert" class="msg-error">{{ loadError }}</p>
    </div>

    <WizardLayout
        v-else
        :stepCount="4"
        :firstStep="0"
        :currentStep="store.step"
        :canGoNext="store.step === 1 || (store.step === 0 && usable && !store.installing)"
        :canGoPrev="!store.running"
        :isNavigating="false"
        :busy="store.acting"
        @prev="store.step -= 1"
        @next="store.step += 1"
    >
      <!-- my-auto: 세로 가운데. 창이 낮으면 위에서부터 놓여 잘리지 않는다. -->
      <div v-if="store.step === 0" class="min-h-full flex flex-col">
        <div class="w-full max-w-lg m-auto shrink-0 flex flex-col gap-5 text-center">
          <div class="flex flex-col items-center gap-2">
            <SpellCheck :size="40" class="text-blue" aria-hidden="true"/>
            <h3 class="text-lg font-semibold text-ink m-0">{{ toolTitle }}</h3>
            <p class="text-base text-ink-4 m-0">{{ toolDesc }}</p>
          </div>
          <ul class="list-none m-0 p-0 text-left flex flex-col gap-3">
            <li><span class="block text-base font-semibold text-ink">학생 기록 외부 전송 없음</span><span class="text-base text-ink-4">모든 검사는 이 PC에서 처리합니다.</span></li>
            <li><span class="block text-base font-semibold text-ink">오프라인 검사 지원</span><span class="text-base text-ink-4">설치 후에는 인터넷 연결 없이 검사할 수 있습니다.</span></li>
            <li><span class="block text-base font-semibold text-ink">설치 후 삭제 가능</span><span class="text-base text-ink-4">삭제하면 저장 공간을 다시 확보할 수 있습니다.</span></li>
          </ul>
          <div v-if="store.status.state !== 'ready' || store.installError" class="flex flex-col gap-2">
            <button v-if="store.status.state !== 'ready'" type="button" class="btn-primary w-full" :class="{'spell-download': store.installing}"
                    :style="{'--p': store.installPercent + '%'}"
                    :disabled="store.installing || !canDownload" @click="store.install()">
              <Download :size="18" aria-hidden="true"/>
              <span v-if="store.installing">다운로드하는 중… {{ store.installPercent }}%</span>
              <span v-else>{{ store.status.state === 'missing' ? '다운로드' : '업데이트' }} {{ downloadSize }}</span>
            </button>
            <p v-if="store.installError" role="alert" class="msg-error m-0">{{ store.installError }}</p>
            <p v-else-if="!canDownload && store.status.state === 'missing'" class="text-base text-ink-4 m-0">이 운영체제에서는 지원하지 않습니다.</p>
          </div>
        </div>
      </div>

      <div v-if="store.step === 1" class="flex flex-col gap-8">
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 검사 단위 선택</h3>
          <p class="text-base text-ink-4 m-0">무엇을 기준으로 검사할지 선택하세요.</p>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <UiChoiceCard v-model="unit" value="area" name="spell-unit" class="ui-unit-card"
                        title="영역 단위" desc="영역에 속한 모든 활동의 맞춤법을 검사합니다"/>
          <UiChoiceCard v-model="unit" value="activity" name="spell-unit" class="ui-unit-card"
                        title="활동 단위" desc="활동별 문장의 맞춤법을 검사합니다. 내 과목·수행평가만 검사할 때 씁니다"/>
        </div>
      </div>

      <div v-if="store.step === 2" class="flex flex-col gap-8">
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 검사 범위 선택</h3>
          <p class="text-base text-ink-4 m-0">
            {{ unit === 'area' ? '검사할 영역을 선택하세요. 선택한 영역에 배정된 학생의 기록을 검사합니다.' : '검사할 활동을 선택하세요. 그 활동에 문장이 적힌 모든 학생의 기록을 검사합니다.' }}
          </p>
        </div>
        <section class="flex flex-col gap-3">
          <div class="grid grid-cols-2 gap-3">
            <UiChoiceCard v-model="scopeMode" value="all" name="spell-scope"
                          :title="'전체 ' + unitWord" :desc="'모든 ' + unitWord + '의 기록을 검사합니다'"/>
            <UiChoiceCard v-model="scopeMode" value="specific" name="spell-scope"
                          :title="'특정 ' + unitWord" :desc="'검사할 ' + unitWord + '을 아래에서 하나 이상 선택합니다'"/>
          </div>
          <div v-if="loadError" role="alert" class="msg-error">{{ loadError }}</div>
          <template v-else>
            <div class="flex flex-wrap items-center gap-3">
              <input v-model="query" type="search" class="ui-input w-64" :placeholder="unitWord + ' 이름 검색'"
                     :disabled="scopeMode !== 'specific'" :aria-label="unitWord + ' 이름 검색'">
              <button type="button" class="btn-secondary" :disabled="scopeMode !== 'specific' || !selectableVisible.length" @click="toggleAllVisible">
                {{ allVisibleSelected ? '모두 해제' : '모두 선택' }}
              </button>
            </div>
            <p v-if="items.length === 0" class="text-base text-ink-5 m-0">등록된 {{ unitWord }}이 없습니다.</p>
            <p v-else-if="visibleItems.length === 0" class="text-base text-ink-5 m-0">조건에 맞는 {{ unitWord }}이 없습니다.</p>
            <div v-else class="grid grid-cards-220 gap-3">
              <UiChoiceCard
                  v-for="it in visibleItems"
                  :key="it.id"
                  v-model="selectedIds"
                  multiple
                  :value="it.id"
                  :disabled="scopeMode !== 'specific' || !it.selectable"
                  :title="it.name"
                  :desc="it.desc"
              />
            </div>
          </template>
          <p v-if="scopeMode === 'specific'" class="text-base m-0" :class="selectedIds.length ? 'text-ink-5' : 'text-amber'">
            {{ selectedIds.length ? `${selectedIds.length}개 ${unitWord} 선택됨` : `검사할 ${unitWord}을 하나 이상 선택하세요.` }}
          </p>
        </section>
        <div v-if="store.staleNotice" role="status" class="msg-error">{{ store.staleNotice }}</div>
      </div>

      <div v-if="store.step === 3" class="flex flex-col gap-5">
        <div class="-mb-1">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 검사 결과</h3>
          <p class="text-base text-ink-4 m-0">밑줄 친 표현에 마우스를 올리면 수정안이 나타납니다. 적용하면 기록에 바로 반영됩니다.</p>
        </div>
        <div class="flex flex-wrap items-center gap-4">
          <div class="flex gap-2" role="tablist">
            <button v-for="tab in tabs" :key="tab.value" type="button" role="tab" class="ui-tab"
                    :class="{'is-on': store.filter === tab.value}" :aria-selected="store.filter === tab.value"
                    @click="store.filter = tab.value">{{ tab.label }} <span class="tabular-nums">{{ tab.count }}</span></button>
          </div>
          <button type="button" class="spell-progress-btn" :disabled="!store.running"
                  :title="store.running ? '검사 중인 문장으로 이동' : undefined" @click="showActive">
            <progress class="spell-progress" :class="{'is-done': store.finished && store.progress.total}" aria-label="검사 진행"
                      :value="store.progress.done" :max="store.progress.total || 1"/>
          </button>
          <span class="spell-count text-base text-ink-3 tabular-nums">
            <span class="invisible" aria-hidden="true">{{ store.progress.total }} / {{ store.progress.total }}</span>
            <span>{{ store.progress.done }} / {{ store.progress.total }}</span>
          </span>
        </div>
        <p v-if="loadError" role="alert" class="msg-error m-0">{{ loadError }}</p>
        <p v-if="store.error" role="alert" class="msg-error m-0">{{ store.error }}</p>

        <div v-if="store.finished && !store.progress.total" class="empty-state">
          <ScanSearch :size="40" class="text-ink-5" aria-hidden="true"/>
          <p class="text-lg font-semibold text-ink-3 m-0">검사할 기록이 없습니다</p>
          <p class="text-base text-ink-4 m-0">선택한 범위에 작성된 기록이 없습니다.</p>
        </div>
        <div v-else-if="store.finished && store.filter === 'fix' && !needsFix.length" class="empty-state">
          <ScanSearch :size="40" class="text-green/40" aria-hidden="true"/>
          <p class="text-lg font-semibold text-green m-0">{{ store.found ? '모든 수정안을 처리했습니다' : '수정할 표현이 없습니다' }}</p>
          <p v-if="!store.found" class="text-base text-ink-4 m-0">맞춤법 검사에서 수정안이 발견되지 않았습니다.</p>
        </div>

        <!-- 팝업이 잘리지 않게 카드에 overflow를 두지 않는다. -->
        <div v-if="rows.length" class="grid grid-cols-1 2xl:grid-cols-2 gap-3">
          <div v-for="item in rows" :key="item.id" class="spell-card" :class="{'is-active': item.active}">
            <div class="flex flex-wrap items-center gap-x-2.5 gap-y-1">
              <span v-if="who(item)" class="text-ink-4 tabular-nums">{{ who(item) }}</span>
              <span class="font-medium text-ink wrap-name">{{ item.student_name || '—' }}</span>
              <button v-for="area in cellTargets(item.areas)" :key="area.id" type="button" class="act-jump"
                      :disabled="area.id == null"
                      :title="openCellTitle(area.id, cellLabel(area, item.activity_name))"
                      @click="openCell(item, area.id)"><span class="act-jump-name">{{ cellLabel(area, item.activity_name) }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button>
              <span class="spell-state" :class="state(item).class">
                <Loader2 v-if="item.active" :size="14" class="animate-spin" aria-hidden="true"/>{{ state(item).text }}
              </span>
            </div>
            <div class="mt-2">
                <p class="text-base text-ink-2 m-0 whitespace-pre-wrap break-all leading-loose" :class="{'spell-shine': item.active}">
                  <template v-for="(part, i) in segments(item)" :key="i">
                    <span v-if="part.suggestion" class="spell-mark" tabindex="0" @mouseenter="placePop" @focusin="placePop">{{ part.text }}<span class="spell-pop">
                      <span class="spell-pop-to">{{ part.suggestion.to }}</span>
                      <span class="flex gap-2">
                        <button type="button" class="btn-primary" :disabled="item.checking || store.acting" @click="store.accept(item, part.suggestion)">적용</button>
                        <button type="button" class="btn-secondary" :disabled="item.checking || store.acting" @click="store.dismiss(item, part.suggestion)">예외 등록</button>
                      </span>
                    </span></span>
                    <template v-else>{{ part.text }}</template>
                  </template>
                </p>
            </div>
            <p v-if="item.error" role="alert" class="text-base text-red m-0 mt-1">{{ item.error }}</p>
          </div>
        </div>
      </div>

      <template v-if="store.step === 2" #action>
        <button type="button" class="btn-primary" :disabled="!canStart" @click="start">
          <Loader2 v-if="store.running" :size="16" class="animate-spin"/>
          <SpellCheck v-else :size="16"/>
          {{ store.running ? '검사 중...' : '검사 시작' }}
        </button>
      </template>
      <template v-else-if="store.step === 3" #action>
        <button v-if="store.running" type="button" class="btn-danger" :disabled="store.stopping" @click="guarded(store.stop)">중지</button>
        <!-- 중지했거나 오류로 끝나면 같은 범위를 바로 다시 검사한다. -->
        <button v-else-if="!store.finished" type="button" class="btn-primary" :disabled="!canStart" @click="start">
          <SpellCheck :size="16"/>
          다시 검사
        </button>
        <span v-else/>
      </template>
    </WizardLayout>

    <BaseModal v-if="showExceptions" title="예외 목록" description="등록한 표현은 모든 파일의 검사 결과에서 제외합니다."
               max-width="480px" :busy="busy" @close="showExceptions = false">
      <div class="px-6 py-4 flex flex-col gap-2 overflow-y-auto">
        <p v-if="dialogError" role="alert" class="msg-error m-0">{{ dialogError }}</p>
        <p v-if="exceptionsLoaded && !store.dismissed.length" class="text-base text-ink-4 m-0">등록한 예외가 없습니다.</p>
        <div v-for="rule in store.dismissed" :key="`${rule.from}→${rule.to}`" class="flex items-center gap-3">
          <span class="text-base text-ink-2 flex-1 min-w-0 break-all">{{ rule.from }} → {{ rule.to }}</span>
          <button type="button" class="btn-secondary" :disabled="busy" @click="restore(rule)">예외 해제</button>
        </div>
      </div>
      <template #footer>
        <button type="button" class="btn-secondary" :disabled="busy" @click="showExceptions = false">닫기</button>
      </template>
    </BaseModal>

    <BaseModal v-if="confirmingRemove" title="검사 도구를 삭제할까요?" max-width="480px" :busy="busy" @close="confirmingRemove = false">
      <div class="px-6 py-5 flex flex-col gap-2">
        <p class="text-base text-ink-3 m-0 leading-relaxed">다시 검사하려면 검사 도구를 다운로드해야 합니다. 예외 목록은 유지됩니다.</p>
        <p v-if="dialogError" role="alert" class="msg-error m-0">{{ dialogError }}</p>
      </div>
      <template #footer>
        <button type="button" class="btn-secondary" :disabled="busy" @click="confirmingRemove = false">취소</button>
        <button type="button" class="btn-danger" :disabled="busy" @click="remove">삭제</button>
      </template>
    </BaseModal>
  </div>
</template>
