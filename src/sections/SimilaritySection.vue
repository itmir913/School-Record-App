<script setup>
/**
 * 유사도 검증(Similarity) — #59. 단위·범위를 고르면 Rust(check_similarity)가 비슷한 기록의 그룹과 반복 표현을
 * 계산해 돌려주고, 이 화면은 두 슬라이더 기준으로 거르고 보여 준다. 계산·diff는 스토어를 거쳐 Rust가 한다.
 */
import {computed, nextTick, onActivated, onBeforeUnmount, onDeactivated, ref, watch} from 'vue'
import {ExternalLink, FileDown, Info, Loader2, Blend, ChevronLeft, ChevronRight, PanelLeftClose, PanelLeftOpen} from '@lucide/vue'
import {splitPath} from '../utils/pathLabel'
import WizardLayout from '../components/WizardLayout.vue'
import UiChoiceCard from '../components/ui/UiChoiceCard.vue'
import {useAreaStore} from '../stores/area.js'
import {useActivityStore} from '../stores/activity.js'
import {useSimilarityStore} from '../stores/similarity.js'
import {useFileStore} from '../stores/file.js'
import {useRecordStore} from '../stores/record.js'
import {useLiveSelection, useResultStamp} from '../composables/freshness'
import {exportSimilarity} from '../services/similarityExport'
import {filterGroups} from '../services/similarityFilter'
import {cellLabel, cellTargets, openCellTitle, openInRecord} from '../services/openInRecord'
import {entryPlace, scopePlace} from '../services/similarityPlace'
import {SIMILARITY_DEFAULTS} from '../data/similarityDefaults'

const areaStore = useAreaStore()
const activityStore = useActivityStore()
const sim = useSimilarityStore()
const fileStore = useFileStore()
const recordStore = useRecordStore()
// 영역 목록은 처음부터 모두 불러와 보여 준다. '특정 영역'을 고르면 비활성화가 풀린다.
const loadError = ref('')
// 이 화면은 다른 화면에 다녀와도 상태가 남는다(KeepAlive). 돌아올 때마다 목록을 다시 읽고 지난 오류를 비운다.
// 지워진 항목은 아래 useLiveSelection이 선택에서 뺀다.
let active = true
onDeactivated(() => { active = false })
onActivated(async () => {
  active = true
  dropIfStale()
  loadError.value = ''
  const [areas, activities] = await Promise.allSettled([areaStore.fetchAreas(), activityStore.fetchActivities()])
  const errors = []
  if (areas.status === 'rejected') errors.push('영역 목록을 불러오지 못했습니다: ' + String(areas.reason))
  if (activities.status === 'rejected') errors.push('활동 목록을 불러오지 못했습니다: ' + String(activities.reason))
  loadError.value = errors.join(' ')
})

// ── Step 1: 검증 단위 ─────────────────────────────────
const step = ref(1)
// 라디오는 처음부터 늘 하나가 골라져 있다(빈 상태 없음). 기본값은 SIMILARITY_DEFAULTS 한 곳에 있다.
const unit = ref(SIMILARITY_DEFAULTS.unit) // 'area' | 'activity'
// 단위를 바꾸면 고르는 대상(영역/활동)이 달라지므로 Step 2의 모든 선택을 기본값으로 되돌린다.
watch(unit, () => {
  scopeMode.value = SIMILARITY_DEFAULTS.scopeMode
  pool.value = SIMILARITY_DEFAULTS.pool
  selectedAreaIds.value = []
  selectedActivityIds.value = []
  query.value = ''
})

// ── Step 2: 검증 범위 ─────────────────────────────────
const scopeMode = ref(SIMILARITY_DEFAULTS.scopeMode)
// 활동 단위의 비교 방식: 'separate' 활동마다 따로 | 'pooled' 고른 활동 전체를 모아 함께
const pool = ref(SIMILARITY_DEFAULTS.pool)
const selectedAreaIds = ref([])
const selectedActivityIds = ref([])
const query = ref('')

// 학생 문장은 (활동, 학생)마다 하나라(ActivityRecord), 활동 하나는 한 번만 검증한다.
// 어느 영역에도 속하지 않은 활동도 기록이 있을 수 있으므로 모든 활동을 보인다. 소속 영역은 설명 줄에 적는다.
// 기록이 없는 활동은 비교할 글이 없다. 고를 수 없게 하고(전체 활동에서도 건너뛴다) 이유를 설명 줄에 적는다.
// 기록이 하나뿐인 활동은 고를 수 있다 — 상대가 없어 그룹은 비지만, 모아 비교할 때는 다른 활동의 기록과 비교된다.
const hasRecords = act => act.record_count >= 1
function activityDesc(act) {
  const where = act.areas.length ? act.areas.map(a => a.name).join(', ') : '영역 없음'
  return where + (hasRecords(act) ? ' · 기록 ' + act.record_count + '명' : ' · 기록 없음')
}

// 보이지 않는 선택이 남으면 검증 시작이 켜지고, Rust가 없는 id를 걸러 '0그룹' 결과가 나온다.
useLiveSelection(selectedAreaIds, () => areaStore.loading || areaStore.error ? null : areaStore.areas.map(a => a.id))
useLiveSelection(selectedActivityIds, () => activityStore.loading || activityStore.error
    ? null : activityStore.activities.filter(hasRecords).map(a => a.id))

// 영역 단위와 활동 단위는 같은 목록·같은 도구줄(이름 검색, 모두 선택/해제)을 쓴다. 고르는 대상만 다르다.
const items = computed(() => unit.value === 'area'
    ? areaStore.areas.map(a => ({id: a.id, name: a.name, desc: '활동 ' + a.activities.length + '개', selectable: true}))
    : activityStore.activities.map(a => ({id: a.id, name: a.name, desc: activityDesc(a), selectable: hasRecords(a)})))
const selectedIds = computed({
  get: () => unit.value === 'area' ? selectedAreaIds.value : selectedActivityIds.value,
  set: v => { if (unit.value === 'area') selectedAreaIds.value = v; else selectedActivityIds.value = v },
})
const visibleItems = computed(() => {
  const q = query.value.trim()
  return q ? items.value.filter(it => it.name.includes(q)) : items.value
})
// 단추 하나로 모두 선택/모두 해제를 오간다. 대상은 지금 보이는(검색으로 거른) 고를 수 있는 항목이다.
const selectableVisible = computed(() => visibleItems.value.filter(it => it.selectable).map(it => it.id))
const allVisibleSelected = computed(() =>
    selectableVisible.value.length > 0 && selectableVisible.value.every(id => selectedIds.value.includes(id)))
function toggleAllVisible() {
  const vis = new Set(selectableVisible.value)
  selectedIds.value = allVisibleSelected.value
      ? selectedIds.value.filter(id => !vis.has(id))
      : [...new Set([...selectedIds.value, ...vis])]
}
const unitWord = computed(() => unit.value === 'area' ? '영역' : '활동')
const selectedCount = computed(() => unit.value === 'area' ? selectedAreaIds.value.length : selectedActivityIds.value.length)
const canStart = computed(() => scopeMode.value === 'all' || selectedCount.value > 0)

const searching = computed(() => sim.loading)
const results = useResultStamp('report', ['records', 'students', 'areas', 'activities'])
const staleNotice = ref('')

