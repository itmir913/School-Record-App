<script setup>
// 목업 — 빠른 시작(이름 미정): 나이스 엑셀 파일 하나 = 영역 하나 + 활동 하나.
// 파일의 학생을 등록·배정하고, 내용이 있는 기록만 가져온다(빈 칸은 건너뛴다).
// 데이터는 고정된 예시이며 저장·파일 읽기는 하지 않는다.
// 구현 때: 파일 놓는 칸은 ImportSection과 같은 모양이므로 공용 클래스로 뺀다.
import {computed, ref} from 'vue'
import {AlertTriangle, ChevronDown, ChevronUp, Download, FileSpreadsheet, X} from '@lucide/vue'
import WizardLayout from '../components/WizardLayout.vue'

const step = ref(1)

// ── 예시 데이터 ───────────────────────────────────────────────
const EXISTING_AREAS = ['자율·자치활동', '수학 2학년 3반']
// 기록 분류는 가져오기 화면과 같다: 신규·변경·동일. 바이트 초과는 분류가 아니라 겹치는 표시다.
const files = ref([
  {key: 'f1', file: '2학년_인공지능기초_세특.xlsx', form: '과목별 세부능력 및 특기사항',
    area: '인공지능 기초', bytes: 1500, activity: '인공지능 기초', activityExists: false,
    classes: '2학년 1반 8명, 2학년 2반 8명', assigned: 16, newStudents: 4,
    renamed: [{who: '2학년 1반 3번', prev: '박서진', name: '정서준'}],
    excluded: '41행(이름 없음)',
    records: {new: 12, changed: 0, same: 0, blank: 4, over: 1},
    samples: [{who: '2학년 1반 6번 · 윤유나', kind: 'new', bytes: 1532, before: '',
      after: '머신러닝 분류 모델을 직접 구현하고 데이터 편향이 결과에 미치는 영향을 분석한 보고서를 작성함. (…이하 생략)'}]},
  {key: 'f2', file: '2학년_확률과통계_세특.xlsx', form: '과목별 세부능력 및 특기사항',
    area: '확률과 통계', bytes: 1500, activity: '확률과 통계', activityExists: true,
    classes: '2학년 1반 8명', assigned: 8, newStudents: 0, renamed: [], excluded: '',
    records: {new: 4, changed: 3, same: 1, blank: 0, over: 0},
    samples: [
      {who: '2학년 1반 1번 · 박도윤', kind: 'changed', bytes: 412, before: '조건부확률 단원에서 실생활 사례를 찾아 발표함.',
        after: '조건부확률 단원에서 의료 검사 사례를 찾아 베이즈 정리로 해석하고 발표함.'},
    ]},
  {key: 'f3', file: '2학년_자율자치활동.xlsx', form: '자율·자치활동 특기사항',
    area: '자율·자치활동', bytes: 1500, activity: '자율·자치활동', activityExists: true,
    classes: '2학년 1반 8명, 2학년 2반 8명, 2학년 3반 2명', assigned: 18, newStudents: 2,
    renamed: [{who: '2학년 2반 4번', prev: '윤지후', name: '조하준'}], excluded: '',
    records: {new: 0, changed: 0, same: 0, blank: 18, over: 0}, samples: []},
])
// Step 1에서 읽지 못한 파일. 하나라도 있으면 [다음]이 꺼진다(목록에서 제거해야 한다).
const badFiles = ref([{key: 'b1', file: '2026_명렬표.xlsx', error: '나이스에서 다운로드 받은 엑셀 파일이 아닙니다.'}])
// 여러 파일에 같은 학생이 겹치므로 학생 수는 학번으로 중복을 뺀 값이다(예시 값).
const DISTINCT = {students: 18, newStudents: 6, updated: 2}
const KIND = {
  new: {label: '신규', cls: 'badge--green'},
  changed: {label: '변경', cls: 'badge--amber'},
}

