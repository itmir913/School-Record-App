<script setup>
import UiLoading from '../components/ui/UiLoading.vue'
import {nextTick, onBeforeUnmount, onMounted, ref} from 'vue'
import {useProjectStore} from '../stores/project.js'
import {useSnapshotStore} from '../stores/snapshot.js'
import {GitBranch, RotateCcw} from '@lucide/vue'
import {formatDate} from '../utils/formatDate'
import UiInlineEdit from '../components/ui/UiInlineEdit.vue'

const snapshotStore = useSnapshotStore()
const project = useProjectStore()
let unmounted = false
onBeforeUnmount(() => { unmounted = true })

const snapshots = ref([])
const loading = ref(false)
const loadError = ref('')
const creating = ref(false)
const createError = ref('')
const restoring = ref(false)
const restoreError = ref('')
const restoreDone = ref(false)
const memoInput = ref('')
const confirmRestoreId = ref(null)
const confirmBtn = ref(null)
// 메모 편집은 한 번에 한 행만 연다. 저장·오류는 그 행 아래에 붙인다(생성 오류와 섞지 않는다).
const editingMemoId = ref(null)
const savingMemoId = ref(null)
const memoErrorId = ref(null)
const memoError = ref('')

// 확인 단계로 넘어가면 포커스를 '복원 확인'으로 옮긴다(원래 버튼은 사라진다).
async function askRestore(id) {
  confirmRestoreId.value = id
  restoreError.value = ''
  await nextTick()
  const el = Array.isArray(confirmBtn.value) ? confirmBtn.value[0] : confirmBtn.value
  el?.focus()
}

async function loadSnapshots() {
  loading.value = true
  loadError.value = ''
  try {
    snapshots.value = (await snapshotStore.fetchSnapshots()) ?? []
  } catch (e) {
    loadError.value = String(e)
  } finally {
    loading.value = false
  }
}

async function handleCreate() {
  if (creating.value) return
  creating.value = true
  createError.value = ''
  restoreDone.value = false
  try {
    await snapshotStore.createSnapshot(memoInput.value)
    memoInput.value = ''
    await loadSnapshots()
  } catch (e) {
    createError.value = String(e)
  } finally {
    creating.value = false
  }
}

function setMemoEditing(id, on) {
  editingMemoId.value = on ? id : null
  memoErrorId.value = null
  memoError.value = ''
}

async function saveMemo(snap, value) {
  if (savingMemoId.value !== null) return
  savingMemoId.value = snap.id
  memoErrorId.value = null
  memoError.value = ''
  try {
    const stored = await snapshotStore.updateSnapshotMemo(snap.id, value)
    // 목록을 다시 불러오지 않는다 — 복원 확인 단계와 완료 메시지가 흔들린다. 제자리 갱신만 한다.
    const target = snapshots.value.find(s => s.id === snap.id)
    if (target) Object.assign(target, {memo: stored, memo_damaged: false})
    editingMemoId.value = null
  } catch (e) {
    memoErrorId.value = snap.id
    memoError.value = String(e)
  } finally {
    savingMemoId.value = null
  }
}

function cancelRestore() {
  confirmRestoreId.value = null
  restoreError.value = ''
}

async function handleRestore() {
  if (confirmRestoreId.value === null || restoring.value) return
  restoring.value = true
  restoreError.value = ''
  restoreDone.value = false
  try {
    await snapshotStore.restoreSnapshot(confirmRestoreId.value)
    confirmRestoreId.value = null
    restoreDone.value = true
  } catch (e) {
    restoreError.value = String(e)
    // 복원 중에 화면을 떠났으면 위 문구를 볼 곳이 없다.
    if (unmounted) project.openWarnings.push(`스냅샷을 복원하지 못했습니다. ${String(e)}`)
  } finally {
    restoring.value = false
  }
}