// 검증한 뒤 바탕 데이터가 바뀌었으면 결과를 비우고 실행 직전 단계로 돌린다(범위·기준은 남긴다).
function dropIfStale() {
  if (step.value !== 3 || !results.isStale.value || exporting.value) return
  sim.reset()
  results.clear()
  selectedGroup.value = 0
  pickedGroup.value = ''
  selectedPhrase.value = 0
  compare.value = []
  // 내보내기 결과 안내는 지우지 않는다. 2단계에서 보여 준다.
  staleNotice.value = '검증한 뒤 내용이 바뀌어 결과를 비웠습니다. 다시 검증하세요.'
  step.value = 2
}
watch(results.isStale, () => { if (active) dropIfStale() })

async function startSearch() {
  staleNotice.value = ''
  exportError.value = ''
  exportNotice.value = ''
  // 기록 화면에서 맡긴 저장이 끝난 뒤에 번호를 잡는다.
  await recordStore.waitLeavingSave()
  const at = results.stamp()
  const ids = scopeMode.value === 'all' ? null : [...selectedIds.value]
  const pooled = unit.value === 'activity' && pool.value === 'pooled'
  let result
  try {
    result = await sim.check(unit.value, ids, pooled)
  } catch {
    return // 오류는 스토어(sim.error)에 담겨 Step 2에 표시된다. 결과 화면으로 넘어가지 않는다.
  }
  if (result === null) return // 더 새 검증에 밀린 호출 — 새 호출이 화면을 다룬다.
  if (results.changedSince(at)) {
    sim.reset()
    staleNotice.value = '검증하는 사이 내용이 바뀌었습니다. 다시 검증하세요.'
    return
  }
  results.commit(at)
  selectedGroup.value = 0
  pickedGroup.value = ''
  selectedPhrase.value = 0
  compare.value = []
  step.value = 3
}

// ── Step 3: 기준 ─────────────────────────────────────
// 기준은 눈금 슬라이더 두 개(프리셋 없음). 둘 중 하나라도 넘으면 보인다.
//   유사도: 40~100%, 10% 단위, 기본 70% — 짧은 기록끼리 많이 겹치는 경우
//   연속 일치: 4~12어절, 기본 8어절 — 긴 기록 속에 한 문장을 통째로 가져온 경우(%로는 낮게 나온다).
//   3어절은 상투 표현만 겹쳐도 걸려 뺐고(그건 반복 표현 탭 몫).
const THRESHOLD_STEPS = [40, 50, 60, 70, 80, 90, 100]
const RUN_STEPS = [4, 5, 6, 7, 8, 9, 10, 11, 12]
const threshold = ref(70)
const runMin = ref(8)
// 끄는 동안의 손잡이 위치. 결과는 놓는 순간(change)에만 바꾼다 — 그룹이 크고 기록이 장문이면
// 끄는 동안 칸마다 목록을 다시 그리는 비용을 감당할 수 없다고 보고 최악에 맞춘다. 눈금 글자는 손잡이를 따라간다.
const sliderPos = ref(threshold.value)
const runPos = ref(runMin.value)
watch(threshold, v => { sliderPos.value = v })
watch(runMin, v => { runPos.value = v })
function commitThreshold(v) { sliderPos.value = v; threshold.value = v }
function commitRun(v) { runPos.value = v; runMin.value = v }
// 두 슬라이더를 같은 꼴로 그리기 위한 표. 순서가 곧 화면 순서다.
// ⓘ 설명: 늘 보이는 문장 대신 물어볼 때만(마우스를 올리거나 키보드로 초점을 줄 때) 한 줄씩 보인다.
const openHelp = ref(null) // 펼친 도움말의 기준 key(하나만)
const HELP = {
  pct: '두 기록에 같은 표현이 얼마나 많은지입니다. 포함도와 코사인 중 하나라도 기준을 넘으면 보입니다.',
  run: '똑같은 글이 몇 어절 이어지는지입니다. 긴 기록 속에 한 문장을 그대로 가져온 경우를 잡습니다.',
  score: '포함도: 짧은 기록이 긴 기록에 얼마나 들어 있는지',
  cos: '코사인: 두 기록에 쓰인 표현이 전체적으로 얼마나 유사한지',
  runCol: '연속: 두 기록에서 똑같이 이어지는 가장 긴 구간의 어절 수',
}
const SLIDERS = computed(() => [
  {key: 'pct', label: '유사도 기준', help: HELP.pct, steps: THRESHOLD_STEPS, step: 10, pos: sliderPos.value, suffix: '%',
    input: v => { sliderPos.value = v }, commit: commitThreshold},
  {key: 'run', label: '연속 일치 기준', help: HELP.run, steps: RUN_STEPS, step: 1, pos: runPos.value, suffix: '어절',
    input: v => { runPos.value = v }, commit: commitRun},
])
const tab = ref('groups')

// ── 결과 ─────────────────────────────────────────────
// 결과를 만든 요청의 단위·모아 비교 여부는 결과와 함께 스토어가 들고 있다 — 결과를 본 채 Step 1·2로 돌아가 선택을 바꿔도 이 화면은 그대로여야 한다.
const resultUnit = computed(() => sim.reportUnit ?? SIMILARITY_DEFAULTS.unit)
const resultPooled = computed(() => sim.reportPooled)
const report = computed(() => sim.report)

// 학생이 활동마다 한 기록씩이라, 모아 비교하면 같은 학생이 한 그룹에 둘 이상 나온다. 기록 하나의 열쇠는 (학생, 활동)이다.
const entryKey = e => `${e.student.id}|${e.parts[0]?.activity_id ?? 0}`
const whoNo = s => `${s.grade}학년 ${s.class_num}반 ${s.number}번`
// 왼쪽 목록은 폭이 고정이라 학번 줄과 이름 줄로 늘 나눈다. 모아 비교하면 이름 줄에 활동 이름을 덧붙여 같은 학생의 두 기록을 구분한다.
const whoName = e => resultPooled.value && e.parts[0] ? `${e.student.name} · ${e.parts[0].activity_name}` : e.student.name
const fullLabel = e => `${whoNo(e.student)} ${whoName(e)}`

// 범위 제목과 기록 옆 위치 문구(services/similarityPlace.ts).
const placeOf = scope => scopePlace(scope, resultUnit.value, resultPooled.value)
const recordPlace = (scope, e) => entryPlace(scope, e, resultUnit.value, resultPooled.value)

// 기준을 바꾸면 계산 없이 즉시 거른다(services/similarityFilter.ts).
const groups = computed(() => filterGroups(report.value?.scopes ?? [], threshold.value, runMin.value, entryKey))

