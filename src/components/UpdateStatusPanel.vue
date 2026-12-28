<script setup>
import {computed, onMounted, ref} from 'vue'
import {openUrl} from '@tauri-apps/plugin-opener'
import {AlertTriangle, Check, CircleAlert, Download} from '@lucide/vue'
import {useUpdateStore} from '../stores/updateStore.js'
import BaseModal from './BaseModal.vue'

const update = useUpdateStore()

// 이 패널이 나타났다는 것은 사용자가 "업데이트 확인"을 눌렀다는 뜻이다.
// 켤 때의 조용한 확인이 실패했거나 아직 끝나지 않았으면('idle') 여기서 정식으로 확인한다.
onMounted(() => {
  update.loadCurrentVersion()
  if (update.status === 'idle') update.checkUpdate()
})

// 기본 브라우저가 없거나 열기가 거부되면 버튼이 아무 반응도 없는 것처럼 보인다.
const openError = ref('')

async function openRelease() {
  openError.value = ''
  try {
    await openUrl(update.releaseUrl)
  } catch {
    openError.value = update.releaseUrl
  }
}

// 자동 설치(#80): 설치형일 때만 내놓고, 확인 대화상자에서 동의해야 시작한다(강제 재시작 금지).
// 실패하면 GitHub에서 다운로드 단추로 돌아간다.
const confirmOpen = ref(false)

const busy = computed(() => update.installStatus === 'downloading' || update.installStatus === 'installing')
const installLabel = computed(() => {
  if (update.installStatus === 'downloading') {
    return update.downloadPercent === null ? '다운로드하는 중…' : `다운로드하는 중… ${update.downloadPercent}%`
  }
  if (update.installStatus === 'installing') return '설치하는 중…'
  return '지금 설치하고 다시 시작'
})

function startInstall() {
  confirmOpen.value = false
  update.installUpdate()
}
</script>

