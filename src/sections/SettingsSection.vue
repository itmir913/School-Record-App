<script setup>
import {ref} from 'vue'
import {AlertTriangle, Eraser, FileOutput, KeyRound, Moon, Shield, ShieldOff, Sun, Loader2} from '@lucide/vue'
import {useConfigStore} from '../stores/configStore'
import BaseModal from '../components/BaseModal.vue'
import PasswordModal from '../components/PasswordModal.vue'
import UiSegmented from '../components/ui/UiSegmented.vue'

const themeOptions = [
  {value: 'dark', label: '다크', icon: Moon},
  {value: 'light', label: '라이트', icon: Sun},
]

const config = useConfigStore()

const showPasswordModal = ref(false)
const passwordModalMode = ref('setup')
const passwordError = ref('')
// 테마·구분자 저장 실패를 알린다. 예전에는 실패해도 아무 표시가 없었다.
const settingError = ref('')

async function changeTheme(mode) {
  settingError.value = ''
  try {
    await config.setTheme(mode)
  } catch (e) {
    settingError.value = `설정을 저장하지 못했습니다: ${e}`
  }
}

async function changeExportSeparator(value) {
  settingError.value = ''
  try {
    await config.setExportCSeparator(value)
  } catch (e) {
    settingError.value = `설정을 저장하지 못했습니다: ${e}`
  }
}
const passwordLoading = ref(false)
const statusEncryptMessage = ref('')
// 커밋 뒤 마무리 단계(백업 삭제·키 적용·파일 정리)의 경고. 작업은 이미 성공했다.
const statusEncryptWarning = ref('')
const confirmEncryptDisable = ref(false)
const disableEncryptLoading = ref(false)
const purgeLoading = ref(false)

// 파일을 열 때 자동으로 재시도하지만, 그것마저 실패하면 표시가 남는다.
// 원인(디스크 여유 공간 등)을 해결한 뒤 파일을 닫았다 열지 않고도 정리할 수 있게 한다.
async function handleRetryPurge() {
  purgeLoading.value = true
  statusEncryptMessage.value = ''
  statusEncryptWarning.value = ''
  try {
    const warnings = await config.retryEncryptionPurge()
    statusEncryptMessage.value = '파일 정리를 완료했습니다.'
    showFinishWarnings(warnings)
  } catch (e) {
    statusEncryptMessage.value = '오류: ' + String(e)
  } finally {
    purgeLoading.value = false
  }
}

// 작업은 성공했지만 마무리 단계(파일 정리·상태 다시 읽기 등) 일부가 실패한 경우를 알린다.
function showFinishWarnings(warnings) {
  if (warnings.length > 0) {
    statusEncryptWarning.value = '작업은 완료됐지만 마무리 단계 일부가 실패했습니다.\n' + warnings.join('\n')
  }
}

function openSetup() {
  passwordModalMode.value = 'setup'
  passwordError.value = ''
  statusEncryptMessage.value = ''
  statusEncryptWarning.value = ''
  showPasswordModal.value = true
}

function openChange() {
  passwordModalMode.value = 'change'
  passwordError.value = ''
  statusEncryptMessage.value = ''
  statusEncryptWarning.value = ''
  showPasswordModal.value = true
}

async function handleDisable() {
  if (!confirmEncryptDisable.value) {
    confirmEncryptDisable.value = true
    return
  }
  confirmEncryptDisable.value = false
  disableEncryptLoading.value = true
  statusEncryptMessage.value = ''
  statusEncryptWarning.value = ''
  try {
    const warnings = await config.disableEncryption()
    statusEncryptMessage.value = '암호화가 비활성화되었습니다.'
    showFinishWarnings(warnings)
  } catch (e) {
    statusEncryptMessage.value = '오류: ' + String(e)
  } finally {
    disableEncryptLoading.value = false
  }
}

async function handlePasswordSubmit(payload) {
  passwordError.value = ''
  statusEncryptWarning.value = ''
  passwordLoading.value = true
  try {
    let warnings
    if (passwordModalMode.value === 'setup') {
      warnings = await config.enableEncryption(payload.password)
      statusEncryptMessage.value = '암호화가 활성화되었습니다.'
    } else {
      warnings = await config.changeEncryptionPassword(payload.oldPassword, payload.newPassword)
      statusEncryptMessage.value = '비밀번호가 변경되었습니다.'
    }
    showFinishWarnings(warnings)
    showPasswordModal.value = false
  } catch (e) {
    passwordError.value = String(e)
  } finally {
    passwordLoading.value = false
  }
}
</script>