const hasRecords = f => f.records.new + f.records.changed + f.records.same > 0
function conflict(f) {
  const n = f.area.trim()
  if (!n) return '영역 이름을 입력해 주세요.'
  if (EXISTING_AREAS.includes(n)) return `'${n}' 영역이 이미 있습니다. 다른 이름을 입력해 주세요.`
  if (files.value.filter(x => x.area.trim() === n).length > 1) return '선택한 파일끼리 영역 이름이 같습니다. 다른 이름을 입력해 주세요.'
  if (!Number.isInteger(f.bytes) || f.bytes < 1) return '바이트 수 제한을 1 이상의 정수로 입력해 주세요.'
  return ''
}
const blockers = computed(() => files.value.filter(conflict).length)
const totals = computed(() => {
  // 새 활동은 이름으로 묶어 센다(파일 둘이 같은 새 활동이면 1). 실제 구현은 activityNameKey로 묶는다.
  const t = {areas: files.value.length, newAct: new Set(files.value.filter(f => !f.activityExists).map(f => f.activity)).size, saved: 0}
  for (const f of files.value) {
    t.saved += f.records.new + f.records.changed
  }
  return t
})
const doneItems = computed(() => [
  {label: '영역 생성', n: totals.value.areas},
  {label: '활동 생성', n: totals.value.newAct},
  {label: '학생 신규 생성', n: DISTINCT.newStudents},
  {label: '학생 업데이트', n: DISTINCT.updated},
  {label: '배정한 학생', n: DISTINCT.students},
  {label: '기록 저장', n: totals.value.saved},
].filter(x => x.n > 0))

const openKey = ref('')
function toggle(f) { openKey.value = openKey.value === f.key ? '' : f.key }
function removeFile(key) { files.value = files.value.filter(f => f.key !== key) }

const canGoNext = computed(() => files.value.length > 0
    && (step.value !== 1 || badFiles.value.length === 0)
    && (step.value !== 2 || blockers.value === 0))
