<script setup>
import {computed, nextTick, onMounted, ref, watch} from 'vue'
import {useRouter} from 'vue-router'
import {open, save} from '@tauri-apps/plugin-dialog'
import {openUrl} from '@tauri-apps/plugin-opener'
import {useProjectStore} from '../stores/project'
import {useRecordStore} from '../stores/record'
import {useConfigStore} from '../stores/configStore'
import PasswordModal from '../components/PasswordModal.vue'
import ReleaseNotesModal from '../components/ReleaseNotesModal.vue'
import UpdateModal from '../components/UpdateModal.vue'
import {useUpdateStore} from '../stores/updateStore.js'
import {getNotesToShow} from '../data/releaseNotes'
import TitleBar from '../components/TitleBar.vue'
import RecentPathLabel from '../components/RecentPathLabel.vue'
import {useRecentStore} from '../stores/recentStore'
import {splitPath} from '../utils/pathLabel'
import {ChevronRight, Clock, ExternalLink, FileText, FolderOpen, Lock, Plus, RefreshCw, Trash2, TriangleAlert, X} from '@lucide/vue'

const router = useRouter()
const project = useProjectStore()
const config = useConfigStore()
const update = useUpdateStore()
const recent = useRecentStore()
const recordStore = useRecordStore()
// 왼쪽 오류 상자: 왼쪽 동작(새 파일 만들기·파일 열기)의 실패만 담는다.
const error = ref('')
// 최근 파일 항목을 열다 실패한 사유. 그 항목 아래에 적는다(path → 문구).
const recentErrors = ref({})

// 파일을 닫으며 생긴 문제(닫기 실패, 저장하지 못한 글)를 왼쪽 오류 상자에 덧붙인다.
// 마운트할 때만이 아니라 **계속** 본다. 닫기가 끝난 뒤 도착한 저장 실패(화면 전환 중의 마지막 저장)도
// 여기 붙어야 다음 파일의 작업 화면으로 따라가지 않는다. 보여 준 뒤 store 쪽은 비운다.
watch(
  () => [project.closeError, recordStore.pendingSaveError],
  ([closeMsg, saveMsg]) => {
    for (const msg of [closeMsg, saveMsg]) {
      if (msg) error.value = error.value ? `${error.value}\n${msg}` : msg
    }
    if (closeMsg) project.closeError = ''
    if (saveMsg) recordStore.pendingSaveError = ''
  },
  {immediate: true},
)

const recentRows = computed(() => recent.items.map(it => ({
  ...it,
  ...splitPath(it.path),
  missing: recent.missing[it.path] === true,
})))
const hasRecent = computed(() => recentRows.value.length > 0)

// 목록이 열 아래로 넘칠 때만 아래 끝을 흐리게 해 더 있다는 것을 보인다.
const listEl = ref(null)
const listFadeBottom = ref(false)
function updateListFade() {
  const el = listEl.value
  listFadeBottom.value = !!el && el.scrollTop + el.clientHeight < el.scrollHeight - 2
}
watch(recentRows, () => nextTick(updateListFade))

// 최근 목록이 비면 오른쪽 열이 빠지고 카드가 두 열(1000px)에서 한 열(480px)로 바뀐다. 그대로 두면 한
// 프레임에 튀므로, 열을 먼저 흐리게 지운 뒤 카드 폭을 이전 폭에서 새 폭으로 줄인다.
const cardEl = ref(null)
const recentLeaving = ref(false)
const RECENT_FADE_MS = 180
const CARD_SHRINK_MS = 260
// 애니메이션 도중(열이 흐려지는 사이)에 들어온 동작은 버리지도, 바로 실행하지도 않는다. 바로
// 실행하면 열이 애니메이션 없이 튀며 빠지고, 버리면 사용자의 조작(스위치 끄기 등)이 사라진다.
// 진행 중인 애니메이션이 끝난 뒤 차례로 실행한다.
let collapsing = null
function withRecentCollapse(action) {
  if (collapsing) return collapsing.then(() => withRecentCollapse(action))
  const card = cardEl.value
  const reduce = window.matchMedia?.('(prefers-reduced-motion: reduce)').matches
  if (!card || !hasRecent.value || reduce) return action()
  collapsing = runRecentCollapse(card, action).finally(() => { collapsing = null })
  return collapsing
}
async function runRecentCollapse(card, action) {
  recentLeaving.value = true
  try {
    await new Promise(r => setTimeout(r, RECENT_FADE_MS))
    const from = card.getBoundingClientRect().width
    action()
    await nextTick()
    if (hasRecent.value) return // 실패 등으로 목록이 남았다
    const to = card.getBoundingClientRect().width
    if (Math.abs(from - to) > 1) {
      card.animate([{width: `${from}px`, maxWidth: `${from}px`}, {width: `${to}px`, maxWidth: `${to}px`}],
          {duration: CARD_SHRINK_MS, easing: 'cubic-bezier(0.2, 0, 0, 1)'})
    }
  } finally {
    recentLeaving.value = false
  }
}
const clearRecent = () => withRecentCollapse(() => recent.clear())
const removeRecent = path => recent.items.length === 1
    ? withRecentCollapse(() => recent.remove(path))
    : recent.remove(path)