// 왼쪽 목록은 검증 범위마다 제목을 달고 그 아래에 그룹을 놓는다.
// 그룹은 그 범위 안에서만 만들어지므로 제목이 곧 "무엇끼리 비교했나"다.
const scopes = computed(() => {
  const out = []
  groups.value.forEach((g, gi) => {
    let s = out.find(x => x.scope.id === g.scope.id)
    if (!s) out.push(s = {scope: g.scope, items: []})
    s.items.push({g, gi, n: s.items.length + 1})
  })
  return out
})
const groupNo = computed(() => scopes.value.flatMap(s => s.items).find(it => it.gi === shownGroup.value)?.n ?? 1)
// 왼쪽 목록(그룹·표현)을 접으면 결과를 한 열로 넓게 쓴다. 두 탭이 함께 쓴다.
const listCollapsed = ref(false)
const selectedGroup = ref(0)
// 고른 그룹은 범위와 대표로 기억한다(순번만 기억하면 기준을 바꿀 때 다른 활동의 그룹으로 바뀐다).
// 그 그룹이 걸러져 사라지면 순번으로 대신한다. 머리줄·목록 표시·이전/다음이 모두 shownGroup을 쓴다.
const pickedGroup = ref('')
const groupKey = g => `${g.scope.id}|${entryKey(g.rep)}`
const shownGroup = computed(() => {
  const at = groups.value.findIndex(g => groupKey(g) === pickedGroup.value)
  return at >= 0 ? at : Math.min(selectedGroup.value, groups.value.length - 1)
})
function pickGroup(gi) {
  selectedGroup.value = gi
  pickedGroup.value = groupKey(groups.value[gi])
}
const current = computed(() => groups.value[shownGroup.value] ?? null)
// 오른쪽에 펼칠 기록: 대표 + 기준 이상인 학생 전부(유사도 높은 순)
const currentEntries = computed(() => {
  const g = current.value
  if (!g) return []
  // 대표의 강조는 그룹 전원과 맞춘 것이다. 기준에 걸러져 안 보이는 학생과만 겹친 구간은 칠하지 않는다
  // — 칠하면 아래 어느 기록에도 없는 구간이 강조된 것처럼 보인다.
  const shown = new Set(g.members.flatMap(m => m.parts.flatMap(p => p.segs.map(s => s.cluster))))
  const repParts = g.rep.parts.map(p => ({...p, segs: p.segs.map(s => (s.cluster == null || shown.has(s.cluster) ? s : {...s, cluster: null}))}))
  return [{...g.rep, parts: repParts, isRep: true}, ...g.members]
})

// ── 반복 표현 ───────────────────────────────────
// 표현 하나를 고르면 그 표현이 든 기록을 전부 나열하고, 기록 안에서 그 표현만 노랑으로 칠한다.
// 같은 표현이 여러 범위에서 나오면 한 줄로 합친다(기록마다 어느 범위인지 적는다). 인원은 서로 다른 학생 수다.
const phrases = computed(() => {
  const byText = new Map()
  for (const sc of report.value?.scopes ?? []) for (const p of sc.phrases) {
    // 범위마다 첫 기록의 원문을 쓰므로 부호·대소문자만 다른 같은 표현이 올 수 있다(Rust는 같게 본다).
    const key = p.text.toLowerCase().split(/\s+/).map(w => w.replace(/^[\p{P}\p{S}]+|[\p{P}\p{S}]+$/gu, '')).filter(Boolean).join(' ')
    let row = byText.get(key)
    if (!row) byText.set(key, row = {text: p.text, recs: []})
    for (const r of p.records) row.recs.push({...r, scope: sc, variant: null})
    for (const r of p.variants ?? []) row.recs.push({...r, scope: sc})
  }
  // 변형(조금 바꿔 쓴 기록)은 그대로 쓴 기록 뒤에 두고, 변형마다 쓴 학생 수를 센다.
  const people = recs => new Set(recs.map(r => r.student.id)).size
  return [...byText.values()]
      .map(p => {
        const recs = [...p.recs.filter(r => r.variant == null), ...p.recs.filter(r => r.variant != null)]
        const byVar = new Map()
        for (const r of recs) if (r.variant != null) (byVar.get(r.variant) ?? byVar.set(r.variant, []).get(r.variant)).push(r)
        const variants = [...byVar].map(([text, rs]) => ({text, people: people(rs)})).sort((a, b) => b.people - a.people)
        return {...p, recs, variants, exactPeople: people(recs.filter(r => r.variant == null)), people: people(recs)}
      })
      .sort((a, b) => b.people - a.people || b.recs.length - a.recs.length)
})
const selectedPhrase = ref(0)
const shownPhrase = computed(() => Math.min(selectedPhrase.value, phrases.value.length - 1))
const currentPhrase = computed(() => phrases.value[shownPhrase.value] ?? null)

// 목록에서 고르면 오른쪽 카드의 맨 위로 스크롤한다. 여백은 .sim-panel의 scroll-margin-top이 맡는다.
const groupPanel = ref(null)
const phrasePanel = ref(null)
async function revealPanel(behavior = 'smooth') {
  await nextTick()
  const el = tab.value === 'groups' ? groupPanel.value : phrasePanel.value
  el?.scrollIntoView({block: 'start', behavior})
}

// 목록을 접은 동안에도 다음 그룹·표현으로 넘어갈 수 있게 목록에 보이는 순서대로 앞뒤를 고른다.
const pager = computed(() => {
  const inGroups = tab.value === 'groups'
  const order = inGroups ? scopes.value.flatMap(s => s.items.map(it => it.gi)) : phrases.value.map((_, i) => i)
  const pick = inGroups ? pickGroup : i => { selectedPhrase.value = i }
  const at = Math.max(order.indexOf(inGroups ? shownGroup.value : shownPhrase.value), 0)
  const go = async step => {
    if (at + step < 0 || at + step >= order.length) return
    pick(order[at + step])
    // 긴 항목의 아래쪽에서 키보드로 넘기면 짧은 항목이 화면 위로 벗어난다. 머리가 안 보일 때만 끌어온다.
    await nextTick()
    const panel = inGroups ? groupPanel.value : phrasePanel.value
    const view = panel?.closest('.page-body')?.getBoundingClientRect().top ?? 0
    // 내용이 짧아지며 스크롤이 당겨지면 WebKit이 부드러운 스크롤을 끊는다. 여기서는 바로 옮긴다.
    if (panel?.getBoundingClientRect().top < view) revealPanel('auto')
  }
  return {at, total: order.length, go}
})

// ── 비슷한 구간끼리 같은 색 ──────────────────────────
// 같은 구간은 Rust가 같은 묶음 번호(cluster)를 준다. 색은 기록 화면 미리보기 열의 활동 색(act-hl-0~11)을 빌려 쓴다.
// 고른 그룹 안에서 번호를 나타난 순서대로 0부터 다시 매기고, 묶음이 색 수보다 많으면 색이 겹쳐 오히려 헷갈리므로 전부 노랑으로 돌아간다.
const HL_COLORS = 12
const markIndex = computed(() => {
  const map = new Map()
  for (const e of currentEntries.value) for (const p of e.parts) for (const s of p.segs)
    if (s.cluster != null && !map.has(s.cluster)) map.set(s.cluster, map.size)
  return map
})
function markClass(s) {
  const map = markIndex.value
  return map.size > HL_COLORS ? 'sim-mark' : `sim-mark-c act-hl-${map.get(s.cluster) ?? 0}`
}

// ── 기록에서 열기 ───────────────────────────────────
// 영역 선택·셀 이동은 기록 화면이 한다. 여기서는 열 셀을 스토어에 맡기고 화면만 옮긴다.
const emit = defineEmits(['navigate'])
function openCell(student, activityId, areaId) {
  openInRecord({areaId, activityId, studentId: student.id},
      areaStore.requestOpenCell, screen => emit('navigate', screen))
}