onMounted(loadSnapshots)
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">
    <div class="page-hdr">
      <div class="min-w-0">
        <h2 class="page-title">스냅샷(Snapshot)</h2>
        <p class="page-desc">현재 기록 상태를 저장해 두고, 필요할 때 그 시점으로 되돌립니다.</p>
      </div>
    </div>

    <div class="page-body flex flex-col gap-8">
      <!-- 지금 저장 -->
      <section class="flex flex-col gap-3">
        <h3 class="text-lg font-semibold text-ink m-0">지금 저장하기</h3>
        <form class="flex items-center gap-2" @submit.prevent="handleCreate">
          <label class="flex-1 flex flex-col gap-2">
            <span class="sr-only">메모 (선택)</span>
            <input
                v-model="memoInput"
                class="ui-input w-full placeholder:text-ink-5"
                placeholder="메모 (선택)"
                maxlength="100"
            />
          </label>
          <button type="submit" class="btn-primary" :disabled="creating" :aria-busy="creating">
            {{ creating ? '저장 중...' : '스냅샷 저장' }}
          </button>
        </form>
        <p v-if="createError" class="msg-error m-0" role="alert">{{ createError }}</p>
      </section>

      <!-- 목록 -->
      <section class="flex flex-col gap-3">
        <h3 class="text-lg font-semibold text-ink m-0">저장된 스냅샷</h3>
        <p v-if="restoreDone" class="msg-success m-0" role="status">스냅샷 시점으로 복원했습니다.</p>

        <UiLoading v-if="loading"/>
        <div v-else-if="loadError" class="ui-fade-in state-box">
          <p class="msg-error m-0" role="alert">{{ loadError }}</p>
          <button type="button" class="btn-secondary" @click="loadSnapshots">다시 시도</button>
        </div>
        <div v-else-if="snapshots.length === 0" class="ui-fade-in empty-state">
          <GitBranch :size="40" class="text-ink-5"/>
          <p class="text-lg font-semibold text-ink-3 m-0">저장된 스냅샷이 없습니다</p>
          <p class="text-base text-ink-5 m-0">위의 [스냅샷 저장]으로 지금 상태를 저장해 두면, 언제든 이 시점으로 되돌릴 수 있습니다.</p>
        </div>

        <ul v-else class="ui-fade-in card p-0 m-0 list-none flex flex-col">
          <li
              v-for="(snap, i) in snapshots"
              :key="snap.id"
              class="flex flex-col gap-2 px-6 py-4"
              :class="i > 0 ? 'border-t border-line' : ''"
          >
            <div class="flex items-center gap-4 min-h-control">
              <span class="text-base text-ink-2 tabular-nums shrink-0">{{ formatDate(snap.created_at) }}</span>
              <UiInlineEdit
                  :value="snap.memo"
                  :editing="editingMemoId === snap.id"
                  :saving="savingMemoId === snap.id"
                  :readonly="confirmRestoreId === snap.id"
                  placeholder="메모 (선택)"
                  edit-label="메모"
                  @update:editing="setMemoEditing(snap.id, $event)"
                  @save="saveMemo(snap, $event)"
              >
                <template #display>
                  <span v-if="snap.memo_damaged" class="badge badge--red">메모 손상</span>
                  <span class="text-base text-ink-3 flex-1 min-w-0 truncate">{{ snap.memo || '' }}</span>
                </template>
              </UiInlineEdit>
              <template v-if="confirmRestoreId !== snap.id">
                <button
                    type="button"
                    class="btn-secondary shrink-0"
                    :disabled="restoring || editingMemoId === snap.id"
                    @click="askRestore(snap.id)"
                >
                  <RotateCcw :size="16"/>
                  복원
                </button>
              </template>
              <template v-else>
                <button type="button" class="btn-secondary shrink-0" :disabled="restoring" @click="cancelRestore">취소</button>
                <button
                    type="button"
                    class="btn-danger-fill shrink-0"
                    :disabled="restoring"
                    ref="confirmBtn"
                    :aria-busy="restoring"
                    @click="handleRestore"
                >{{ restoring ? '복원 중...' : '복원 확인' }}</button>
              </template>
            </div>
            <p v-if="memoErrorId === snap.id" class="msg-error mt-1 mb-0" role="alert">{{ memoError }}</p>
            <template v-if="confirmRestoreId === snap.id">
              <p class="text-base text-amber m-0">이 시점으로 복원합니다. <strong><u>스냅샷으로 저장하지 않은 모든 편집 내용이 삭제</u></strong>되고 과거 스냅샷 시점으로 덮어써집니다.</p>
              <p v-if="restoreError" class="msg-error m-0" role="alert">{{ restoreError }}</p>
            </template>
          </li>
        </ul>
      </section>
    </div>
  </div>
</template>