function removeBad(key) { badFiles.value = badFiles.value.filter(f => f.key !== key) }
function goPrev() { if (step.value > 1) step.value-- }
function goNext() { if (step.value < 3) step.value++ }
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-hdr">
      <div class="flex flex-col min-w-0">
        <h2 class="page-title flex items-center gap-2">빠른 시작 <span class="badge badge--amber">목업</span></h2>
        <p class="page-desc">나이스에서 다운로드 받은 엑셀 파일로 영역을 만들고, 학생 배정과 기록 가져오기까지 한 번에 합니다. 예시 데이터만 보여 주며 아무것도 저장하지 않습니다.</p>
      </div>
    </div>

    <WizardLayout
        :stepCount="3"
        :currentStep="step"
        :canGoNext="canGoNext"
        :isNavigating="false"
        :showFooter="step < 3"
        @prev="goPrev"
        @next="goNext"
    >
      <!-- ── Step 1. 파일 선택 ───────────────────────────── -->
      <div v-if="step === 1">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 1. 가져올 파일 선택</h3>
        <p class="text-base text-ink-4 m-0 mb-6">나이스에서 다운로드 받은 엑셀 파일을 선택하거나 드래그하세요. 여러 파일을 한 번에 선택할 수 있으며, 파일 하나마다 영역과 활동이 하나씩 만들어집니다. 기록 내용이 없는 파일도 가져올 수 있습니다.</p>

        <button
            type="button"
            class="w-full bg-transparent border border-dashed border-line-2 hover:border-blue rounded-card py-12 px-6 text-center cursor-pointer transition-[border-color,background-color] duration-200 flex flex-col items-center gap-2"
        >
          <FileSpreadsheet :size="40" class="text-ink-5"/>
          <span class="text-base text-ink-5">파일을 여기에 드래그하거나 클릭하여 선택</span>
          <span class="text-base text-ink-4">나이스 엑셀(XLSX) 지원</span>
        </button>

        <p class="text-base font-semibold text-ink m-0 mt-8 mb-3">선택한 파일 {{ files.length + badFiles.length }}개</p>
        <ul class="list-none m-0 p-0 border border-line rounded-card overflow-hidden">
          <li v-for="f in badFiles" :key="f.key" class="flex items-center gap-4 px-4 py-3 border-b border-line-soft last:border-b-0 qs-bad">
            <AlertTriangle :size="20" class="text-red shrink-0"/>
            <div class="flex flex-col min-w-0 flex-1 gap-0.5">
              <span class="text-base text-ink truncate">{{ f.file }}</span>
              <span class="text-base text-red">{{ f.error }} 목록에서 제거해 주세요.</span>
            </div>
            <button type="button" class="btn-icon" :aria-label="`${f.file} 목록에서 제거`" @click="removeBad(f.key)"><X :size="16"/></button>
          </li>
          <li v-for="f in files" :key="f.key" class="flex items-center gap-4 px-4 py-3 border-b border-line-soft last:border-b-0">
            <FileSpreadsheet :size="20" class="text-ink-5 shrink-0"/>
            <div class="flex flex-col min-w-0 flex-1 gap-0.5">
              <span class="text-base text-ink truncate">{{ f.file }}</span>
              <span class="text-base text-ink-4 truncate">{{ f.form }} · 학생 {{ f.assigned }}명 · {{ hasRecords(f) ? `기록 ${f.records.new + f.records.changed + f.records.same}건` : '기록 내용 없음' }}</span>
            </div>
            <button type="button" class="btn-icon" :aria-label="`${f.file} 목록에서 제거`" @click="removeFile(f.key)"><X :size="16"/></button>
          </li>
        </ul>
      </div>

      <!-- ── Step 2. 변경사항 확인 ───────────────────────── -->
      <div v-else-if="step === 2">
        <h3 class="text-lg font-semibold text-ink m-0 mb-1.5">Step 2. 변경사항 확인</h3>
        <p class="text-base text-ink-4 m-0 mb-6">기존 데이터와 비교하여 만들어질 영역과 변경될 기록을 확인하세요. 영역 이름과 바이트 수 제한은 여기서 바꿀 수 있습니다.</p>

        <div class="qs-overview">
          <div class="qs-stat"><span class="text-base text-ink-4">새로 만들 영역</span><span class="text-lg font-semibold text-ink">{{ totals.areas }}개</span></div>
          <div class="qs-stat"><span class="text-base text-ink-4">새로 만들 활동</span><span class="text-lg font-semibold text-ink">{{ totals.newAct }}개</span></div>
          <div class="qs-stat"><span class="text-base text-ink-4">배정할 학생</span><span class="text-lg font-semibold text-ink">{{ DISTINCT.students }}명(신규 {{ DISTINCT.newStudents }}명)</span></div>
          <div class="qs-stat"><span class="text-base text-ink-4">가져올 기록</span><span class="text-lg font-semibold text-ink">{{ totals.saved }}건</span></div>
        </div>

        <p v-if="blockers" role="alert" class="msg-error mt-4 mb-0">고쳐야 하는 파일이 {{ blockers }}개 있습니다. 빨간 표시를 확인하세요.</p>

        <div class="flex flex-col gap-4 mt-6">
          <article v-for="f in files" :key="f.key" class="qs-card" :class="conflict(f) ? 'is-error' : ''">
            <div class="flex items-center justify-between gap-3 px-4 py-2.5 border-b border-line bg-surface">
              <span class="flex items-center gap-2 min-w-0 text-base text-ink-3">
                <FileSpreadsheet :size="16" class="shrink-0"/><span class="truncate">{{ f.file }}</span>
              </span>
              <button type="button" class="btn-icon" :aria-label="`${f.file} 목록에서 제거`" @click="removeFile(f.key)"><X :size="16"/></button>
            </div>

            <div class="px-4 py-4 flex flex-col gap-3">
              <div class="qs-grid">
                <label class="text-base text-ink-4" :for="`qs-area-${f.key}`">영역</label>
                <div class="flex items-center gap-3">
                  <input :id="`qs-area-${f.key}`" v-model="f.area" class="ui-input flex-1">
                  <label class="text-base text-ink-4 shrink-0" :for="`qs-bytes-${f.key}`">바이트 수 제한</label>
                  <input :id="`qs-bytes-${f.key}`" v-model.number="f.bytes" type="number" min="1" class="ui-input qs-bytes">
                </div>

                <span v-if="conflict(f)"/>
                <div v-if="conflict(f)" class="flex items-center gap-2 text-base text-red">
                  <AlertTriangle :size="16" class="shrink-0"/><span>{{ conflict(f) }}</span>
                </div>

                <span class="text-base text-ink-4">활동</span>
                <div class="flex items-center gap-2 text-base text-ink-2">
                  <span class="badge" :class="f.activityExists ? 'badge--blue' : 'badge--green'">{{ f.activityExists ? '기존' : '신규' }}</span>
                  <span>{{ f.activity }}</span>
                </div>

                <span class="text-base text-ink-4 qs-top">학생</span>
                <div class="flex flex-col gap-1 text-base text-ink-2">
                  <span><span class="font-semibold">{{ f.assigned }}명 배정</span> · {{ f.classes }}<template v-if="f.newStudents"> · 신규 학생 {{ f.newStudents }}명</template></span>
                  <span v-for="r in f.renamed" :key="r.who" class="flex items-center gap-2 text-amber">
                    <AlertTriangle :size="16" class="shrink-0"/>
                    <span>{{ r.who }} 이름 변경: <span class="line-through">{{ r.prev }}</span> → {{ r.name }}</span>
                  </span>
                </div>

                <span class="text-base text-ink-4" :class="!hasRecords(f) ? '' : f.samples.length ? 'qs-top qs-top--btn' : 'qs-top qs-top--badge'">기록</span>
                <div v-if="!hasRecords(f)" class="text-base text-ink-4">기록 내용이 없는 파일입니다. 영역과 활동만 만들고 학생을 배정합니다.</div>
                <div v-else class="flex flex-col gap-1">
                  <div class="flex flex-wrap items-center gap-2 text-base text-ink-2">
                    <span v-if="f.records.changed" class="badge badge--amber tabular-nums">변경 {{ f.records.changed }}건</span>
                    <span v-if="f.records.new" class="badge badge--green tabular-nums">신규 {{ f.records.new }}건</span>
                    <span v-if="f.records.same" class="badge tabular-nums">동일 {{ f.records.same }}건</span>
                    <span v-if="f.records.blank" class="text-ink-4"><template v-if="f.records.changed + f.records.new + f.records.same">· </template>빈 칸 {{ f.records.blank }}건은 건너뜁니다.</span>
                    <button v-if="f.samples.length" type="button" class="btn-secondary ml-auto" :aria-expanded="openKey === f.key" @click="toggle(f)">
                      {{ openKey === f.key ? '접기' : '확인할 항목 보기' }}
                      <ChevronUp v-if="openKey === f.key" :size="16"/><ChevronDown v-else :size="16"/>
                    </button>
                  </div>
                  <span v-if="f.records.over" class="flex items-center gap-2 text-base text-amber">
                    <AlertTriangle :size="16" class="shrink-0"/>
                    <span>이 중 {{ f.records.over }}건은 바이트 수 제한({{ f.bytes }} B)을 넘습니다. 그대로 가져옵니다.</span>
                  </span>
                </div>
              </div>

              <p v-if="f.excluded" class="flex items-center gap-2 text-base text-amber m-0">
                <AlertTriangle :size="16" class="shrink-0"/>
                <span>제외한 행: {{ f.excluded }}. 이 행들은 가져오지 않습니다.</span>
              </p>

              <div v-if="openKey === f.key" class="flex flex-col gap-3 mt-1">
                <div v-for="r in f.samples" :key="r.who" class="rounded-btn overflow-hidden border border-line-2">
                  <div class="flex flex-wrap items-center gap-3 py-2.5 px-3 border-b border-line bg-surface">
                    <span class="text-base text-ink-2 font-semibold">{{ r.who }}</span>
                    <span class="flex-1"/>
                    <span class="badge" :class="KIND[r.kind].cls">{{ KIND[r.kind].label }}</span>
                    <span v-if="r.bytes > f.bytes" class="badge badge--amber">바이트 초과</span>
                    <span class="text-base tabular-nums" :class="r.bytes > f.bytes ? 'text-amber' : 'text-ink-4'">{{ r.bytes }} / {{ f.bytes }} B</span>
                  </div>
                  <div class="grid grid-cols-2">
                    <div class="py-3 px-3">
                      <div class="text-base font-semibold text-ink-5 mb-1">기존</div>
                      <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">
                        <span v-if="!r.before" class="text-ink-5">(없음)</span><template v-else>{{ r.before }}</template>
                      </div>
                    </div>
                    <div class="py-3 px-3 border-l border-line">
                      <div class="text-base font-semibold text-ink-5 mb-1">변경 후</div>
                      <div class="text-base text-ink-2 leading-relaxed whitespace-pre-wrap break-all">{{ r.after }}</div>
                    </div>
                  </div>
                </div>
              </div>
            </div>
          </article>
        </div>

        <p class="text-base text-ink-4 m-0 mt-5">변경되는 기록은 가져오기 전 상태가 히스토리에 저장됩니다. 학생 배정 취소는 '영역' 탭, 활동 추가는 '활동' 탭에서 하세요.</p>
      </div>

      <!-- ── Step 3. 완료 ────────────────────────────────── -->
      <div v-else class="flex flex-col items-center gap-4 py-12">
        <div class="text-[40px] text-green">✓</div>
        <p class="text-xl font-semibold text-ink m-0">가져오기 완료</p>
        <div class="flex flex-wrap justify-center gap-8">
          <div v-for="it in doneItems" :key="it.label" class="flex flex-col items-center gap-1">
            <span class="text-[28px] font-semibold text-ink">{{ it.n }}</span>
            <span class="text-base text-ink-5">{{ it.label }}</span>
          </div>
        </div>
        <button type="button" class="btn-secondary mt-2" @click="step = 1">새로 가져오기</button>
      </div>

      <template v-if="step === 2" #action>
        <button type="button" class="btn-primary" :disabled="!canGoNext" @click="goNext"><Download :size="16"/>가져오기 실행</button>
      </template>
    </WizardLayout>
  </div>