// ── 두 학생 비교(diff) ──────────────────────────────
// 그룹 안에서 아무 두 기록을 체크하면, 둘 중 뒤에 있는 기록 바로 아래에 차이를 펼친다.
// 셋째를 체크하면 가장 먼저 체크한 기록이 빠진다(항상 최대 둘). 차이는 Rust(diff_records)가 계산한다.
const compare = ref([])
// 기준을 바꾸면 같은 그룹도 새 객체가 된다. 그룹이 바뀔 때만 비우고, 걸러져 안 보이는 기록은 체크에서 뺀다.
watch([() => (current.value ? groupKey(current.value) : ''), resultUnit], () => { compare.value = [] })
watch(currentEntries, entries => {
  const shown = new Set(entries.map(entryKey))
  if (compare.value.some(k => !shown.has(k))) compare.value = compare.value.filter(k => shown.has(k))
})
function toggleCompare(key) {
  const c = compare.value
  compare.value = c.includes(key) ? c.filter(k => k !== key) : [...c, key].slice(-2)
}
const comparePair = computed(() => {
  if (compare.value.length !== 2) return null
  // 화면 순서대로 A(위)·B(아래)
  const [a, b] = currentEntries.value.filter(e => compare.value.includes(entryKey(e)))
  return a && b ? {a, b} : null
})
const diffAfter = computed(() => comparePair.value ? entryKey(comparePair.value.b) : null)
const plain = p => p.segs.map(s => s.text).join('')
// 비교한 글 그대로(영역 단위면 활동 문장을 합친 글) 한 번에 차이를 낸다.
const joined = e => e.parts.map(plain).join(' ')
const diffOps = ref([])
const diffLoading = ref(false)
const diffError = ref('')
let diffSeq = 0
watch(() => comparePair.value ? `${entryKey(comparePair.value.a)}#${entryKey(comparePair.value.b)}` : '', async () => {
  const seq = ++diffSeq
  const pr = comparePair.value
  diffOps.value = []
  diffError.value = ''
  diffLoading.value = !!pr
  if (!pr) return
  try {
    const ops = await sim.diff(joined(pr.a), joined(pr.b))
    if (seq === diffSeq) diffOps.value = ops
  } catch (e) {
    if (seq === diffSeq) diffError.value = '두 기록을 대조하지 못했습니다: ' + String(e)
  } finally {
    if (seq === diffSeq) diffLoading.value = false
  }
})

// ── Excel 내보내기 ─────────────────────────────────
// 화면에 보이는(기준을 넘은) 그룹만 내보낸다.
const exporting = ref(false)
const exportError = ref('')
const exportNotice = ref('')
async function exportExcel() {
  exportError.value = ''
  exportNotice.value = ''
  exporting.value = true
  try {
    const withPlace = (scope, e) => ({...e, place: recordPlace(scope, e)})
    const list = scopes.value.flatMap(s => s.items.map(({g, n}) => ({
      place: placeOf(s.scope), n,
      rep: withPlace(s.scope, g.rep),
      members: g.members.map(m => withPlace(s.scope, m)),
    })))
    // 같은 이름은 덮어쓰지 않으므로(#55) 이름에 시각을 붙인다.
    const now = new Date()
    const pad = n => String(n).padStart(2, '0')
    const stamp = `${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}_${pad(now.getHours())}${pad(now.getMinutes())}`
    const path = await exportSimilarity(list, `유사도검증결과_${stamp}.xlsx`, fileStore.writeBytesFile)
    if (path) exportNotice.value = `저장했습니다: ${splitPath(path).name}`
  } catch (e) {
    exportError.value = '엑셀로 내보내지 못했습니다: ' + String(e)
  } finally {
    exporting.value = false
    dropIfStale()
  }
}

// 사용자가 직접 돌아가면 지난 내보내기 안내는 비운다(낡음으로 돌려진 때는 남긴다).
function goBack() {
  exportError.value = ''
  exportNotice.value = ''
  step.value = Math.max(1, step.value - 1)
}

