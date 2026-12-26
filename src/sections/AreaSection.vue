<script setup>
import {computed, onMounted, ref} from 'vue'
import {Layers, ListPlus, Plus} from '@lucide/vue'
import {useAreaStore} from '../stores/area'
import {useActivityStore} from '../stores/activity'
import {useStudentStore} from '../stores/student'
import AreaCard from '../components/AreaCard.vue'
import AreaModal from '../components/AreaModal.vue'
import AreaStudentModal from '../components/AreaStudentModal.vue'
import DefaultAreaModal from '../components/DefaultAreaModal.vue'

const areaStore = useAreaStore()
const activityStore = useActivityStore()
const studentStore = useStudentStore()

const sortedAreas = computed(() =>
    [...areaStore.areas].sort((a, b) => a.name.localeCompare(b.name, 'ko'))
)

// 영역 편집 모달 상태
const modalVisible = ref(false)
const modalMode = ref('add')       // 'add' | 'edit'
const selectedArea = ref(null)
const areaModalRef = ref(null)

// 학생 배정 모달 상태
const studentModalVisible = ref(false)
const studentModalArea = ref(null)
const studentModalInitialIds = ref([])
const areaStudentModalRef = ref(null)
// 학생 배정 모달을 열지 못한 오류. areaStore.error는 영역 목록을 가리므로 따로 둔다.
const studentModalError = ref('')

const saving = ref(false)

// 기본 영역 추가 모달 상태
const defaultModalVisible = ref(false)
const defaultAreaModalRef = ref(null)
const existingAreaNames = computed(() => areaStore.areas.map((a) => a.name))
const existingActivityNames = computed(() => activityStore.activities.map((a) => a.name))

async function handleDefaultSaved(areas) {
  if (saving.value) return
  saving.value = true
  try {
    await areaStore.addDefaultAreas(areas)
    await activityStore.fetchActivities()  // 함께 만든 샘플 활동을 활동 목록에 반영
    defaultModalVisible.value = false
  } catch (e) {
    defaultAreaModalRef.value?.setServerError(String(e))
  } finally {
    saving.value = false
  }
}

// 다른 섹션 소유 스토어(활동·학생) 읽기 실패. 이 화면의 모달이 그 목록을 쓰므로
// 조용히 넘기지 않고 화면에 알린다. 학생 목록을 못 읽으면 배정 모달도 열지 않는다
// (빈 목록으로 저장하면 기존 배정이 지워진다).
const activityLoadError = ref('')
const studentLoadError = ref('')

async function loadStudents() {
  studentLoadError.value = ''
  try {
    await studentStore.fetchStudents()
  } catch (e) {
    studentLoadError.value = `학생 목록을 불러오지 못했습니다: ${e}`
  }
}

onMounted(() => {
  // 자기 스토어의 실패는 areaStore.error로 화면에 렌더된다.
  areaStore.fetchAreas().catch(() => {})
  activityStore.fetchActivities().catch(e => {
    activityLoadError.value = `활동 목록을 불러오지 못했습니다: ${e}`
  })
  loadStudents()
})

function openAddModal() {
  selectedArea.value = null
  modalMode.value = 'add'
  modalVisible.value = true
}

function openEditModal(area) {
  selectedArea.value = area
  modalMode.value = 'edit'
  modalVisible.value = true
}

function closeModal() {
  modalVisible.value = false
  selectedArea.value = null
}

async function handleSaved({name, byteLimit, activityIds}) {
  if (saving.value) return
  saving.value = true
  try {
    await areaStore.saveArea({
      mode: modalMode.value,
      id: selectedArea.value?.id,
      name,
      byteLimit,
      activityIds,
    })
    await activityStore.fetchActivities()  // ActivityDetail.areas 갱신
    closeModal()
  } catch (e) {
    areaModalRef.value?.setServerError(String(e))
  } finally {
    saving.value = false
  }
}

async function handleDeleted() {
  if (saving.value) return
  saving.value = true
  try {
    await areaStore.deleteArea(selectedArea.value.id)
    closeModal()
  } catch (e) {
    areaModalRef.value?.setServerError(String(e))
  } finally {
    saving.value = false
  }
}