const toggleRecentEnabled = () => recent.enabled
    ? withRecentCollapse(() => recent.setEnabled(false))
    : recent.setEnabled(true)

/** 열기에 성공한 파일을 최근 목록에 남긴다. 실패해도 열기는 막지 않고 작업 화면 배너로 알린다. */
function recordRecent(locked) {
  try {
    recent.record(project.filePath, {locked})
  } catch (e) {
    project.openWarnings.push(`최근 파일 목록에 남기지 못했습니다. ${e}`)
  }
}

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
onMounted(async () => {
  update.loadCurrentVersion()
  recent.load()
  await recent.refreshExistence()
  await nextTick()
  updateListFade()
})

async function handleNew() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const path = await save({
      title: '새 생기부 파일 위치 선택',
      defaultPath: 'school_record.db',
      filters: [{name: 'SQLite DB', extensions: ['db']}],
    })
    if (!path) return
    await project.newProject(path)
    // 새 파일은 암호화되지 않은 채로 만들어진다.
    recordRecent(false)
    project.markReady()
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
  recentErrors.value = {}
  // 대화상자 실패는 열기 실패와 따로 받는다. 아래 catch로 보내면 아무것도 열지
  // 않았는데 closeProject를 부르게 된다.
  let path
  try {
    path = await open({
      title: '기존 생기부 파일 선택',
      filters: [{name: 'SQLite DB', extensions: ['db']}],
      multiple: false,
    })
  } catch (e) {
    error.value = `파일 선택 창을 열지 못했습니다: ${String(e)}`
    return
  }
  if (!path) return
  await openPath(path, (msg) => { error.value = msg })
}

/** 최근 파일 목록의 항목을 연다. 실패는 그 항목 아래에 적는다. */
async function handleOpenRecent(path) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  recentErrors.value = {}
  try {
    await openPath(path, (msg) => { recentErrors.value = {[path]: `열지 못했습니다: ${msg}`} })
  } finally {
    busy.value = false
  }
  // 실패했다면 그새 파일이 사라졌을 수 있다. 표시를 다시 맞춘다.
  if (recentErrors.value[path]) await recent.refreshExistence()
}