// 이 화면은 KeepAlive로 남는다(WorkspaceView). 다른 화면에 다녀와도 결과가 그대로이고,
// 실제로 사라지는 때는 작업 화면을 떠날 때(파일을 닫거나 바꿀 때)뿐이다 — 그때 이전 파일의 결과를 지운다.
onBeforeUnmount(() => sim.reset())
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title">문장 유사도 검증(Similarity Check)</h2>
        <p class="page-desc">같은 영역·활동 안에서 학생 간에 비슷한 문장과 반복되는 표현을 찾습니다.</p>
      </div>
    </div>

    <WizardLayout
        :stepCount="3"
        :currentStep="step"
        :canGoNext="step === 1"
        :isNavigating="false"
        :busy="sim.loading || exporting"
        :showFooter="true"
        @prev="goBack"
        @next="step = 2"
    >
      <!-- ─── Step 1: 검증 단위 ─────────────────────── -->
      <div v-if="step === 1" class="flex flex-col gap-8">
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 검증 단위 선택</h3>
          <p class="text-base text-ink-4 m-0">무엇끼리 비교할지 선택하세요.</p>
        </div>
        <div class="grid grid-cols-2 gap-3">
          <UiChoiceCard v-model="unit" value="area" name="sim-unit" class="sim-unit-card"
                        title="영역 단위" desc="학생마다 영역의 모든 활동 문장을 한 문장으로 합쳐 비교합니다"/>
          <UiChoiceCard v-model="unit" value="activity" name="sim-unit" class="sim-unit-card"
                        title="활동 단위" desc="같은 활동의 문장끼리 비교합니다. 내 과목·수행평가만 검증할 때 씁니다"/>
        </div>
      </div>

      <!-- ─── Step 2: 검증 범위 ─────────────────────── -->
      <div v-if="step === 2" class="flex flex-col gap-8">
        <div class="-mb-2">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 검증 범위 선택</h3>
          <p class="text-base text-ink-4 m-0">
            {{ unit === 'area' ? '검증할 영역을 선택하세요. 같은 영역에 배정된 학생끼리 비교합니다.' : '검증할 활동을 선택하세요. 그 활동에 문장이 적힌 모든 학생끼리 비교합니다.' }}
          </p>
        </div>

        <section class="flex flex-col gap-3">
          <div class="grid grid-cols-2 gap-3">
            <UiChoiceCard v-model="scopeMode" value="all" name="sim-scope"
                          :title="unit === 'area' ? '전체 영역' : '전체 활동'"
                          :desc="unit === 'area' ? '모든 영역을 영역마다 따로 검증합니다' : '모든 활동을 활동마다 따로 검증합니다'"/>
            <UiChoiceCard v-model="scopeMode" value="specific" name="sim-scope"
                          :title="unit === 'area' ? '특정 영역' : '특정 활동'"
                          :desc="unit === 'area' ? '검증할 영역을 아래에서 하나 이상 선택합니다' : '검증할 활동을 아래에서 하나 이상 선택합니다'"/>
          </div>
          <div v-if="loadError" role="alert" class="msg-error">{{ loadError }}</div>

          <!-- 영역·활동 모두 같은 꼴: 이름 검색 + 모두 선택/해제, 그 아래 체크 카드 -->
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

          <p v-if="scopeMode === 'specific'" class="text-base m-0" :class="selectedCount ? 'text-ink-5' : 'text-amber'">
            {{ selectedCount ? `${selectedCount}개 ${unit === 'area' ? '영역' : '활동'} 선택됨` : `검증할 ${unit === 'area' ? '영역' : '활동'}을 하나 이상 선택하세요.` }}
          </p>
        </section>

        <!-- 비교 방식: 활동 단위에만 있다. 영역 단위는 영역마다 따로 비교하는 것뿐이다. -->
        <section v-if="unit === 'activity'" class="flex flex-col gap-3">
          <h4 class="text-base font-semibold text-ink m-0">비교 방식</h4>
          <div class="grid grid-cols-2 gap-3">
            <UiChoiceCard v-model="pool" value="separate" name="sim-pool"
                          title="활동마다 따로" desc="같은 활동의 기록끼리만 비교합니다"/>
            <UiChoiceCard v-model="pool" value="pooled" name="sim-pool"
                          title="선택한 활동 전체 함께" desc="선택한 활동의 기록을 모두 모아 서로 비교합니다. 다른 활동에 옮겨 쓴 문장도 찾습니다"/>
          </div>
        </section>

        <div v-if="staleNotice" role="status" class="msg-error">{{ staleNotice }}</div>
        <p v-if="exportError" role="alert" class="msg-error m-0">{{ exportError }}</p>
        <p v-if="exportNotice" role="status" class="msg-success m-0">{{ exportNotice }}</p>
        <div v-if="sim.error" role="alert" class="msg-error">{{ sim.error }}</div>

      </div>

      <!-- ─── Step 3: 결과 ───────────────────────────── -->
      <div v-if="step === 3" class="flex flex-col gap-5">
        <div class="-mb-1">
          <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 3. 검증 결과</h3>
          <p class="text-base text-ink-4 m-0">
            {{ resultUnit === 'area' ? '영역 단위' : (resultPooled ? '활동 단위(함께 비교)' : '활동 단위') }}
            · 학생 {{ report?.student_count ?? 0 }}명 · 기록 {{ report?.record_count ?? 0 }}개 비교
          </p>
        </div>
        <p v-if="report?.truncated" role="alert" class="msg-warning m-0">결과가 너무 많아 일부 그룹만 보여 줍니다(전체에서 비슷한 정도가 높은 그룹부터). 범위를 좁혀 다시 검증해 보세요.</p>
        <p v-if="exportError" role="alert" class="msg-error m-0">{{ exportError }}</p>
        <p v-if="exportNotice" role="status" class="msg-success m-0">{{ exportNotice }}</p>

        <!-- 기준: 10% 단위 눈금 슬라이더. 바꾸면 즉시 거른다(다시 계산하지 않는다). -->
        <!-- 두 기준을 같은 꼴로: 이름 칸 폭을 고정해 두 슬라이더의 시작·끝이 세로로 맞는다 -->
        <section class="card px-5 py-4 flex flex-col gap-4">
          <div v-for="s in SLIDERS" :key="s.key" class="flex flex-wrap items-center gap-4">
            <span class="sim-crit-label text-base font-semibold text-ink-2">{{ s.label }}<button type="button" class="sim-info" :aria-expanded="openHelp === s.key" :aria-controls="`sim-help-${s.key}`"
                    :aria-label="`${s.label} 도움말`" @click="openHelp = openHelp === s.key ? null : s.key"><Info :size="16" aria-hidden="true"/></button></span>
            <div class="flex-1 min-w-[240px] flex flex-col gap-1 pr-3">
              <input :value="s.pos" @input="s.input(+$event.target.value)" @change="s.commit(+$event.target.value)" type="range"
                     :min="s.steps[0]" :max="s.steps.at(-1)" :step="s.step"
                     :list="`sim-ticks-${s.key}`" class="sim-range w-full" :aria-label="s.label">
              <datalist :id="`sim-ticks-${s.key}`"><option v-for="t in s.steps" :key="t" :value="t"/></datalist>
              <!-- 눈금 글자: 슬라이더 양 끝(손잡이 중심)에 맞춰 고르게 놓는다 -->
              <div class="sim-ticks">
                <button v-for="t in s.steps" :key="t" type="button" class="sim-tick" :class="{'is-on': t === s.pos}" @click="s.commit(t)">{{ t }}{{ s.suffix }}</button>
              </div>
            </div>
            <!-- (i)를 누르면 그 기준 아래에 한 줄 전체 폭으로 펼친다. 다시 누르면 닫힌다. -->
            <p v-if="openHelp === s.key" :id="`sim-help-${s.key}`" class="sim-help basis-full m-0 text-base">{{ s.help }}</p>
          </div>
        </section>

        <div class="flex gap-2">
          <button type="button" class="btn-secondary hidden lg:inline-flex items-center gap-2" :aria-expanded="!listCollapsed"
                  @click="listCollapsed = !listCollapsed">
            <component :is="listCollapsed ? PanelLeftOpen : PanelLeftClose" :size="18" aria-hidden="true"/>
            {{ listCollapsed ? '목록 펴기' : '목록 접기' }}
          </button>
          <div class="flex gap-2" role="tablist">
            <button type="button" role="tab" class="sim-tab" :class="{'is-on': tab === 'groups'}" :aria-selected="tab === 'groups'" @click="tab = 'groups'">
              비슷한 문장 <span class="tabular-nums">{{ groups.length }}그룹</span>
            </button>
            <button type="button" role="tab" class="sim-tab" :class="{'is-on': tab === 'phrases'}" :aria-selected="tab === 'phrases'" @click="tab = 'phrases'">
              반복 표현 <span class="tabular-nums">{{ phrases.length }}개</span>
            </button>
          </div>
        </div>

        <!-- 비슷한 문장: 왼쪽 그룹 목록(이름·점수만이라 폭 고정), 오른쪽 고른 그룹의 기록 전부(남은 폭 전부).
             기록은 장문이라 넓은 화면에서는 두 열로 놓아 대표와 나란히 읽게 한다. -->
        <div v-if="tab === 'groups'" class="grid grid-cols-1 gap-5 items-start" :class="listCollapsed ? 'lg:min-h-screen' : 'lg:grid-cols-[380px_minmax(0,1fr)]'">
          <div v-if="!groups.length" class="empty-state lg:col-span-2">
            <Blend :size="40" class="text-green/40"/>
            <p class="text-lg font-semibold text-green m-0">기준 이상인 비슷한 문장이 없습니다</p>
          </div>
          <div v-else class="flex flex-col gap-5" :class="{'lg:hidden': listCollapsed}">
           <div v-for="s in scopes" :key="s.scope.id" class="flex flex-col gap-2">
            <!-- 범위 제목: 이 아래 그룹은 모두 이 활동(영역) 안에서만 비교한 결과다 -->
            <h4 class="text-base font-semibold text-ink m-0 flex items-baseline gap-2">
              {{ placeOf(s.scope) }}
              <span class="font-normal text-ink-5 tabular-nums">{{ s.items.length }}그룹</span>
            </h4>
            <section v-for="{g, gi, n} in s.items" :key="gi" class="card overflow-hidden"
                     :class="{'sim-group-on': gi === shownGroup}">
              <div class="px-4 py-3 border-b border-line flex items-center justify-between gap-3 bg-base">
                <span class="text-base font-semibold text-ink-2 truncate flex-1 min-w-0">그룹 {{ n }} <span class="font-normal text-ink-5 tabular-nums">· {{ g.members.length + 1 }}명</span></span>
                <!-- 아래 학생 줄의 세 점수 열 머리 -->
                <span class="sim-pair text-base text-ink-5">
                  <span class="sim-col" :title="HELP.score">포함도</span><span class="sim-col" :title="HELP.cos">코사인</span><span class="sim-col sim-col--run" :title="HELP.runCol">연속</span>
                </span>
              </div>
              <!-- 묶음 전체가 한 단추: 누르면 오른쪽에 묶음의 문장을 전부 펼친다 -->
              <button type="button" class="sim-group-btn" :aria-pressed="gi === shownGroup" @click="pickGroup(gi); revealPanel()">
                <span class="sim-row">
                  <!-- 이름은 모든 줄에서 같은 왼쪽 선에서 시작하고, 대표 배지는 점수 자리(오른쪽)에 둔다 -->
                  <span class="sim-who"><span class="text-ink-4">{{ whoNo(g.rep.student) }}</span><span>{{ whoName(g.rep) }}</span></span>
                  <!-- 대표 배지는 점수 세 열 자리를 차지하고 첫 열(포함도)의 왼쪽 선에서 시작한다 -->
                  <span class="sim-pair"><span class="sim-rep-slot"><span class="badge badge--blue">대표</span></span></span>
                </span>
                <span v-for="m in g.members" :key="entryKey(m)" class="sim-row">
                  <span class="sim-who"><span class="text-ink-4">{{ whoNo(m.student) }}</span><span>{{ whoName(m) }}</span></span>
                  <span class="sim-pair tabular-nums" :title="`포함도 ${m.overlap}% · 코사인 ${m.cosine}% · 연속 일치 ${m.run}어절`">
                    <span class="sim-score">{{ m.overlap }}%</span>
                    <span class="sim-score sim-score--2">{{ m.cosine }}%</span>
                    <span class="sim-score sim-score--2 sim-col--run">{{ m.run }}어절</span>
                  </span>
                </span>
              </button>
            </section>
           </div>
          </div>

          <!-- 고른 묶음의 문장 전부: 대표 먼저, 그다음 유사도 높은 순. 겹친 구간 강조, 셀로 이동 -->
          <section v-if="current" ref="groupPanel" class="card sim-panel flex flex-col">
            <div class="px-5 py-3 flex items-center justify-between gap-3 bg-base">
              <span class="text-base font-semibold text-ink-2 truncate">{{ placeOf(current.scope) }} · 그룹 {{ groupNo }}</span>
              <span class="flex items-center gap-4 shrink-0 text-base text-ink-4">
                <span class="text-base text-ink-4 tabular-nums whitespace-nowrap shrink-0">비슷한 문장 {{ currentEntries.length }}개</span>
                <span v-if="listCollapsed" class="hidden lg:flex items-center gap-2">
                  <button type="button" class="btn-secondary sim-pager-btn" aria-label="이전 그룹" :aria-disabled="pager.at === 0" @click="pager.go(-1)"><ChevronLeft :size="18" aria-hidden="true"/></button>
                  <span class="tabular-nums" aria-live="polite">{{ pager.at + 1 }} / {{ pager.total }}</span>
                  <button type="button" class="btn-secondary sim-pager-btn" aria-label="다음 그룹" :aria-disabled="pager.at >= pager.total - 1" @click="pager.go(1)"><ChevronRight :size="18" aria-hidden="true"/></button>
                </span>
              </span>
            </div>
            <div class="sim-entries">
            <template v-for="e in currentEntries" :key="entryKey(e)">
            <article class="@container sim-entry px-5 py-4 flex flex-col gap-2" :class="{'sim-entry-picked': compare.includes(entryKey(e))}">
              <div class="flex flex-col items-start gap-1 @2xl:flex-row @2xl:items-center @2xl:gap-3">
                <!-- 체크박스·배지·이름 전체가 한 label: 이름을 눌러도 체크된다 -->
                <label class="flex items-center gap-3 w-full @2xl:w-auto @2xl:flex-1 min-w-0 cursor-pointer" title="두 기록을 체크하면 차이를 보여 줍니다">
                  <input type="checkbox" class="shrink-0 size-4 accent-blue cursor-pointer" :checked="compare.includes(entryKey(e))"
                         @change="toggleCompare(entryKey(e))">
                  <span v-if="e.isRep" class="badge badge--blue shrink-0">대표</span>
                  <span class="text-base font-semibold text-ink-2 min-w-0">{{ whoNo(e.student) }} {{ e.student.name }}</span>
                  <!-- 모아 비교하면 한 그룹에 여러 활동의 기록이 섞이므로 기록마다 어느 활동의 것인지 적는다 -->
                  <span v-if="resultPooled" class="text-base text-ink-4 min-w-0">{{ recordPlace(current.scope, e) }}</span>
                </label>
                <span v-if="!e.isRep" class="text-base text-ink-4 tabular-nums @2xl:whitespace-nowrap @2xl:shrink-0">
                  포함도 <b class="sim-num">{{ e.overlap }}%</b> · 코사인 <b class="sim-num">{{ e.cosine }}%</b> · 연속 일치 <b class="sim-num">{{ e.run }}어절</b> · 중복 {{ e.overlap_chars }}자
                </span>
              </div>
              <!-- 한 덩어리 글: 영역 단위는 활동 문장을 합친 글로 비교하므로 화면도 합친 그대로 잇는다.
                   활동마다 첫머리에 영역마다 "영역 · 활동" 단추를 두고, 누르면 그 영역의 기록 화면에서 그 활동 셀을 연다. -->
              <p class="text-base text-ink-2 leading-relaxed m-0">
                <template v-for="(p, pi) in e.parts" :key="p.activity_id">
                  <template v-if="pi > 0">{{ ' ' }}</template>
                  <button v-for="area in cellTargets(e.student.areas)" :key="area.id" type="button"
                          class="act-jump act-jump--wrap act-jump--inline"
                          :disabled="area.id == null"
                          :title="openCellTitle(area.id, cellLabel(area, p.activity_name))"
                          @click="openCell(e.student, p.activity_id, area.id)"><span class="act-jump-name">{{ cellLabel(area, p.activity_name) }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button>
                  <template v-for="(s, k) in p.segs" :key="k"><mark v-if="s.cluster != null" :class="markClass(s)">{{ s.text }}</mark><template v-else>{{ s.text }}</template></template>
                </template>
              </p>
            </article>
            <!-- 두 기록을 체크하면 뒤쪽 기록 바로 아래, 한 줄 전체 폭으로 차이를 펼친다 -->
            <section v-if="diffAfter === entryKey(e)" class="sim-diff px-5 py-4 flex flex-col gap-3" aria-live="polite">
              <div class="flex items-center gap-3">
                <span class="text-base font-semibold text-ink-2 flex-1">두 기록 대조</span>
                <button type="button" class="btn-secondary" @click="compare = []">닫기</button>
              </div>
              <!-- 2열 대조: 왼쪽은 A의 원문, 오른쪽은 B의 원문. 각자 상대에게 없는 부분만 칠한다(A=빨강, B=초록).
                   한 줄에 섞어 쓰지 않으므로 두 학생이 실제로 쓴 글이 그대로 남는다. -->
              <div class="sim-diff-cols">
                <div v-for="side in [{who: fullLabel(comparePair.a), k: 'a', cls: 'sim-del'}, {who: fullLabel(comparePair.b), k: 'b', cls: 'sim-ins'}]"
                     :key="side.k" class="flex flex-col gap-2 min-w-0">
                  <span class="text-base font-semibold text-ink-3"><span :class="`sim-swatch sim-swatch--${side.k}`" aria-hidden="true"></span>{{ side.who }}에만 있는 부분</span>
                  <p class="text-base text-ink-2 leading-relaxed m-0">
                    <template v-for="(o, k) in diffOps" :key="k"><span v-if="o.kind === side.k" :class="side.cls">{{ o.text }}</span><template v-else-if="o.kind === 'same'">{{ o.text }}</template></template>
                  </p>
                </div>
              </div>
              <p v-if="diffLoading" class="text-base text-ink-4 m-0 flex items-center gap-2"><Loader2 :size="16" class="animate-spin"/>대조하는 중...</p>
              <p v-if="diffError" role="alert" class="msg-error m-0">{{ diffError }}</p>
            </section>
            </template>
            </div>
          </section>
        </div>

        <!-- 반복 표현 -->
        <!-- 왼쪽 표현 목록(누르면 고름), 오른쪽 그 표현이 든 기록 전부(그 표현만 노랑) — 비슷한 문장 탭과 같은 짜임 -->
        <div v-else class="grid grid-cols-1 gap-5 items-start" :class="listCollapsed ? 'lg:min-h-screen' : 'lg:grid-cols-[380px_minmax(0,1fr)]'">
          <div v-if="!phrases.length" class="empty-state lg:col-span-2">
            <Blend :size="40" class="text-green/40"/>
            <p class="text-lg font-semibold text-green m-0">여러 학생에게 반복된 표현이 없습니다</p>
          </div>
          <div v-else class="card overflow-hidden" :class="{'lg:hidden': listCollapsed}">
            <button v-for="(p, pi) in phrases" :key="p.text" type="button" class="sim-group-btn sim-phrase-row"
                    :aria-pressed="pi === shownPhrase" @click="selectedPhrase = pi; revealPanel()">
              <span class="flex-1 min-w-0 flex items-center gap-2">
                <span class="text-base text-ink-2 min-w-0">{{ p.text }}</span>
                <span v-if="p.variants.length" class="badge badge--amber shrink-0">부분 일치 {{ p.variants.length }}</span>
              </span>
              <span class="text-base text-ink-4 tabular-nums whitespace-nowrap shrink-0">{{ p.people }}명</span>
            </button>
          </div>
          <!-- 목록을 접으면 페이지 높이를 잡아 주는 것이 없어, 짧은 항목으로 넘어갈 때 스크롤이 위로 당겨진다. 최소 높이는 카드가 아니라 바깥에 준다(카드에 주면 빈 여백이 생긴다). -->
          <section v-if="currentPhrase" ref="phrasePanel" class="card sim-panel flex flex-col">
            <div class="px-5 py-3 flex items-center justify-between gap-3 bg-base">
              <span class="text-base font-semibold text-ink-2 min-w-0"><mark class="sim-mark">{{ currentPhrase.text }}</mark></span>
              <span class="flex items-center gap-4 shrink-0 text-base text-ink-4">
                <span class="text-base text-ink-4 tabular-nums whitespace-nowrap shrink-0">{{ currentPhrase.people }}명</span>
                <span v-if="listCollapsed" class="hidden lg:flex items-center gap-2">
                  <button type="button" class="btn-secondary sim-pager-btn" aria-label="이전 표현" :aria-disabled="pager.at === 0" @click="pager.go(-1)"><ChevronLeft :size="18" aria-hidden="true"/></button>
                  <span class="tabular-nums" aria-live="polite">{{ pager.at + 1 }} / {{ pager.total }}</span>
                  <button type="button" class="btn-secondary sim-pager-btn" aria-label="다음 표현" :aria-disabled="pager.at >= pager.total - 1" @click="pager.go(1)"><ChevronRight :size="18" aria-hidden="true"/></button>
                </span>
              </span>
            </div>
            <!-- 변형이 있으면 그대로 쓴 인원과 변형별 인원을 나눠 적는다. 변형은 점선 밑줄로 기록 속 강조와 짝을 맞춘다. -->
            <ul v-if="currentPhrase.variants.length" class="list-none m-0 px-5 pb-3 flex flex-col gap-1 bg-base text-base text-ink-4">
              <li><b class="font-semibold text-ink-2">완전 일치</b> · <span class="tabular-nums">{{ currentPhrase.exactPeople }}명</span></li>
              <li v-for="v in currentPhrase.variants" :key="v.text"><b class="font-semibold text-ink-2">부분 일치</b> · <span class="tabular-nums">{{ v.people }}명</span>: <span class="sim-var-text text-ink-2">{{ v.text }}</span></li>
            </ul>
            <div class="sim-entries">
              <article v-for="r in currentPhrase.recs" :key="r.scope.id + '|' + entryKey(r)" class="sim-entry px-5 py-4 flex flex-col gap-2">
                <div class="flex items-center gap-3">
                  <!-- 한 표현이 여러 활동(영역)에 걸쳐 나오므로 기록마다 어디의 기록인지 적는다 -->
                  <span class="flex-1 min-w-0 flex flex-wrap items-baseline gap-x-2">
                    <span class="text-base font-semibold text-ink-2">{{ whoNo(r.student) }} {{ r.student.name }}</span>
                    <span class="text-base text-ink-4">{{ recordPlace(r.scope, r) }}</span>
                  </span>
                </div>
                <p class="text-base text-ink-2 leading-relaxed m-0">
                  <template v-for="(p, pi) in r.parts" :key="p.activity_id">
                    <template v-if="pi > 0">{{ ' ' }}</template>
                    <button v-for="area in cellTargets(r.student.areas)" :key="area.id" type="button"
                            class="act-jump act-jump--wrap act-jump--inline"
                            :disabled="area.id == null"
                            :title="openCellTitle(area.id, cellLabel(area, p.activity_name))"
                            @click="openCell(r.student, p.activity_id, area.id)"><span class="act-jump-name">{{ cellLabel(area, p.activity_name) }}</span><ExternalLink :size="14" class="shrink-0" aria-hidden="true"/></button>
                    <template v-for="(s, k) in p.segs" :key="k"><mark v-if="s.cluster != null" class="sim-mark" :class="{'sim-mark-var': s.cluster === 1}">{{ s.text }}</mark><template v-else>{{ s.text }}</template></template>
                  </template>
                </p>
              </article>
            </div>
          </section>
        </div>
      </div>
      <!-- 범위 단계: 하단 오른쪽 자리에 검증 시작 -->
      <template v-if="step === 2" #action>
        <button type="button" class="btn-primary" :disabled="searching || !canStart" @click="startSearch">
          <Loader2 v-if="searching" :size="16" class="animate-spin"/>
          <Blend v-else :size="16"/>
          {{ searching ? '검증 중...' : '검증 시작' }}
        </button>
      </template>
      <!-- 결과 단계: 같은 자리에 내보내기(체크리스트 내보내기와 같은 자리) -->
      <template v-else-if="step === 3" #action>
        <button type="button" class="btn-primary" :disabled="exporting || !groups.length" @click="exportExcel">
          <Loader2 v-if="exporting" :size="16" class="animate-spin"/>
          <FileDown v-else :size="16"/>
          {{ exporting ? '내보내는 중...' : 'Excel 내보내기' }}
        </button>
      </template>
    </WizardLayout>
  </div>
</template>

<style scoped>
/* 범위 지정 스타일에서는 @apply가 Tailwind 유틸을 모른다(@reference 없음). 평범한 CSS로 쓴다. */
.sim-tab {
  font-size: 1rem; font-weight: 600; padding: 0.5rem 1rem;
  border-radius: var(--radius-btn); border: 1px solid var(--c-line);
  background: transparent; color: var(--c-ink-4); cursor: pointer; transition: background-color 150ms;
}
.sim-tab:hover { background-color: var(--c-glass-hover); }
.sim-tab.is-on { color: var(--c-blue-2); border-color: var(--c-blue-edge); background-color: color-mix(in srgb, var(--c-blue) 10%, transparent); }
.sim-tab.is-on:hover { background-color: color-mix(in srgb, var(--c-blue) 16%, transparent); }
.sim-group-btn {
  width: 100%; display: flex; flex-direction: column; padding: 0; background: transparent; border: none;
  text-align: left; cursor: pointer; transition: background-color 150ms;
}
.sim-group-btn:hover { background-color: var(--c-glass-hover); }
.sim-group-btn[aria-pressed="true"] { background-color: color-mix(in srgb, var(--c-blue) 10%, transparent); box-shadow: inset 3px 0 0 var(--c-blue); }
/* 선택된 묶음은 위 규칙이 :hover를 덮어 호버가 안 보였다. 선택 상태에서는 파랑을 한 단계 진하게. */
.sim-group-btn[aria-pressed="true"]:hover { background-color: color-mix(in srgb, var(--c-blue) 16%, transparent); }
.sim-row {
  width: 100%; display: flex; align-items: center; gap: 0.75rem; padding: 0.625rem 1rem;
  border-bottom: 1px solid var(--c-line-soft);
}
.sim-row:last-child { border-bottom: none; }
.sim-score { font-size: 1rem; font-weight: 600; width: 3rem; flex-shrink: 0; text-align: left; color: var(--c-syn-ink); }
/* 왼쪽 목록의 두 점수: 포함도(진하게) · 코사인(옅게). 열 머리는 묶음 머리줄의 .sim-col이 맡는다. */
.sim-pair { display: flex; gap: 0.5rem; flex-shrink: 0; }
/* 오른쪽 기록 목록: 좁으면 한 열, 넓으면 두 열. 칸마다 윗선(첫 줄의 윗선이 머리줄 구분선을 겸한다),
 * 두 열일 때는 오른쪽 칸에 왼선. 홀수 개면 마지막 칸 옆은 빈 채로 둔다. */
.sim-entries { display: grid; grid-template-columns: minmax(0, 1fr); }
.sim-panel { container-type: inline-size; scroll-margin-top: 1.5rem; }
.sim-entry { border-top: 1px solid var(--c-line); }
/* 한 칸이 500px 이상 나올 때만 두 열 — 그보다 좁으면 장문이 세로로 길어져 오히려 읽기 어렵다 */
@container (min-width: 1000px) {
  .sim-entries { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .sim-entry:nth-child(even) { border-left: 1px solid var(--c-line); }
}
.sim-entry-picked { background-color: color-mix(in srgb, var(--c-blue) 8%, transparent); }
/* 차이 칸은 두 열이어도 한 줄 전체를 쓴다 */
.sim-diff { grid-column: 1 / -1; border-top: 1px solid var(--c-line); background-color: var(--c-base); }
.sim-diff-cols { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 0 1.5rem; }
.sim-diff-cols > div + div { border-left: 1px solid var(--c-line); padding-left: 1.5rem; }
.sim-del { color: var(--c-red); background-color: color-mix(in srgb, var(--c-red) 14%, transparent); border-radius: 3px; }
.sim-ins { color: var(--c-green); background-color: color-mix(in srgb, var(--c-green) 14%, transparent); border-radius: 3px; }
/* 열 머리 견본은 본문 칠(14% 옅은 배경)이 아니라 글자색 원색으로 채운다 — 옅은 배경은 작은 상자에서 보이지 않는다 */
.sim-swatch { display: inline-block; width: 0.75rem; height: 0.75rem; margin-right: 0.5rem; vertical-align: -1px; border-radius: 3px; }
.sim-swatch--a { background-color: var(--c-red); }
.sim-swatch--b { background-color: var(--c-green); }
/* 합친 글 안의 활동 경계 표시. 글 흐름을 끊지 않게 인라인, 누르면 그 활동 셀로 이동. */
.sim-who { flex: 1; min-width: 0; display: flex; flex-direction: column; font-size: 1rem; line-height: 1.4; color: var(--c-ink-2); }
.sim-who > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.sim-phrase-row { flex-direction: row; align-items: center; gap: 0.75rem; padding: 0.75rem 1rem; border-bottom: 1px solid var(--c-line-soft); }
.sim-phrase-row:last-child { border-bottom: none; }
.sim-col { width: 3rem; text-align: left; white-space: nowrap; }
.sim-col--run { width: 3.75rem; }
/* 세 점수 열 폭의 합(3 + 3 + 3.75rem + 틈 2 × 0.5rem) */
.sim-rep-slot { width: 10.75rem; display: flex; }
/* 두 기준 슬라이더의 이름 칸: 긴 쪽("연속 일치 기준")에 맞춰 고정해 슬라이더 시작선을 맞춘다 */
.sim-info { display: inline-flex; vertical-align: -2px; margin-left: 0.375rem; padding: 0; border: none; background: none; color: var(--c-ink-5); cursor: pointer; border-radius: 999px; }
.sim-info[aria-expanded="true"] { color: var(--c-blue); }
.sim-var-text, .sim-mark-var { text-decoration: underline dashed var(--c-amber, currentColor); text-underline-offset: 3px; text-decoration-thickness: 1.5px; }
.sim-help { padding: 0.625rem 0.875rem; border-radius: var(--radius-btn); background: var(--c-glass-hover); color: var(--c-ink-3); line-height: 1.6; }
.sim-info:hover, .sim-info:focus-visible { color: var(--c-ink-2); outline: none; }
.sim-crit-label { width: 9rem; flex-shrink: 0; white-space: nowrap; }
.sim-score--2 { color: var(--c-ink-4); font-weight: 500; }
.sim-num { font-weight: 600; color: var(--c-syn-ink); }
.sim-group-on { border-color: var(--c-blue-edge); }
/* 겹친 구간: 기본은 노랑(.sim-mark), 묶음별 색은 .sim-mark-c + act-hl-N(배경만 준다) */
.sim-mark, .sim-mark-c { color: inherit; border-radius: 3px; padding: 0 1px; }
.sim-mark { background-color: color-mix(in srgb, var(--c-syn) 30%, transparent); }
.sim-range { accent-color: var(--c-blue); }
/* 손잡이 중심은 양 끝에서 손잡이 반폭(약 8px)만큼 안쪽이다. 눈금 글자도 그 폭 안에서 고르게 둔다. */
.sim-ticks { display: flex; justify-content: space-between; padding: 0 0.5rem; }
.sim-tick {
  width: 0; display: flex; justify-content: center; white-space: nowrap;
  font-size: 1rem; color: var(--c-ink-5); background: none; border: none; cursor: pointer; font-variant-numeric: tabular-nums;
}
.sim-tick.is-on { color: var(--c-blue-2); font-weight: 600; }
/* Step 1의 단위 카드는 이 단계의 유일한 결정이라 넉넉하게 둔다. */
/* 높이는 여백으로만 준다(min-height를 두면 남는 높이가 전부 아래로 몰린다). 위는 제목 줄의 행간만큼 덜어 잉크 기준 위아래를 맞춘다(실측). */
.sim-unit-card { padding: calc(2.25rem - 6px) 1.75rem 2.25rem; }
.sim-unit-card :deep(.ui-choice-body) { gap: 0.625rem; }
.sim-unit-card :deep(.ui-choice-title) { font-size: 1.25rem; }
.sim-pager-btn[aria-disabled="true"], .sim-pager-btn[aria-disabled="true"]:hover { opacity: 0.5; cursor: default; background-color: transparent; }
</style>
