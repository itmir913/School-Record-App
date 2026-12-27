<script setup>
import UiLoading from '../components/ui/UiLoading.vue'
import {computed, nextTick, onBeforeUnmount, onActivated, ref, watch} from 'vue'
import {Eye, GraduationCap, Pencil, Plus, TableProperties, Users} from '@lucide/vue'
import {useStudentStore} from '../stores/student'
import StudentModal from '../components/StudentModal.vue'
import StudentBulkImportModal from '../components/StudentBulkImportModal.vue'
import StudentOverviewModal from "../components/StudentOverviewModal.vue"

const overviewId = ref(null)

// 미리보기에서 활동을 누르면 기록 화면으로 옮긴다. 이 화면은 KeepAlive라 모달 상태가 남으므로
// 옮기기 전에 닫는다 — 닫지 않으면 학생 관리로 돌아왔을 때 모달이 그대로 떠 있다.
function onOverviewNavigate(section) {
  overviewId.value = null
  emit('navigate', section)
}

const emit = defineEmits(['navigate'])
const studentStore = useStudentStore()

const modalVisible = ref(false)
const modalMode = ref('add')
const selectedStudent = ref(null)
const studentModalRef = ref(null)
const bulkModalVisible = ref(false)
const saving = ref(false)

// KeepAlive 화면이라 돌아올 때마다 다시 읽는다(첫 표시에도 불린다).
onActivated(() => {
  // 실패는 store의 error를 통해 화면에 표시된다. 여기서는 rejection만 흡수한다.
  studentStore.fetchStudents().catch(() => {})
})

// (학년, 반) 기준으로 그룹핑
const groupedStudents = computed(() => {
  const groups = []
  const seen = new Map()
  for (const s of studentStore.students) {
    const key = `${s.grade}-${s.class_num}`
    if (!seen.has(key)) {
      const group = {grade: s.grade, classNum: s.class_num, students: []}
      seen.set(key, group)
      groups.push(group)
    }
    seen.get(key).students.push(s)
  }
  return groups
})

// 목차 학년 제목에 붙이는 학년 전체 인원.
const gradeTotals = computed(() => {
  const totals = new Map()
  for (const s of studentStore.students) totals.set(s.grade, (totals.get(s.grade) ?? 0) + 1)
  return totals
})
const gradeTotal = (grade) => gradeTotals.value.get(grade) ?? 0

const showRoster = computed(() =>
    !studentStore.loading && !studentStore.error && studentStore.students.length > 0)

const groupKey = (group) => `${group.grade}-${group.classNum}`

// ── 바로가기·스크롤 스파이 (화면 상태만 다룬다) ──
const tocRef = ref(null)
const listRef = ref(null)
const activeIndex = ref(0)

function cardAt(i) {
  return listRef.value?.querySelector(`[data-group-index="${i}"]`) ?? null
}

function scrollToGroup(i) {
  // scrollIntoView는 문서 루트까지 스크롤해 앱 머리가 밀려 올라가므로 목록만 움직인다.
  const list = listRef.value
  const card = cardAt(i)
  if (!list || !card) return
  const top = card.getBoundingClientRect().top - list.getBoundingClientRect().top + list.scrollTop
  list.scrollTo({top, behavior: 'smooth'})
}

// 활성 항목이 목차 밖이면 목차만 스크롤한다. scrollIntoView는 조상(목록·페이지)까지
// 움직일 수 있어 쓰지 않는다.
function revealTocItem(i) {
  const toc = tocRef.value
  if (!toc) return
  if (i === 0) {
    toc.scrollTop = 0 // 맨 위로 돌아오면 첫 학년 제목까지 보이게
    return
  }
  const item = toc.querySelector(`[data-toc-index="${i}"]`)
  if (!item) return
  const top = item.offsetTop
  const bottom = top + item.offsetHeight
  if (top < toc.scrollTop) toc.scrollTop = top
  else if (bottom > toc.scrollTop + toc.clientHeight) toc.scrollTop = bottom - toc.clientHeight
}

function updateActive() {
  const list = listRef.value
  if (!list) return
  const count = groupedStudents.value.length
  if (narrow.value || count === 0) return
  let cur = 0
  // 목록 맨 아래에 닿으면 마지막 반 — 마지막 카드가 짧으면 위 기준으로는 안 바뀐다.
  if (list.scrollTop + list.clientHeight >= list.scrollHeight - 2) {
    cur = count - 1
  } else {
    // 카드 윗변이 보이는 영역의 세로 중간선을 넘어 올라오면 그 반이 활성이다.
    const midline = list.getBoundingClientRect().top + list.clientHeight / 2
    for (let i = 0; i < count; i++) {
      const card = cardAt(i)
      if (card && card.getBoundingClientRect().top <= midline) cur = i
      else break
    }
  }
  if (cur !== activeIndex.value) activeIndex.value = cur
  revealTocItem(cur)
}

