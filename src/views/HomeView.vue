<script setup>
import {onMounted, ref} from 'vue'
import {useRouter} from 'vue-router'
import {open, save} from '@tauri-apps/plugin-dialog'
import {openUrl} from '@tauri-apps/plugin-opener'
import {useProjectStore} from '../stores/project'
import {useConfigStore} from '../stores/configStore'
import PasswordModal from '../components/PasswordModal.vue'
import ReleaseNotesModal from '../components/ReleaseNotesModal.vue'
import UpdateModal from '../components/UpdateModal.vue'
import {useUpdateStore} from '../stores/updateStore.js'
import {getNotesToShow} from '../data/releaseNotes'
import TitleBar from '../components/TitleBar.vue'
import {ChevronRight, ExternalLink, FolderOpen, Plus, RefreshCw, TriangleAlert} from '@lucide/vue'

const router = useRouter()
const project = useProjectStore()
const config = useConfigStore()
const update = useUpdateStore()
const error = ref('')

const showUpdateModal = ref(false)

const showPasswordModal = ref(false)
const passwordError = ref('')
const passwordLoading = ref(false)
const showReleaseNotesModal = ref(false)
const releaseNotesToShow = ref([])

// 열기·만들기가 진행 중인지. 두 번 누르면 두 흐름이 겹쳐, 뒤의 open_project가
// 연결을 바꿔 끼운 뒤 앞 흐름의 백업·버전 기록이 다른 파일에 실행된다.
const busy = ref(false)

// 화면 아래 버전 표기에 쓴다. 네트워크 요청이 아니라 앱 자신의 버전을 읽는 것이다.
onMounted(() => {
  update.loadCurrentVersion()
})

async function handleNew() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const path = await save({
      title: '새 학생부 파일 위치 선택',
      defaultPath: 'school_record.db',
      filters: [{name: 'SQLite DB', extensions: ['db']}],
    })
    if (!path) return
    await project.newProject(path)
    router.push('/workspace')
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function handleOpen() {
  if (busy.value) return
  busy.value = true
  try {
    await openSelectedFile()
  } finally {
    busy.value = false
  }
}

async function openSelectedFile() {
  error.value = ''
  // 대화상자 실패는 열기 실패와 따로 받는다. 아래 catch로 보내면 아무것도 열지
  // 않았는데 closeProject를 부르게 된다.
  let path
  try {
    path = await open({
      title: '기존 학생부 파일 선택',
      filters: [{name: 'SQLite DB', extensions: ['db']}],
      multiple: false,
    })
  } catch (e) {
    error.value = `파일 선택 창을 열지 못했습니다: ${String(e)}`
    return
  }
  if (!path) return
  try {
    await project.openProject(path)
    await config.refreshEncryptionStatus()
    if (config.encryptionEnabled) {
      passwordError.value = ''
      showPasswordModal.value = true
    } else {
      await showReleaseNotesOrNavigate()
    }
  } catch (e) {
    // 열기에 실패했으면 "열린 파일"로 남겨 두지 않는다. isOpen이 참인 채로 남으면
    // 라우터 가드는 통과시키므로, 작업 화면으로 가는 진입점이 하나만 더 생겨도
    // 마이그레이션에 실패한 파일로 화면이 열린다.
    project.closeProject()
    error.value = String(e)
  }
}