<template>
  <div class="flex flex-col gap-4">
    <!-- 확인 중: 결과 카드와 같은 틀(아이콘 자리 + 두 줄)로 그려 상태가 바뀌어도 높이가 흔들리지 않게 한다. -->
    <div
        v-if="update.status === 'checking'"
        role="status"
        class="flex items-start gap-3.5 p-5 rounded-card border bg-glass-hover border-line text-ink-3"
    >
      <span class="shrink-0 mt-px w-6 h-6 flex items-center justify-center" aria-hidden="true">
        <span class="w-5 h-5 border-2 border-line-2 border-t-blue rounded-full animate-spin"/>
      </span>
      <div>
        <p class="text-base font-semibold m-0 mb-1">확인하는 중…</p>
        <p class="text-base m-0 leading-relaxed">최신 버전을 확인하고 있습니다.</p>
      </div>
    </div>

    <!-- 최신 버전 -->
    <div
        v-else-if="update.status === 'latest'"
        class="flex items-start gap-3.5 p-5 rounded-card border bg-green/[0.08] border-green-edge text-green"
    >
      <Check :size="24" class="shrink-0 mt-px"/>
      <div>
        <p class="text-base font-semibold m-0 mb-1">최신 버전입니다</p>
        <p class="text-base m-0 leading-relaxed">현재 사용 중인 버전이 최신입니다.</p>
      </div>
    </div>

    <!-- 자동 설치 실패: 결과 카드 자리에서 알린다. 카드 아래 단추가 "GitHub에서 다운로드"로 바뀐다. -->
    <div
        v-else-if="update.status === 'found' && update.installStatus === 'error'"
        role="alert"
        class="flex items-start gap-3.5 p-5 rounded-card border bg-red/[0.08] border-red-edge text-red"
    >
      <CircleAlert :size="24" class="shrink-0 mt-px"/>
      <div class="min-w-0">
        <p class="text-base font-semibold m-0 mb-1">자동 설치에 실패했습니다 — {{ update.latestVersion }}</p>
        <p class="text-base m-0 leading-relaxed">아래 'GitHub에서 다운로드'를 눌러 새 버전을 직접 설치해 주세요.</p>
        <p class="text-base m-0 mt-1 leading-relaxed text-ink-4 select-text break-all">{{ update.installError }}</p>
      </div>
    </div>

    <!-- 새 버전 있음 -->
    <div
        v-else-if="update.status === 'found'"
        class="flex items-start gap-3.5 p-5 rounded-card border bg-amber/[0.08] border-amber-edge text-amber"
    >
      <AlertTriangle :size="24" class="shrink-0 mt-px"/>
      <div>
        <p class="text-base font-semibold m-0 mb-1">새 버전이 있습니다 — {{ update.latestVersion }}</p>
        <p v-if="update.installReady" class="text-base m-0 leading-relaxed">
          지금 설치하면 프로그램이 종료되고 새로운 버전이 설치됩니다.
        </p>
        <p v-else class="text-base m-0 leading-relaxed">GitHub에서 최신 버전을 다운로드할 수 있습니다.</p>
      </div>
    </div>

    <!-- 오류 -->
    <div
        v-else-if="update.status === 'error'"
        class="flex items-start gap-3.5 p-5 rounded-card border bg-red/[0.08] border-red-edge text-red"
    >
      <CircleAlert :size="24" class="shrink-0 mt-px"/>
      <div>
        <p class="text-base font-semibold m-0 mb-1">확인에 실패했습니다</p>
        <p class="text-base m-0 leading-relaxed">
          인터넷 연결을 확인한 후 다시 시도해 주세요. 인터넷이 없어도 프로그램의 모든 기능은 그대로 사용하실 수 있습니다.
        </p>
      </div>
    </div>

    <p v-if="update.installBlocked" role="alert" class="msg-error m-0">{{ update.installBlocked }}</p>

    <!-- 단추 줄은 확인 중에도 남긴다(비활성) — 사라지면 아래 내용이 위아래로 출렁인다. -->
    <div class="flex gap-2.5">
      <button type="button"
          v-if="update.status === 'found' && update.installReady"
          class="btn-primary flex-1"
          :disabled="busy"
          @click="confirmOpen = true"
      >
        <span v-if="busy" class="w-4 h-4 border-2 border-white/40 border-t-white rounded-full animate-spin" aria-hidden="true"/>
        <Download v-else :size="18"/>
        {{ installLabel }}
      </button>
      <button type="button"
          v-else-if="update.status === 'found'"
          class="btn-primary flex-1"
          @click="openRelease"
      >
        <Download :size="18"/>
        GitHub에서 다운로드
      </button>
      <button type="button"
          class="btn-secondary flex-1"
          :disabled="update.status === 'checking' || busy"
          @click="update.checkUpdate()"
      >
        {{ update.status === 'checking' ? '확인 중…' : '다시 확인' }}
      </button>
    </div>


    <p v-if="openError" class="text-base text-ink-4 m-0 leading-relaxed">
      브라우저를 열지 못했습니다. 아래 주소를 직접 입력해 주세요.<br>
      <span class="text-ink-3 select-text break-all">{{ openError }}</span>
    </p>
  
    <BaseModal
        v-if="confirmOpen"
        title="업데이트를 설치할까요?"
        :description="`최신 버전 ${update.latestVersion}`"
        max-width="480px"
        overlay-class="!z-[1000]"
        @close="confirmOpen = false"
    >
      <!-- break-keep: 한국어가 글자 단위로 꺾여 '습니/다'처럼 갈라지지 않게 어절 단위로 줄을 바꾼다. -->
      <p class="px-6 py-5 text-base text-ink-3 m-0 leading-relaxed break-keep">
        최신 버전 다운로드가 끝나면 자동으로 설치가 진행되니 잠시 기다려 주세요. 받는 동안에는 다른 작업을 할 수 없습니다. 설치가 끝나면 프로그램이 자동으로 다시 시작됩니다. 여러 PC에서 사용하신다면 모든 PC의 프로그램을 최신 버전으로 업데이트해 주세요.
      </p>
      <template #footer>
        <button type="button" class="btn-secondary" @click="confirmOpen = false">나중에</button>
        <button type="button" class="btn-primary" @click="startInstall">설치</button>
      </template>
    </BaseModal>
  </div>
</template>
