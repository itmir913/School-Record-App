<script setup>
import {computed, onMounted, ref} from 'vue'
import {BookOpen, Plus} from '@lucide/vue'
import {useActivityStore} from '../stores/activity'
import {useAreaStore} from '../stores/area'
import ActivityCard from '../components/ActivityCard.vue'
import ActivityModal from '../components/ActivityModal.vue'
import ActivityRecordModal from '../components/ActivityRecordModal.vue'

const activityStore = useActivityStore()
const areaStore = useAreaStore()

const sortedActivities = computed(() =>
    [...activityStore.activities].sort((a, b) => a.name.localeCompare(b.name, 'ko'))
)

// 편집 모달 상태
const modalVisible = ref(false)
const modalMode = ref('add')       // 'add' | 'edit'
const selectedActivity = ref(null)
const activityModalRef = ref(null)
const isSubmitting = ref(false)

// 기록 명단 모달 상태
const recordModalVisible = ref(false)
const recordModalActivity = ref(null)

// 다른 섹션 소유 스토어(영역) 읽기 실패. 활동 모달의 영역 선택 목록이 비어 보이므로
// 조용히 넘기지 않고 화면에 알린다.
const areaLoadError = ref('')

onMounted(() => {
  // 자기 스토어의 실패는 activityStore.error로 화면에 렌더된다.
  activityStore.fetchActivities().catch(() => {})
  areaStore.fetchAreas().catch(e => {
    areaLoadError.value = `영역 목록을 불러오지 못했습니다: ${e}`
  })
})

function openAddModal() {
  selectedActivity.value = null
  modalMode.value = 'add'
  modalVisible.value = true
}

function openEditModal(activity) {
  selectedActivity.value = activity
  modalMode.value = 'edit'
  modalVisible.value = true
}

function closeModal() {
  modalVisible.value = false
  selectedActivity.value = null
}

async function handleSaved({name, areaIds}) {
  if (isSubmitting.value) return
  isSubmitting.value = true
  try {
    await activityStore.saveActivity({
      mode: modalMode.value,
      id: selectedActivity.value?.id,
      name,
      areaIds,
    })
    await areaStore.fetchAreas()
    closeModal()
  } catch (e) {
    activityModalRef.value?.setServerError(String(e))
  } finally {
    isSubmitting.value = false
  }
}

function openRecordModal(activity) {
  recordModalActivity.value = activity
  recordModalVisible.value = true
}

function closeRecordModal() {
  recordModalVisible.value = false
  recordModalActivity.value = null
}

async function handleDeleted() {
  if (isSubmitting.value) return
  isSubmitting.value = true
  try {
    await activityStore.deleteActivity(selectedActivity.value.id)
    closeModal()
  } catch (e) {
    activityModalRef.value?.setServerError(String(e))
  } finally {
    isSubmitting.value = false
  }
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

      <!-- 섹션 헤더 -->
      <div class="page-hdr">
        <div class="min-w-0">
          <h2 class="page-title">활동(Activity) 관리</h2>
          <div>
            <p class="page-desc">생기부 각 활동을 설정하고 해당 영역에 연결합니다.</p>
            <p class="page-desc">예: '학생자치회', '교내캠페인', '안전교육' 활동 생성 → '자율활동' 영역으로 연결</p>
          </div>
        </div>
        <button
          class="btn-primary"
          @click="openAddModal"
        >
          <Plus :size="18"/>
          활동 추가
        </button>
      </div>

      <div class="page-body">
        <div v-if="areaLoadError" role="alert" class="msg-error mb-3">{{ areaLoadError }}</div>

        <!-- 로딩 -->
        <div v-if="activityStore.loading" class="state-box">
          <p class="text-base text-ink-3 m-0">불러오는 중...</p>
        </div>

        <!-- 에러 -->
        <div v-else-if="activityStore.error" class="state-box state-box--error">
          <p class="text-base text-ink-3 m-0">{{ activityStore.error }}</p>
        </div>

        <!-- 빈 상태 -->
        <div v-else-if="activityStore.activities.length === 0" class="flex flex-col items-center justify-center gap-3 py-20 px-10 border border-dashed border-line rounded-modal">
          <BookOpen :size="40" class="text-ink-5"/>
          <p class="text-lg font-semibold text-ink-3 m-0">등록된 활동이 없습니다</p>
          <p class="text-base text-ink-4 m-0 mb-2">활동을 추가한 후 영역에 연결하세요.</p>
          <button
            class="btn-primary"
            @click="openAddModal"
          >
            <Plus :size="18"/>
            첫 활동 추가하기
          </button>
        </div>

        <!-- 카드 그리드 -->
        <div v-else class="grid grid-quad-card gap-4">
          <ActivityCard
              v-for="activity in sortedActivities"
              :key="activity.id"
              :activity="activity"
              @edit="openEditModal"
              @view-records="openRecordModal"
          />
        </div>
      </div>

    <!-- 편집 모달 -->
    <transition name="modal">
      <ActivityModal
          ref="activityModalRef"
          v-if="modalVisible"
          :mode="modalMode"
          :activity="selectedActivity"
          :all-areas="areaStore.areas"
          :submitting="isSubmitting"
          @close="closeModal"
          @saved="handleSaved"
          @deleted="handleDeleted"
      />
    </transition>

    <!-- 기록 명단 모달 -->
    <transition name="modal">
      <ActivityRecordModal
          v-if="recordModalVisible && recordModalActivity"
          :activity="recordModalActivity"
          @close="closeRecordModal"
      />
    </transition>
  </div>
</template>