async function showReleaseNotesOrNavigate() {
  // 백업은 반드시 마이그레이션 **뒤에** 한다.
  //
  // 앞에 두면 메모 암호화로 넘어가는 그 한 번의 열기에서, 사본에 평문 메모가 담긴
  // 채로 본 DB만 암호화된다. 앱은 백업을 지우지 않으므로 비밀번호 없이 읽히는
  // 사본이 영구히 남는다. 마이그레이션 각 단계는 원자적이라 실패해도 그 단계의
  // 변경이 남지 않으므로, 변환 전 사본이 막아줄 사고가 없다.
  await project.migrateSchema()

  // 변환 뒤에 파일 안의 옛 흔적이 정리됐는지 확인한다. 정리는 실패해도 열기를
  // 막지 않지만(다음에 열 때 다시 시도한다), 실패한 동안 파일에는 암호화되기 전의
  // 메모가 그대로 남아 있다. 알리지 않으면 사용자는 알 방법이 없다.
  try {
    await config.refreshEncryptionStatus()
    if (config.purgePending) {
      project.openWarnings.push(
          '파일 정리가 끝나지 않아, 암호화되기 전의 내용이 파일 안에 남아 있을 수 있습니다. ' +
          '설정 화면에서 "지금 정리"를 눌러 다시 시도하실 수 있습니다.'
      )
    }
  } catch (e) {
    // 상태 조회 실패로 열기를 막지는 않는다. 다만 조용히 넘기면 안 된다 —
    // 이 값이 정리 미완료(평문 잔존)를 알리는 유일한 통로이고, 설정 화면은
    // 이 값을 다시 읽지 않는다. 못 읽었다는 사실 자체를 알린다.
    project.openWarnings.push(
        `파일 정리 상태를 확인하지 못했습니다. 암호화되기 전의 내용이 파일 안에 남아 ` +
        `있을 수 있으니, 설정 화면에서 "지금 정리"를 한 번 눌러 주세요. ${e}`
    )
  }

  // 백업 실패로 열기를 막으면 안 된다.
  //
  // 마이그레이션은 이미 끝났고 파일은 정상이다. 여기서 막으면, 디스크 여유가
  // 빠듯해 사본을 못 뜨는 사용자는 파일이 이미 새 형식이라 **이전 버전으로도**
  // 열 수 없게 되어 갇힌다. 백업은 없어도 파일을 쓰는 데 지장이 없다.
  try {
    await project.backupProject()
  } catch (e) {
    project.openWarnings.push(`이번에는 백업 파일을 만들지 못했습니다. ${e}`)
  }

  // 버전 기록도 열기를 막으면 안 된다. 백업과 같은 이유다 — 이건 릴리즈 노트를
  // 한 번 띄우기 위한 기록일 뿐인데, DB에 쓰기를 하므로 읽기 전용 매체(USB·공유
  // 폴더)나 다른 인스턴스의 잠금에 걸려 실패할 수 있다. 막아 버리면 멀쩡한 파일이
  // 안 열리고, 암호화 파일이라면 그 오류가 비밀번호 모달에 떠 **비밀번호가 틀린
  // 것으로 오해**하게 된다.
  let oldVersion = null
  try {
    oldVersion = await project.checkAndUpdateVersion()
  } catch (e) {
    project.openWarnings.push(
        `이번에는 파일에 버전 기록을 남기지 못했습니다. 다음에 열 때 새 소식이 ` +
        `한 번 더 표시될 수 있습니다. ${e}`
    )
  }
  if (oldVersion !== null) {
    releaseNotesToShow.value = getNotesToShow(oldVersion)
    showReleaseNotesModal.value = true
  } else {
    router.push('/workspace')
  }
}

async function handlePasswordSubmit({password}) {
  if (busy.value) return
  busy.value = true
  passwordError.value = ''
  passwordLoading.value = true
  try {
    await config.unlockEncryption(password)
    // 모달을 먼저 닫으면 이후 단계(백업·마이그레이션·버전 확인)가 실패했을 때
    // passwordError를 렌더할 모달이 이미 사라져 아무것도 표시되지 않는다.
    // 열기 절차를 모두 끝낸 뒤에 닫는다.
    await showReleaseNotesOrNavigate()
    showPasswordModal.value = false
  } catch (e) {
    passwordError.value = String(e)
  } finally {
    passwordLoading.value = false
    busy.value = false
  }
}

function handleReleaseNotesClose() {
  showReleaseNotesModal.value = false
  router.push('/workspace')
}

function handlePasswordCancel() {
  showPasswordModal.value = false
  project.closeProject()
}

</script>