async function openStudentModal(area) {
  studentModalArea.value = area
  studentModalError.value = ''
  if (studentLoadError.value) {
    await loadStudents()
    if (studentLoadError.value) {
      studentModalError.value = studentLoadError.value
      return
    }
  }
  try {
    studentModalInitialIds.value = await areaStore.getAreaStudents(area.id)
  } catch (e) {
    studentModalInitialIds.value = []
    studentModalError.value = `학생 목록을 불러오지 못했습니다: ${e}`
    return
  }
  studentModalVisible.value = true
}

function closeStudentModal() {
  studentModalVisible.value = false
  studentModalArea.value = null
}

async function handleStudentSaved(studentIds) {
  if (saving.value) return
  saving.value = true
  try {
    await areaStore.setAreaStudents(studentModalArea.value.id, studentIds)
    closeStudentModal()
  } catch (e) {
    areaStudentModalRef.value?.setServerError(String(e))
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
          <h2 class="page-title">영역(Area) 관리</h2>
          <p class="page-desc">자율활동, 진로활동, 동아리활동, 세부능력특기사항 등 생기부 대분류 영역을 설정합니다.</p>
        </div>
        <div class="flex items-center gap-2">
          <button type="button" class="btn-secondary" @click="defaultModalVisible = true">
            <ListPlus :size="18"/>
            기본 영역 추가
          </button>
          <button
            class="btn-primary"
            @click="openAddModal"
          >
            <Plus :size="18"/>
            영역 추가
          </button>
        </div>
      </div>

      <div class="page-body">
        <div v-if="activityLoadError" role="alert" class="msg-error mb-3">{{ activityLoadError }}</div>
        <div v-if="studentModalError" role="alert" class="msg-error mb-3">{{ studentModalError }}</div>

        <!-- 로딩 -->
        <div v-if="areaStore.loading" class="state-box">
          <p class="text-base text-ink-3 m-0">불러오는 중...</p>
        </div>

        <!-- 에러 -->
        <div v-else-if="areaStore.error" class="state-box state-box--error">
          <p class="text-base text-ink-3 m-0">{{ areaStore.error }}</p>
        </div>

        <!-- 빈 상태 -->
        <div v-else-if="areaStore.areas.length === 0" class="flex flex-col items-center justify-center gap-3 py-20 px-10 border border-dashed border-line rounded-modal">
          <Layers :size="40" class="text-ink-5"/>
          <p class="text-lg font-semibold text-ink-3 m-0">등록된 영역이 없습니다</p>
          <p class="text-base text-ink-4 m-0 mb-2">영역을 추가하여 학생부 구성을 시작하세요.</p>
          <button
            class="btn-primary"
            @click="openAddModal"
          >
            <Plus :size="18"/>
            첫 영역 추가하기
          </button>
        </div>

        <!-- 카드 그리드 -->
        <div v-else class="grid grid-trio-card gap-4">
          <AreaCard
              v-for="area in sortedAreas"
              :key="area.id"
              :area="area"
              @edit="openEditModal"
              @assign-students="openStudentModal"
          />
        </div>
      </div>

    <!-- 영역 편집 모달 -->
    <transition name="modal">
      <AreaModal
          ref="areaModalRef"
          v-if="modalVisible"
          :mode="modalMode"
          :area="selectedArea"
          :all-activities="activityStore.activities"
          :submitting="saving"
          @close="closeModal"
          @saved="handleSaved"
          @deleted="handleDeleted"
      />
    </transition>

    <!-- 기본 영역 추가 모달 -->
    <transition name="modal">
      <DefaultAreaModal
          ref="defaultAreaModalRef"
          v-if="defaultModalVisible"
          :existing-names="existingAreaNames"
          :existing-activity-names="existingActivityNames"
          :submitting="saving"
          @close="defaultModalVisible = false"
          @saved="handleDefaultSaved"
      />
    </transition>

    <!-- 학생 배정 모달 -->
    <transition name="modal">
      <AreaStudentModal
          ref="areaStudentModalRef"
          v-if="studentModalVisible"
          :area="studentModalArea"
          :all-students="studentStore.students"
          :initial-student-ids="studentModalInitialIds"
          :submitting="saving"
          @close="closeStudentModal"
          @saved="handleStudentSaved"
      />
    </transition>
  </div>
</template>
