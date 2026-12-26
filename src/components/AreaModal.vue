<script setup>
import {computed, ref, watch} from 'vue'
import {AlertTriangle, Trash2} from '@lucide/vue'
import BaseModal from './BaseModal.vue'
import UiCheck from './ui/UiCheck.vue'
import {DEFAULT_BYTE_LIMIT} from '../data/defaultAreas'

const props = defineProps({
  mode: {type: String, default: 'add'}, // 'add' | 'edit'
  area: {type: Object, default: null},
  allActivities: {type: Array, default: () => []},
  submitting: {type: Boolean, default: false},
})

const emit = defineEmits(['close', 'saved', 'deleted'])

const name = ref('')
const byteLimit = ref(DEFAULT_BYTE_LIMIT)
const error = ref('')
const confirmDelete = ref(false)
const selectedIds = ref(new Set())
const sortedActivities = computed(() =>
    [...props.allActivities].sort((a, b) => a.name.localeCompare(b.name, 'ko'))
)

watch(
    () => props.area,
    (a) => {
      if (a) {
        name.value = a.name
        byteLimit.value = a.byte_limit
        selectedIds.value = new Set(a.activities.map(x => x.id))
      } else {
        name.value = ''
        byteLimit.value = DEFAULT_BYTE_LIMIT
        selectedIds.value = new Set()
      }
      error.value = ''
      confirmDelete.value = false
    },
    {immediate: true}
)

function validate() {
  if (!name.value.trim()) {
    error.value = '영역 이름을 입력해주세요.'
    return false
  }
  if (!Number.isInteger(byteLimit.value) || byteLimit.value <= 0) {
    error.value = '바이트 수 제한은 1 이상의 정수여야 합니다.'
    return false
  }
  return true
}