<template>
  <div class="flex flex-col h-full overflow-hidden box-border">

    <!-- 설정 저장 실패 알림 -->
    <div
        v-if="settingError || config.preferencesError"
        class="px-10 py-2 border-b border-line-2 shrink-0 bg-amber/[0.08]"
    >
      <p class="text-base text-amber m-0">{{ settingError || config.preferencesError }}</p>
    </div>

    <!-- 섹션 헤더 -->
    <div class="page-hdr">
      <div class="min-w-0">
        <h2 class="page-title">프로그램 설정(Settings)</h2>
        <p class="page-desc">프로그램의 기본 설정을 관리합니다.</p>
      </div>
    </div>

    <div class="page-body">
     <div class="flex flex-col gap-4">

      <!-- 테마 설정 카드 -->
      <div class="card">
        <div class="flex items-center gap-4 mb-5">
          <div class="flex items-center justify-center size-10 rounded-btn shrink-0 bg-glass-hover text-ink-3">
            <Sun v-if="config.theme === 'light'" :size="20"/>
            <Moon v-else :size="20"/>
          </div>
          <div class="flex flex-col gap-1.5">
            <h3 class="text-lg font-semibold text-ink m-0">테마</h3>
            <p class="text-base text-ink-4 m-0">화면 색상 모드를 선택합니다.</p>
          </div>
        </div>

        <UiSegmented
            :model-value="config.theme"
            name="theme"
            label="테마"
            :options="themeOptions"
            @update:model-value="changeTheme"
        />
      </div>

      <!-- 내보내기 옵션 카드 -->
      <div class="card">
        <div class="flex items-center gap-4 mb-5">
          <div class="flex items-center justify-center size-10 rounded-btn shrink-0 bg-glass-hover text-ink-3">
            <FileOutput :size="20"/>
          </div>
          <div class="flex flex-col gap-1.5">
            <h3 class="text-lg font-semibold text-ink m-0">내보내기 옵션</h3>
            <p class="text-base text-ink-4 m-0">내보내기 형식별 기본 설정입니다.</p>
          </div>
        </div>

        <div class="flex flex-col gap-2">
          <p class="text-base font-semibold text-ink-3 m-0">C타입 — 최종 나이스(NEIS) 문장 형식</p>
          <p class="text-base text-ink-4 m-0 leading-relaxed">학생의 모든 활동 기록을 하나의 문장으로 결합할 때 사용할 구분 문자를 설정합니다.</p>
          <div class="flex items-center gap-3 mt-2">
            <label for="export-c-separator" class="text-base text-ink-4 whitespace-nowrap">활동 구분자</label>
            <select
                id="export-c-separator"
                class="ui-input w-auto cursor-pointer"
                :value="config.exportCSeparatorKey"
                @change="changeExportSeparator($event.target.value)"
            >
              <option value="space">공백</option>
              <option value="newline">줄바꿈 (↵)</option>
              <option value="double_newline">빈 줄 (↵↵)</option>
            </select>
          </div>
        </div>
      </div>

      <!-- 암호화 설정 카드 -->
      <div class="card">

        <!-- 카드 헤더 -->
        <div class="flex items-center gap-4 mb-5">
          <div class="flex items-center justify-center size-10 rounded-btn shrink-0 bg-glass-hover text-ink-3">
            <Shield v-if="config.encryptionEnabled" :size="20"/>
            <ShieldOff v-else :size="20"/>
          </div>
          <div class="flex flex-col gap-1.5">
            <h3 class="text-lg font-semibold text-ink m-0">데이터 암호화</h3>
            <p class="text-base text-ink-4 m-0">학생 개인정보와 학교생활기록부 내용을 암호화하여 보호합니다.</p>
          </div>
          <!-- badge: 암호화 활성화 상태 뱃지 -->
          <div
              :class="[
                'ml-auto badge shrink-0',
                config.encryptionEnabled ? 'badge--green' : ''
              ]"
          >
            {{ config.encryptionEnabled ? '활성화됨' : '비활성화됨' }}
          </div>
        </div>

        <!-- 경고 문구 -->
        <div class="flex items-center gap-2 px-4 py-3 rounded-btn bg-amber/[0.08] text-base text-amber leading-relaxed mb-5">
          <AlertTriangle :size="16" class="shrink-0"/>
          <span>
            비밀번호 분실 시
            <strong><span class="underline">어떠한 방법으로도</span></strong>
            데이터를 복구할 수 없습니다.
            비밀번호를 잊지 않도록 반드시 주의해 주세요.
          </span>
        </div>

        <!-- 정리 미완료 알림 -->
        <div
            v-if="config.purgePending"
            class="flex items-start gap-2 px-4 py-3 rounded-btn bg-amber/[0.08] text-base text-amber leading-relaxed mb-5"
        >
          <AlertTriangle :size="16" class="shrink-0 mt-1"/>
          <div class="flex flex-col items-start gap-3">
            <span>
              <strong>파일 정리가 끝나지 않았습니다.</strong>
              파일 안에 이전 데이터의 흔적이 남아 있을 수 있습니다.
              암호화를 켜거나 메모를 변환한 직후라면 그 흔적은 암호화되기 전의 내용이며,
              파일을 가져간 사람이 비밀번호 없이도 볼 수 있습니다.
              파일을 다시 열면 자동으로 다시 시도합니다.
              정리가 계속 실패하는 원인은 아래 버튼을 누르면 확인할 수 있습니다.
            </span>
            <button
                type="button"
                class="btn-secondary"
                :disabled="purgeLoading"
                @click="handleRetryPurge"
            >
              <Eraser :size="16"/>
              {{ purgeLoading ? '정리 중…' : '지금 정리' }}
            </button>
          </div>
        </div>

        <!-- 버튼 -->
        <div class="flex gap-2 flex-wrap">
          <button
              type="button"
              v-if="!config.encryptionEnabled"
              class="btn-primary"
              @click="openSetup"
          >
            <Shield :size="16"/>
            암호화 활성화
          </button>
          <template v-else>
            <button
                type="button"
                class="btn-secondary"
                :disabled="disableEncryptLoading"
                @click="openChange"
            >
              <KeyRound :size="16"/>
              비밀번호 변경
            </button>
            <button
                type="button"
                v-if="!confirmEncryptDisable"
                class="btn-danger"
                :disabled="disableEncryptLoading"
                @click="handleDisable"
            >
              <ShieldOff :size="16"/>
              암호화 비활성화
            </button>
            <div v-else class="flex flex-row items-center gap-2">
              <div class="flex items-center gap-2 bg-red/[0.07] rounded-btn h-control px-4">
                <AlertTriangle :size="16" class="text-red shrink-0"/>
                <span class="text-base font-semibold text-red">암호화를 정말 비활성화하시겠습니까?</span>
              </div>
              <div class="flex items-center gap-2">
                <button
                    type="button"
                    class="btn-secondary"
                    :disabled="disableEncryptLoading"
                    @click="confirmEncryptDisable = false"
                >
                  취소
                </button>
                <button
                    type="button"
                    class="btn-danger-fill"
                    :disabled="disableEncryptLoading"
                    @click="handleDisable"
                >
                  {{ disableEncryptLoading ? '처리 중…' : '비활성화' }}
                </button>
              </div>
            </div>
          </template>
        </div>

        <!-- 상태 메시지 -->
        <transition
            enter-from-class="opacity-0"
            leave-to-class="opacity-0"
            enter-active-class="transition-opacity duration-300"
            leave-active-class="transition-opacity duration-300"
        >
          <p
              v-if="statusEncryptMessage"
              :class="['mt-4 text-base font-medium m-0', statusEncryptMessage.startsWith('오류') ? 'text-red' : 'text-green']"
          >
            {{ statusEncryptMessage }}
          </p>
        </transition>
        <p v-if="statusEncryptWarning" class="text-base text-amber m-0 whitespace-pre-line">
          {{ statusEncryptWarning }}
        </p>
      </div>
     </div>
    </div>

    <!-- 해제·정리 중에는 화면 전체를 잠근다. 닫는 길이 없고 끝나면 사라진다. -->
    <BaseModal
        v-if="disableEncryptLoading || purgeLoading"
        :title="disableEncryptLoading ? '암호화를 해제하는 중' : '파일을 정리하는 중'"
        max-width="420px"
        :show-close="false"
        :busy="true"
    >
      <div class="px-6 py-6 flex items-center gap-3" role="status">
        <Loader2 :size="20" class="shrink-0 animate-spin text-blue" aria-hidden="true"/>
        <p class="text-base text-ink-3 m-0">잠시만 기다려 주세요.</p>
      </div>
    </BaseModal>

    <!-- 비밀번호 모달 -->
    <PasswordModal
        v-if="showPasswordModal"
        :mode="passwordModalMode"
        :error="passwordError"
        :loading="passwordLoading"
        @submit="handlePasswordSubmit"
        @cancel="showPasswordModal = false"
    />
  </div>
</template>