<template>
  <div class="flex flex-col h-screen">
    <!-- 홈에서도 테마를 바꿀 수 있다. 연 파일이 없으므로 브라우저 저장소에만 남고,
         파일을 열면 그 파일(DB)의 값이 덮는다. -->
    <TitleBar show-theme :can-maximize="false" @error="(m) => { error = m }"/>
    <div class="home-page">
      <!-- 유리 카드. 창 바탕의 무늬가 비친다(#52). 홈은 뒤가 멈춰 있어 흐림 비용이 없다. -->
      <main class="home-card">

        <!-- 앱 이름 -->
        <div class="flex flex-col items-center gap-4 mb-8 text-center">
          <img class="w-[68px] h-[68px] block" src="/app-icon.svg" alt="">
          <div>
            <h1 class="text-xl font-semibold text-ink m-0">All-in-One 학교생활기록부 에디터</h1>
            <p class="text-base text-ink-4 mt-1 mb-0">학생부를 체계적으로 작성하기 위한 교육용 프로그램</p>
          </div>
        </div>

        <!-- 주 동작 하나, 보조 동작 하나 -->
        <div class="flex flex-col gap-3">
          <button type="button" class="btn-primary home-action w-full justify-start h-12" :disabled="busy" @click="handleNew">
            <Plus :size="20" aria-hidden="true"/>
            새 파일 만들기
            <ChevronRight class="home-arrow ml-auto" :size="18" aria-hidden="true"/>
          </button>

          <button type="button" class="btn-secondary home-action w-full justify-start h-12" :disabled="busy" @click="handleOpen">
            <FolderOpen :size="20" aria-hidden="true"/>
            파일 열기
            <ChevronRight class="home-arrow ml-auto" :size="18" aria-hidden="true"/>
          </button>
        </div>

        <!-- 에러 -->
        <transition name="err">
          <div v-if="error" role="alert" class="flex items-start gap-2 mt-4 px-4 py-3 rounded-btn text-base text-red leading-normal home-error">
            <TriangleAlert class="shrink-0 mt-px" :size="18" aria-hidden="true"/>
            {{ error }}
          </div>
        </transition>

        <!-- 부가 링크 -->
        <div class="flex gap-3 mt-8 pt-6 border-t border-line">
          <button type="button" class="btn-secondary flex-1 justify-center" @click="showUpdateModal = true">
            <RefreshCw :size="16" aria-hidden="true"/>
            업데이트 확인
          </button>
          <button type="button" class="btn-secondary flex-1 justify-center" @click="openUrl('https://luminousky.com/teacher-utility-kit/neis-editor/')">
            <ExternalLink :size="16" aria-hidden="true"/>
            프로그램 소개
          </button>
        </div>

        <!-- caption: 버전 표기 -->
        <p class="text-caption text-ink-4 text-center mt-6 mb-0">
          v{{ update.currentVersion }} |
          <a class="text-ink-4 underline" href="https://github.com/itmir913/School-Record-App/#%EB%9D%BC%EC%9D%B4%EC%84%A0%EC%8A%A4" target="_blank">Educational Use Only</a>
        </p>
      </main>
    </div>

    <!-- 비밀번호 모달 -->
    <PasswordModal
        v-if="showPasswordModal"
        mode="unlock"
        :error="passwordError"
        :loading="passwordLoading"
        @submit="handlePasswordSubmit"
        @cancel="handlePasswordCancel"
    />

    <!-- 릴리즈 노트 모달 -->
    <ReleaseNotesModal
        v-if="showReleaseNotesModal"
        :notes="releaseNotesToShow"
        @close="handleReleaseNotesClose"
    />

    <!-- 업데이트 확인 모달 (작업 화면 사이드바와 같은 컴포넌트) -->
    <UpdateModal v-if="showUpdateModal" @close="showUpdateModal = false"/>
  </div>
</template>

<style scoped>
.home-page {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: 1 1 auto;
  min-height: 0;
  overflow: hidden;
}

.home-card {
  position: relative;
  z-index: 1;
  width: 100%;
  max-width: 440px;
  background-color: var(--c-glass);
  backdrop-filter: var(--c-glass-blur);
  -webkit-backdrop-filter: var(--c-glass-blur);
  border: 1px solid var(--c-glass-edge);
  border-radius: var(--radius-modal);
  padding: 40px 36px 32px;
  box-shadow: inset 0 1px 0 var(--c-glass-hi), 0 24px 80px var(--c-modal-shadow);
}

.home-arrow {
  opacity: 0;
  transition: opacity 0.15s;
}

.home-action:hover .home-arrow,
.home-action:focus-visible .home-arrow {
  opacity: 1;
}

.home-error {
  background-color: color-mix(in srgb, var(--c-red) 10%, transparent);
  border: 1px solid color-mix(in srgb, var(--c-red) 30%, transparent);
}

.err-enter-from, .err-leave-to {
  opacity: 0;
  transform: translateY(4px);
}

.err-enter-active, .err-leave-active {
  transition: all 0.2s;
}
</style>