/** 고른 경로를 연다. 실패 문구는 report로 넘겨, 부른 자리(왼쪽 상자·목록 항목)에 적게 한다. */
async function openPath(path, report) {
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
    // 열기 오류를 먼저 적는다. 닫기마저 실패하면 그 오류는 closeProject가 closeError에 담아
    // 위 감시가 열기 오류 뒤에 덧붙인다.
    report(String(e))
    await project.closeProject().catch(() => {})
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

  // 마이그레이션이 끝난 뒤의 단계라 열기를 막지 않는다(실패는 배너로).
  // 암호화 여부는 openPath가 방금 이 파일에 대해 읽은 값이다.
  recordRecent(config.encryptionEnabled === true)

  // 변환 뒤에 파일 안의 옛 흔적이 정리됐는지 확인한다. 정리는 실패해도 열기를
  // 막지 않지만(다음에 열 때 다시 시도한다), 실패한 동안 파일에는 암호화되기 전의
  // 메모가 그대로 남아 있다. 알리지 않으면 사용자는 알 방법이 없다.
  try {
    await config.refreshEncryptionStatus()
    if (config.purgePending) {
      project.openWarnings.push(
          '파일 정리가 끝나지 않아, 암호화되기 전의 내용이 파일 안에 남아 있을 수 있습니다. ' +
          '프로그램 설정 화면에서 "지금 정리"를 눌러 다시 시도하실 수 있습니다.'
      )
    }
  } catch (e) {
    // 상태 조회 실패로 열기를 막지는 않는다. 다만 조용히 넘기면 안 된다 —
    // 이 값이 정리 미완료(평문 잔존)를 알리는 유일한 통로이고, 설정 화면은
    // 이 값을 다시 읽지 않는다. 못 읽었다는 사실 자체를 알린다.
    project.openWarnings.push(
        `파일 정리 상태를 확인하지 못했습니다. 암호화되기 전의 내용이 파일 안에 남아 ` +
        `있을 수 있으니, 프로그램 설정 화면에서 "지금 정리"를 한 번 눌러 주세요. ${e}`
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
  // 폴더)에서는 실패할 수 있다. 막아 버리면 멀쩡한 파일이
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
    project.markReady()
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
  project.markReady()
  router.push('/workspace')
}

async function handlePasswordCancel() {
  showPasswordModal.value = false
  // 실패는 closeProject가 closeError에 담아 위 감시가 보여 준다.
  await project.closeProject().catch(() => {})
}

</script>

<template>
  <div class="flex flex-col h-screen">
    <!-- 홈에서도 테마를 바꿀 수 있다. 연 파일이 없으므로 브라우저 저장소에만 남고,
         파일을 열면 그 파일(DB)의 값이 덮는다. -->
    <TitleBar show-theme @error="(m) => { error = m }"/>
    <div class="home-page">
      <!-- 유리 카드. 창 바탕의 무늬가 비친다(#52). 홈은 뒤가 멈춰 있어 흐림 비용이 없다.
           최근 파일이 있으면 카드가 넓어지고 세로 구분선 오른쪽에 목록 열이 붙는다(#58).
           창이 좁으면 목록 열을 통째로 숨겨 지금 홈과 같아진다 — 아래로 내려 보내지 않는다. -->
      <main ref="cardEl" class="home-card" :class="hasRecent ? 'home-card--recent' : ''">

        <!-- 왼쪽: 최근 파일이 없을 때의 홈 그대로 -->
        <div class="home-main">
          <!-- 앱 이름 -->
          <div class="flex flex-col items-center gap-4 mb-8 text-center">
            <img class="w-[72px] h-[72px] block" src="/app-icon.svg" alt="">
            <div>
              <h1 class="text-xl font-semibold text-ink m-0">All-in-One 학교생활기록부 에디터</h1>
              <p class="text-base text-ink-4 mt-1 mb-0">생기부를 체계적으로 작성하기 위한 교육용 프로그램</p>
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

          <!-- 에러: 왼쪽 동작의 실패, 그리고 최근 목록 자체(읽기·저장·확인)의 실패 -->
          <transition name="err">
            <div v-if="error || recent.error" role="alert" class="flex items-start gap-2 mt-4 px-4 py-3 rounded-btn text-base text-red leading-normal home-error">
              <TriangleAlert class="shrink-0 mt-px" :size="18" aria-hidden="true"/>
              <span class="flex flex-col gap-1">
                <span v-if="error" class="whitespace-pre-line">{{ error }}</span>
                <span v-if="recent.error">{{ recent.error }}</span>
              </span>
            </div>
          </transition>

          <!-- 부가 링크 -->
          <div class="flex gap-3 mt-8 pt-6 border-t border-line">
            <button type="button" class="btn-secondary flex-1 justify-center" @click="showUpdateModal = true">
              <RefreshCw :size="16" aria-hidden="true"/>
              업데이트 확인
              <span v-if="update.status === 'found'" class="badge badge--amber badge--new">New</span>
            </button>
            <button type="button" class="btn-secondary flex-1 justify-center" @click="openUrl('https://luminousky.com/teacher-utility-kit/neis-editor/')">
              <ExternalLink :size="16" aria-hidden="true"/>
              프로그램 소개
            </button>
          </div>

          <!-- 최근 파일 기록 켜기/끄기. 목록 열이 숨어도(기록 없음·끔·좁은 창) 다시 켤 수 있게 왼쪽에 둔다.
               이 컴퓨터의 웹뷰 저장소에만 남는 값이다(DB 설정 아님). 끄면 묻지 않고 기존 기록도 지운다. -->
          <div class="flex items-center gap-3 mt-5">
            <span id="recent-switch-label" class="flex-1 text-base text-ink-3">최근 파일 목록 기억하기</span>
            <button
                type="button"
                role="switch"
                class="ui-switch"
                :aria-checked="recent.enabled"
                aria-labelledby="recent-switch-label"
                @click="toggleRecentEnabled"
            >
              <span class="ui-switch-thumb"/>
            </button>
          </div>

          <!-- caption: 버전 표기 -->
          <p class="text-caption text-ink-4 text-center mt-6 mb-0">
            v{{ update.currentVersion }} ·
            <a class="text-ink-4 no-underline hover:underline" href="https://github.com/itmir913/School-Record-App/#%EB%9D%BC%EC%9D%B4%EC%84%A0%EC%8A%A4" target="_blank">Educational Use Only</a>
            · © luminousky
          </p>
        </div>

        <!-- 오른쪽: 최근 파일. 넘치면 이 열 안에서만 스크롤한다. -->
        <section v-if="hasRecent" class="home-recent" :class="recentLeaving ? 'home-recent--leaving' : ''" aria-labelledby="recent-title">
          <div class="flex items-center gap-2 mb-2 pl-2.5">
            <Clock :size="16" class="text-ink-4" aria-hidden="true"/>
            <h2 id="recent-title" class="text-base font-semibold text-ink-2 m-0">최근 파일</h2>
            <button
                type="button"
                class="recent-icon-btn ml-auto"
                aria-label="최근 목록 비우기 (파일은 지워지지 않음)"
                title="최근 목록 비우기 (파일은 지워지지 않음)"
                @click="clearRecent"
            >
              <Trash2 :size="16" aria-hidden="true"/>
            </button>
          </div>

          <ul ref="listEl" class="recent-list" :class="listFadeBottom ? 'recent-list--fade' : ''" @scroll="updateListFade">
            <li v-for="it in recentRows" :key="it.path" class="recent-row" :class="it.missing ? 'recent-row--missing' : ''">
              <button
                  type="button"
                  class="recent-open"
                  :disabled="it.missing || busy"
                  :title="it.missing ? '파일을 찾을 수 없습니다 — 옮겨졌거나 삭제되었을 수 있습니다' : it.path"
                  @click="handleOpenRecent(it.path)"
              >
                <FileText :size="18" class="shrink-0" :class="it.missing ? 'text-ink-5' : 'text-ink-4'" aria-hidden="true"/>
                <span class="flex flex-col min-w-0 flex-1 text-left">
                  <span class="flex items-center gap-1.5 min-w-0">
                    <span class="truncate text-base font-medium" :class="it.missing ? 'text-ink-5 line-through' : 'text-ink'">{{ it.name }}</span>
                    <span v-if="it.missing" class="sr-only">(파일을 찾을 수 없음)</span>
                    <Lock v-if="it.locked" :size="13" class="shrink-0 text-ink-4" aria-label="암호화된 파일"/>
                  </span>
                  <!-- caption: 경로 보조 정보. -->
                  <span class="min-w-0 text-caption text-ink-5" :class="it.missing ? 'line-through' : ''">
                    <RecentPathLabel :dir="it.dir"/>
                  </span>
                </span>
              </button>
              <button
                  type="button"
                  class="recent-icon-btn recent-remove"
                  :aria-label="`${it.name} 목록에서 제거 (파일은 지워지지 않음)`"
                  title="목록에서 제거 (파일은 지워지지 않음)"
                  @click="removeRecent(it.path)"
              >
                <X :size="16" aria-hidden="true"/>
              </button>
              <!-- 이 항목을 열다 실패한 사유. 파일 이름 시작 위치에 맞춰 들여 쓴다. -->
              <p v-if="recentErrors[it.path]" role="alert" class="recent-row-error">
                {{ recentErrors[it.path] }}
              </p>
            </li>
          </ul>
        </section>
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
  padding: 24px;
}

.home-card {
  position: relative;
  z-index: 1;
  width: 100%;
  max-width: 480px;
  background-color: var(--c-glass);
  backdrop-filter: var(--c-glass-blur);
  -webkit-backdrop-filter: var(--c-glass-blur);
  border: 1px solid var(--c-glass-edge);
  border-radius: var(--radius-modal);
  padding: 44px 40px 34px;
  box-shadow: inset 0 1px 0 var(--c-glass-hi), 0 24px 80px var(--c-modal-shadow);
}

/* 최근 파일이 있을 때: 왼쪽은 한 열 카드의 내용 폭 그대로, 오른쪽에 목록 열 */
.home-card--recent {
  max-width: 1000px;
  display: grid;
  grid-template-columns: 400px minmax(0, 1fr);
  column-gap: 40px;
}
.home-recent {
  display: flex;
  flex-direction: column;
  min-width: 0;
  padding-left: 32px;
  border-left: 1px solid var(--c-line);
  /* 높이는 왼쪽 열이 정한다. 목록은 그 안에서만 스크롤한다(height 0 + min-height 100%). */
  height: 0;
  min-height: 100%;
}
.home-recent { transition: opacity 180ms ease, transform 180ms ease; }
.home-recent--leaving { opacity: 0; transform: translateX(12px); pointer-events: none; }
@media (prefers-reduced-motion: reduce) {
  .home-recent { transition: none; }
}
/* 창이 좁으면 목록 열을 통째로 숨기고 지금 홈으로 돌아간다(아래로 내려 보내지 않는다). */
@media (max-width: 1080px) {
  .home-card--recent { display: block; max-width: 480px; }
  .home-recent { display: none; }
}

.recent-list {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  margin: 0;
  padding: 0;
  list-style: none;
  display: flex;
  flex-direction: column;
}
/* 아래로 더 있을 때만 끝을 흐린다 — 반쯤 잘린 행이 끝인지 이어지는지 알 수 있게. */
.recent-list--fade {
  mask-image: linear-gradient(to bottom, #000 calc(100% - 40px), transparent);
  -webkit-mask-image: linear-gradient(to bottom, #000 calc(100% - 40px), transparent);
}
.recent-row { display: flex; flex-wrap: wrap; align-items: center; border-radius: var(--radius-btn); }
.recent-row:hover, .recent-row:focus-within { background-color: var(--c-glass-hover); }
.recent-open {
  display: flex; align-items: center; gap: 0.75rem; flex: 1; min-width: 0;
  padding: 0.5rem 0.5rem 0.5rem 0.625rem;
  background: none; border: 0; border-radius: var(--radius-btn); cursor: pointer; color: inherit; font: inherit;
}
.recent-open:disabled { cursor: default; }
.recent-open:focus-visible { outline: 2px solid var(--c-blue); outline-offset: -2px; }
/* 목록 머리의 휴지통과 행의 ×가 같은 세로선에 오도록 둘 다 오른쪽 여백을 같게 둔다. */
.recent-icon-btn {
  display: inline-flex; align-items: center; justify-content: center;
  width: 28px; height: 28px; flex: 0 0 auto; margin-right: 0.375rem;
  border: 0; border-radius: var(--radius-btn); background: none; color: var(--c-ink-4); cursor: pointer;
}
.recent-icon-btn:hover { background-color: var(--c-glass-hover); color: var(--c-ink); }
.recent-icon-btn:focus-visible { outline: 2px solid var(--c-blue); outline-offset: 1px; }
.recent-remove { opacity: 0; }
.recent-row:hover .recent-remove,
.recent-row:focus-within .recent-remove,
.recent-row--missing .recent-remove { opacity: 1; }
/* 아이콘(18px) + 간격(0.75rem) + 왼쪽 여백만큼 들여 써 파일 이름과 같은 선에서 시작한다. */
.recent-row-error {
  flex-basis: 100%;
  margin: 0;
  padding: 0 calc(28px + 0.375rem) 0.5rem calc(0.625rem + 18px + 0.75rem);
  font-size: 1rem;
  line-height: 1.5;
  color: var(--c-red);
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
  border: 1px solid var(--c-red-edge);
}

.err-enter-from, .err-leave-to {
  opacity: 0;
  transform: translateY(4px);
}

.err-enter-active, .err-leave-active {
  transition: all 0.2s;
}
</style>