function toggleActivity(id) {
  const next = new Set(selectedIds.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  selectedIds.value = next
}

function submit() {
  if (!validate()) return
  error.value = ''
  emit('saved', {
    name: name.value.trim(),
    byteLimit: Number(byteLimit.value),
    activityIds: [...selectedIds.value],
  })
}

function setServerError(msg) {
  error.value = msg
}

defineExpose({ setServerError })

function handleDelete() {
  if (!confirmDelete.value) {
    confirmDelete.value = true
    return
  }
  emit('deleted')
}
</script>

<template>
  <BaseModal
      :title="mode === 'add' ? '영역 추가' : '영역 수정'"
      max-width="920px"
      @close="emit('close')"
  >
    <!-- 2단 바디 -->
    <div class="flex items-stretch min-h-[55vh]">

      <!-- 좌측: 기본 정보 -->
      <!-- pr-3: 스크롤 막대 자리(12px, scrollbar-gutter)를 더해 오른쪽 여백이 왼쪽 24px과 같아진다. -->
      <div class="flex flex-col gap-4 flex-1 min-h-0 overflow-y-auto pl-6 pr-3 pt-5 pb-6 [scrollbar-gutter:stable]">
        <p class="text-base font-semibold text-ink-5 m-0">기본 정보</p>

        <div class="flex flex-col gap-1.5">
          <label for="area-name" class="text-base font-semibold text-ink-3">영역 이름 <span class="text-red">*</span></label>
          <input
              id="area-name"
              v-model="name"
              class="ui-input placeholder:text-ink-5"
              placeholder="예: 자율활동, 진로활동"
              @keydown.enter="submit"
          />
        </div>

        <div class="flex flex-col gap-1.5">
          <label for="area-byte-limit" class="text-base font-semibold text-ink-3">바이트 수 제한 <span class="text-red">*</span></label>
          <!-- 설명은 제목 바로 아래 왼쪽에 붙인다. 입력란 아래 오른쪽에 두면 무엇을 설명하는
               말인지 눈이 한 번 더 찾아야 한다. -->
          <p class="text-base text-ink-5 m-0">나이스 기준 최대 입력 가능한 바이트 수</p>
          <div class="flex items-center gap-2">
            <input
                id="area-byte-limit"
                v-model.number="byteLimit"
                type="number"
                min="1"
                class="ui-input flex-1 placeholder:text-ink-5"
                :placeholder="String(DEFAULT_BYTE_LIMIT)"
                @keydown.enter="submit"
            />
            <span class="text-base text-ink-5 whitespace-nowrap">Bytes</span>
          </div>
        </div>

        <!-- 삭제 경고 (편집 + 확인 단계) -->
        <div v-if="mode === 'edit' && confirmDelete"
             class="bg-red/[7%] border border-red-edge rounded-btn p-4 flex flex-col gap-2 mt-auto">
          <div class="flex items-center gap-2">
            <AlertTriangle :size="16" class="text-red shrink-0"/>
            <span class="text-base font-semibold text-red">정말 삭제하시겠습니까?</span>
          </div>
          <p class="text-base text-red m-0 leading-relaxed">
            영역 정보만 삭제되며, 이 영역에 연결된 활동과 학생의 생기부 문장은 그대로 남습니다.
            다만 삭제한 영역은 앱에서 되돌릴 수 없으니 확인하신 뒤 진행해 주세요.
          </p>
        </div>

        <!-- 에러 -->
        <p v-if="error" class="msg-error">{{ error }}</p>
      </div>

      <!-- 구분선 -->
      <div class="border-l border-line shrink-0 mt-5 mb-6"/>

      <!-- 우측: 활동 선택 -->
      <div class="flex flex-col flex-1 px-6 pt-5 pb-6 gap-4">
        <div class="flex items-center justify-between">
          <p class="text-base font-semibold text-ink-3 m-0">포함할 활동</p>
          <span v-if="allActivities.length > 0" class="text-base text-ink-5">
            {{ selectedIds.size }}개 선택됨
          </span>
        </div>

        <p v-if="allActivities.length === 0" class="text-base text-ink-5 leading-relaxed m-0">
          등록된 활동이 없습니다.<br>활동 관리에서 먼저 추가하세요.
        </p>
        <template v-else>
        <p class="text-base text-ink-5 m-0 leading-relaxed">
          활동은 이름 순으로 정렬됩니다. 순서를 지정하려면 이름 앞에 번호를 붙이세요. (예: 1. 자기소개, 2. 독서활동)
        </p>
        <!-- 다중 선택: 긴 목록이므로 구분선 있는 목록형 체크 -->
        <div class="card p-0 flex-1 min-h-0 overflow-y-auto divide-y divide-line">
          <!-- 한 줄 전체에 hover를 준다. 어느 활동을 켜고 끄는 중인지 보이게 하려는 것이라
               체크 글자만이 아니라 줄 전체가 밝아져야 한다. -->
          <div v-for="act in sortedActivities" :key="act.id"
               class="px-4 py-2 transition-colors hover:bg-glass-hover">
            <UiCheck
                :model-value="selectedIds.has(act.id)"
                @update:model-value="toggleActivity(act.id)"
            >{{ act.name }}</UiCheck>
          </div>
        </div>
        </template>
      </div>
    </div>

    <!-- 푸터 -->
    <template #footer>
      <div class="flex items-center">
        <template v-if="mode === 'edit'">
          <button type="button"
              v-if="!confirmDelete"
              class="btn-danger flex items-center gap-1.5"
              @click="handleDelete"
          >
            <Trash2 :size="16"/>
            삭제
          </button>
          <div v-else class="flex items-center gap-2">
            <button type="button" class="btn-secondary" @click="confirmDelete = false">취소</button>
            <button type="button" class="btn-danger-fill" @click="handleDelete">영구 삭제</button>
          </div>
        </template>
      </div>

      <div class="flex items-center gap-2">
        <button type="button" class="btn-secondary" @click="emit('close')">취소</button>
        <button type="button" class="btn-primary" :disabled="submitting" @click="submit">
          {{ mode === 'add' ? '추가' : '저장' }}
        </button>
      </div>
    </template>
  </BaseModal>
</template>