</template>

<style scoped>
/* 범위 지정 스타일에서는 @apply가 Tailwind 유틸을 모른다(@reference 없음). 평범한 CSS로 쓴다. */
.qs-overview { display: grid; grid-template-columns: repeat(auto-fit, minmax(12rem, 1fr)); gap: 0.75rem; }
.qs-stat { display: flex; flex-direction: column; gap: 0.25rem; border: 1px solid var(--c-line); border-radius: var(--radius-card); padding: 0.75rem 1rem; }
.qs-card { border: 1px solid var(--c-line); border-radius: var(--radius-card); overflow: clip; }
.qs-card.is-error { border-color: var(--c-red); }
.qs-bad { background-color: color-mix(in srgb, var(--c-red) 5%, transparent); }
.qs-grid { display: grid; grid-template-columns: 5rem minmax(0, 1fr); align-items: center; column-gap: 1rem; row-gap: 0.75rem; }
/* 두 줄짜리 칸의 머리글은 첫 줄에 맞춘다. 첫 줄에 단추(40px)나 배지가 있으면 그만큼 내린다. */
.qs-top { align-self: start; }
.qs-top--btn { padding-top: 0.5rem; }
.qs-top--badge { padding-top: 0.125rem; }
.qs-bytes { width: 7rem; }
</style>