// ── 좁은 폭: 본문 폭이 NARROW_PX 미만이면 1열(목차 없음, sticky 없음, 단일 표) ──
// 목차 11rem + 간격 1.5rem + 좌우 여백 5rem ≈ 280px, 카드(번호|이름|수정)가 이름을
// 접지 않고 읽히는 최소폭 ≈ 360px → 합 약 640px. 여유를 두어 720px.
const NARROW_PX = 720
const bodyRef = ref(null)
const narrow = ref(false)
let resizeObserver = null

watch(bodyRef, (el) => {
  resizeObserver?.disconnect()
  resizeObserver = null
  if (!el) return
  resizeObserver = new ResizeObserver(([entry]) => {
    narrow.value = entry.target.getBoundingClientRect().width < NARROW_PX
  })
  resizeObserver.observe(el)
})
onBeforeUnmount(() => resizeObserver?.disconnect())

// 넓으면 반마다 카드 하나, 좁으면 모든 반이 카드 하나(표 하나)에 들어간다.
const cardBlocks = computed(() => narrow.value
    ? [{key: 'all', index: 0, groups: groupedStudents.value}]
    : groupedStudents.value.map((group, index) => ({key: groupKey(group), index, groups: [group]})))

watch([showRoster, groupedStudents, narrow], async () => {
  await nextTick()
  if (activeIndex.value >= groupedStudents.value.length) activeIndex.value = 0
  updateActive()
})

function openAddModal() {
  selectedStudent.value = null
  modalMode.value = 'add'
  modalVisible.value = true
}

function openEditModal(student) {
  selectedStudent.value = student
  modalMode.value = 'edit'
  modalVisible.value = true
}

function closeModal() {
  modalVisible.value = false
  selectedStudent.value = null
}

async function handleSaved({grade, classNum, number, name}) {
  if (saving.value) return
  saving.value = true
  try {
    if (modalMode.value === 'add') {
      await studentStore.createStudent(grade, classNum, number, name)
    } else {
      await studentStore.updateStudent(selectedStudent.value.id, grade, classNum, number, name)
    }
    closeModal()
  } catch (e) {
    studentModalRef.value?.setServerError(String(e))
  } finally {
    saving.value = false
  }
}

async function handleDeleted() {
  if (saving.value) return
  saving.value = true
  try {
    await studentStore.deleteStudent(selectedStudent.value.id)
    closeModal()
  } catch (e) {
    studentModalRef.value?.setServerError(String(e))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

      <!-- 섹션 헤더 -->
      <div class="page-hdr">
        <div class="min-w-0">
          <h2 class="page-title">학생(Students) 관리</h2>
          <div>
            <p class="page-desc">학교생활기록부 작성을 위한 학생 명단을 설정합니다.</p>
            <p class="page-desc">학생 정보를 등록하신 후, '영역 관리' 탭에서 각 학생을 배정해 주세요.</p>
          </div>
        </div>
        <div class="flex items-center gap-2 flex-shrink-0">
          <button
              class="btn-secondary"
              @click="bulkModalVisible = true"
          >
            <TableProperties :size="16"/>
            일괄 추가
          </button>
          <button
              class="btn-primary"
              @click="openAddModal"
          >
            <Plus :size="18"/>
            학생 추가
          </button>
        </div>
      </div>

      <div v-if="!showRoster" class="page-body page-body--fill">
        <!-- 로딩 -->
        <UiLoading v-if="studentStore.loading"/>

        <!-- 에러 -->
        <div class="ui-fade-in" v-else-if="studentStore.error">
          <p class="text-base text-red m-0">{{ studentStore.error }}</p>
        </div>

        <!-- 빈 상태 -->
        <div v-else
             class="ui-fade-in empty-state">
          <Users :size="40" class="text-ink-5"/>
          <p class="text-lg font-semibold text-ink-3 m-0">등록된 학생이 없습니다</p>
          <p class="text-base text-ink-5 m-0 mb-2">학생을 추가한 후 영역에 배정하세요.</p>
          <button
              class="btn-primary"
              @click="openAddModal"
          >
            <Plus :size="18"/>
            첫 학생 추가하기
          </button>
        </div>

      </div>

      <!-- 명단: 넓으면 왼쪽 목차 + 반별 카드(번호|이름|수정),
           좁으면 표 하나(학년|반|번호|이름|수정, 학급 머리 행). 같은 groupedStudents를 쓴다. -->
      <div v-if="showRoster" ref="bodyRef" class="roster-body" :class="{'is-narrow': narrow}">
        <nav v-if="!narrow" ref="tocRef" class="roster-toc" aria-label="학급 바로가기">
          <template v-for="(group, i) in groupedStudents" :key="`toc-${groupKey(group)}`">
            <div v-if="i === 0 || groupedStudents[i - 1].grade !== group.grade" class="roster-toc-grade">
              <GraduationCap :size="16" class="roster-toc-grade-icon" aria-hidden="true"/>
              <span class="flex-1">{{ group.grade }}학년</span>
              <span class="roster-toc-grade-count">{{ gradeTotal(group.grade) }}명</span>
            </div>
            <button
                type="button"
                class="roster-toc-link"
                :class="{'is-active': i === activeIndex}"
                :aria-current="i === activeIndex ? 'true' : undefined"
                :data-toc-index="i"
                @click="scrollToGroup(i)"
            >
              <span>{{ group.classNum }}반</span>
              <span>{{ group.students.length }}명</span>
            </button>
          </template>
        </nav>

        <div ref="listRef" class="roster-list" @scroll="updateActive">
          <section
              v-for="block in cardBlocks"
              :key="block.key"
              class="roster-card"
              :data-group-index="block.index"
          >
            <div v-if="!narrow" class="roster-card-head">
              {{ block.groups[0].grade }}학년 {{ block.groups[0].classNum }}반
              <span class="text-base font-normal text-ink-5 ml-2 tabular-nums">{{ block.groups[0].students.length }}명</span>
            </div>
            <!-- 자동 배치면 내용 길이에 따라 열 시작 위치가 달라진다(넓은 화면은 카드마다, 좁은 화면은 내용마다).
                 고정 배치로 열 너비를 정해 늘 같은 자리에 둔다. -->
            <table class="w-full border-collapse table-fixed">
              <thead>
              <tr>
                <template v-if="narrow">
                  <th class="w-[15%] text-base font-semibold text-ink-4 text-left px-4 py-3 bg-base border-b border-line">학년</th>
                  <th class="w-[15%] text-base font-semibold text-ink-4 text-left px-4 py-3 bg-base border-b border-line">반</th>
                </template>
                <th class="text-base font-semibold text-ink-4 text-left px-4 py-3 border-b border-line" :class="narrow ? 'bg-base w-[20%]' : 'w-2/5'">번호</th>
                <th class="text-base font-semibold text-ink-4 text-left px-4 py-3 border-b border-line" :class="{'bg-base': narrow}">이름</th>
                <th class="w-24 px-4 py-3 border-b border-line" :class="{'bg-base': narrow}"><span class="sr-only">수정</span></th>
              </tr>
              </thead>
              <tbody v-for="group in block.groups" :key="groupKey(group)">
              <tr v-if="narrow">
                <td colspan="5" class="text-base font-semibold text-ink-2 px-4 py-3.5 bg-base border-t border-line border-b border-line">
                  {{ group.grade }}학년 {{ group.classNum }}반
                  <span class="text-base font-normal text-ink-5 ml-2 tabular-nums">{{ group.students.length }}명</span>
                </td>
              </tr>
              <tr
                  v-for="student in group.students"
                  :key="student.id"
                  class="group student-row"
              >
                <template v-if="narrow">
                  <td class="text-base text-ink-2 px-4 py-2 border-b border-line-soft group-hover:bg-glass-hover tabular-nums">{{ student.grade }}</td>
                  <td class="text-base text-ink-2 px-4 py-2 border-b border-line-soft group-hover:bg-glass-hover tabular-nums">{{ student.class_num }}</td>
                </template>
                <td class="text-base text-ink-2 px-4 py-2 border-b border-line-soft group-hover:bg-glass-hover tabular-nums">{{ student.number }}</td>
                <td class="text-base text-ink-2 px-4 py-2 border-b border-line-soft group-hover:bg-glass-hover tabular-nums">{{ student.name }}</td>
                <td class="text-right w-24 px-4 py-2 border-b border-line-soft group-hover:bg-glass-hover tabular-nums">
                  <div class="flex justify-end gap-1">
                  <button
                      type="button"
                      class="btn-ghost-sm"
                      :aria-label="`${student.name} 학생 전체 기록 보기`"
                      title="전체 기록 보기"
                      @click="overviewId = student.id"
                  >
                    <Eye :size="16" aria-hidden="true"/>
                  </button>
                  <button
                      type="button"
                      class="btn-ghost-sm"
                      :aria-label="`${student.name} 학생 정보 수정`"
                      @click="openEditModal(student)"
                  >
                    <Pencil :size="16" aria-hidden="true"/>
                  </button>
                  </div>
                </td>
              </tr>
              </tbody>
            </table>
          </section>
        </div>
      </div>

    <!-- 일괄 추가 모달 -->
    <transition
        enter-from-class="opacity-0"
        leave-to-class="opacity-0"
        enter-active-class="transition-opacity duration-200"
        leave-active-class="transition-opacity duration-200"
    >
      <StudentBulkImportModal
          v-if="bulkModalVisible"
          @close="bulkModalVisible = false"
          @imported="studentStore.fetchStudents().catch(() => {})"
      />
    </transition>

    <StudentOverviewModal
        v-if="overviewId != null"
        :students="studentStore.students"
        :start-id="overviewId"
        @close="overviewId = null"
        @navigate="onOverviewNavigate"
    />

    <!-- 학생 추가/수정 모달 -->
    <transition
        enter-from-class="opacity-0"
        leave-to-class="opacity-0"
        enter-active-class="transition-opacity duration-200"
        leave-active-class="transition-opacity duration-200"
    >
      <StudentModal
          ref="studentModalRef"
          v-if="modalVisible"
          :mode="modalMode"
          :student="selectedStudent"
          :submitting="saving"
          @close="closeModal"
          @saved="handleSaved"
          @deleted="handleDeleted"
      />
    </transition>
  </div>
</template>

<style scoped>
.student-row:last-child td {
  border-bottom: none;
}
</style>
