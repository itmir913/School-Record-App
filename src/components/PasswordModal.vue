<script setup>
import {ref, computed, watch} from 'vue'
import {Lock, Eye, EyeOff, AlertTriangle} from '@lucide/vue'
import {useEscapeKey} from '../composables/useEscapeKey.js'
import { useModalFocus } from '../composables/useModalFocus.js'
import { ref as vueRef } from 'vue'

const props = defineProps({
  // 'unlock' | 'setup' | 'change'
  mode: {type: String, required: true},
  error: {type: String, default: ''},
  loading: {type: Boolean, default: false},
})

const emit = defineEmits(['submit', 'cancel'])

// 진행 중에는 취소를 막는다 — 취소 버튼도 같은 조건으로 비활성화되어 있다.
// ESC만 열어두면 잠금 해제 도중에 파일이 닫혀 열기 절차가 중간에 끊긴다.
useEscapeKey(() => {
  if (!props.loading) emit('cancel')
})

const password = ref('')
const newPassword = ref('')
const confirmPassword = ref('')
const showPassword = ref(false)
const showNewPassword = ref(false)
const showConfirmPassword = ref(false)
const localError = ref('')

const isSetupMode = computed(() => props.mode === 'setup')
const isChangeMode = computed(() => props.mode === 'change')

// 새로 설정하는 비밀번호의 최소 길이. 백엔드(crypto.rs MIN_PASSWORD_LEN)와 같은 값이며,
// 최종 판정도 백엔드가 한다. 여기서 먼저 막는 것은 왕복 없이 바로 알려주기 위해서다.
const MIN_PASSWORD_LENGTH = 4

// 코드 포인트로 센다. "가나다"는 9바이트지만 3글자이므로, 백엔드의 chars().count()와
// 세는 기준을 맞춰야 화면과 서버의 판정이 갈리지 않는다.
function charLength(value) {
  return [...value].length
}

const title = computed(() => {
  if (props.mode === 'unlock') return '비밀번호 확인'
  if (props.mode === 'setup') return '암호화 비밀번호 설정'
  return '비밀번호 변경'
})

const passwordPlaceholder = computed(() => {
  if (props.mode === 'change') return '현재 비밀번호'
  if (props.mode === 'setup') return `비밀번호 입력 (최소 ${MIN_PASSWORD_LENGTH}자)`
  return '비밀번호 입력'
})

const submitLabel = computed(() => {
  if (props.mode === 'unlock') return '잠금 해제'
  if (props.mode === 'setup') return '암호화 활성화'
  return '비밀번호 변경'
})

watch(() => props.error, (val) => {
  if (val) localError.value = val
})

function validate() {
  localError.value = ''
  if (!password.value) {
    localError.value = '비밀번호를 입력해주세요.'
    return false
  }

  if (isSetupMode.value) {
    // 하한은 새로 정하는 비밀번호에만 건다. 잠금 해제(unlock)에 걸면 이 규칙이
    // 생기기 전에 짧은 비밀번호로 암호화한 파일을 열 수 없게 된다.
    if (charLength(password.value) < MIN_PASSWORD_LENGTH) {
      localError.value = `비밀번호는 최소 ${MIN_PASSWORD_LENGTH}자 이상이어야 합니다.`
      return false
    }
    if (password.value !== confirmPassword.value) {
      localError.value = '비밀번호와 확인 비밀번호가 일치하지 않습니다.'
      return false
    }
  }

  if (isChangeMode.value) {
    if (!newPassword.value) {
      localError.value = '새 비밀번호를 입력해주세요.'
      return false
    }
    if (charLength(newPassword.value) < MIN_PASSWORD_LENGTH) {
      localError.value = `새 비밀번호는 최소 ${MIN_PASSWORD_LENGTH}자 이상이어야 합니다.`
      return false
    }
    if (newPassword.value !== confirmPassword.value) {
      localError.value = '새 비밀번호와 확인 비밀번호가 일치하지 않습니다.'
      return false
    }
  }

  return true
}

function handleSubmit() {
  // 버튼은 loading 중 비활성이지만 입력칸의 Enter는 막히지 않는다. 두 번 보내면
  // 열기 절차가 두 번 돌고, 비밀번호 변경은 두 번째 요청이 옛 비밀번호로 실패한다.
  if (props.loading) return
  if (!validate()) return
  if (props.mode === 'unlock') {
    emit('submit', {password: password.value})
  } else if (props.mode === 'setup') {
    emit('submit', {password: password.value})
  } else {
    emit('submit', {oldPassword: password.value, newPassword: newPassword.value})
  }
}

function handleCancel() {
  emit('cancel')
}

const dialogRef = vueRef(null)
useModalFocus(dialogRef)
</script>

<!-- BaseModal을 쓰지 않는다: BaseModal은 ESC·닫기 단추로 언제나 닫히는데, 이 모달은
     잠금 해제 진행 중(loading)에는 닫기를 막아야 한다. 같은 클래스(modal-*)로 모양만 맞춘다. -->
<template>
  <div class="modal-overlay z-[100]">
    <div class="modal-container max-w-[520px]" ref="dialogRef" role="dialog" aria-modal="true" aria-labelledby="passwordmodal-title" tabindex="-1">

      <div class="modal-hdr justify-start gap-4">
        <div class="flex items-center justify-center size-10 rounded-btn bg-glass-hover text-ink-3 shrink-0">
          <Lock :size="20"/>
        </div>
        <div>
          <h2 id="passwordmodal-title" class="modal-title">{{ title }}</h2>
          <p v-if="mode === 'unlock'" class="text-base text-ink-4 m-0">이 파일은 암호화되어 있습니다.</p>
          <p v-else-if="mode === 'setup'" class="text-base text-ink-4 m-0">암호화 비밀번호를 입력하세요.</p>
          <p v-else class="text-base text-ink-4 m-0">현재 비밀번호와 새 비밀번호를 입력하세요.</p>
        </div>
      </div>

      <div class="px-6 py-5">
      <!-- 비밀번호 분실 경고 (setup 모드) -->
      <div v-if="mode === 'setup'"
           class="flex items-center gap-2 px-4 py-3 rounded-btn bg-amber/[0.08] text-base text-amber leading-normal mb-5">
        <AlertTriangle :size="16" class="shrink-0 mt-0.5"/>
        <span>비밀번호를 분실하면 데이터를 <strong><span class="underline">절대로</span></strong>
          복구할 수 없습니다. 반드시 안전한 곳에 보관하세요.</span>
      </div>

      <div class="flex flex-col gap-4">
        <!-- 현재/기존 비밀번호 -->
        <div class="flex flex-col gap-2">
          <label for="pw-current" class="text-base font-medium text-ink-3">{{ mode === 'change' ? '현재 비밀번호' : '비밀번호' }}</label>
          <div class="relative">
            <input
                id="pw-current"
                :type="showPassword ? 'text' : 'password'"
                v-model="password"
                :placeholder="passwordPlaceholder"
                class="ui-input pr-10 placeholder:text-ink-5"
                @keydown.enter="handleSubmit"
                autofocus
            />
            <button type="button"
                    class="absolute right-1 top-0 size-control justify-center bg-transparent border-none text-ink-5 cursor-pointer flex items-center transition-colors hover:text-ink-3"
                    :aria-pressed="showPassword"
                    :aria-label="showPassword ? '비밀번호 숨기기' : '비밀번호 보기'"
                    @click="showPassword = !showPassword">
              <Eye v-if="!showPassword" :size="16"/>
              <EyeOff v-else :size="16"/>
            </button>
          </div>
        </div>

        <!-- 새 비밀번호 (change 모드) -->
        <div v-if="mode === 'change'" class="flex flex-col gap-2">
          <label for="pw-new" class="text-base font-medium text-ink-3">새 비밀번호</label>
          <div class="relative">
            <input
                id="pw-new"
                :type="showNewPassword ? 'text' : 'password'"
                v-model="newPassword"
                :placeholder="`새 비밀번호 입력 (최소 ${MIN_PASSWORD_LENGTH}자)`"
                class="ui-input pr-10 placeholder:text-ink-5"
                @keydown.enter="handleSubmit"
            />
            <button type="button"
                    class="absolute right-1 top-0 size-control justify-center bg-transparent border-none text-ink-5 cursor-pointer flex items-center transition-colors hover:text-ink-3"
                    :aria-pressed="showNewPassword"
                    :aria-label="showNewPassword ? '비밀번호 숨기기' : '비밀번호 보기'"
                    @click="showNewPassword = !showNewPassword">
              <Eye v-if="!showNewPassword" :size="16"/>
              <EyeOff v-else :size="16"/>
            </button>
          </div>
        </div>

        <!-- 비밀번호 확인 (setup/change 모드) -->
        <div v-if="mode === 'setup' || mode === 'change'" class="flex flex-col gap-2">
          <label for="pw-confirm" class="text-base font-medium text-ink-3">{{ mode === 'setup' ? '비밀번호 확인' : '새 비밀번호 확인' }}</label>
          <div class="relative">
            <input
                id="pw-confirm"
                :type="showConfirmPassword ? 'text' : 'password'"
                v-model="confirmPassword"
                :placeholder="mode === 'setup' ? '비밀번호 재입력' : '새 비밀번호 재입력'"
                class="ui-input pr-10 placeholder:text-ink-5"
                @keydown.enter="handleSubmit"
            />
            <button type="button"
                    class="absolute right-1 top-0 size-control justify-center bg-transparent border-none text-ink-5 cursor-pointer flex items-center transition-colors hover:text-ink-3"
                    :aria-pressed="showConfirmPassword"
                    :aria-label="showConfirmPassword ? '비밀번호 숨기기' : '비밀번호 보기'"
                    @click="showConfirmPassword = !showConfirmPassword">
              <Eye v-if="!showConfirmPassword" :size="16"/>
              <EyeOff v-else :size="16"/>
            </button>
          </div>
        </div>

        <!-- 오류 메시지 -->
        <transition
            enter-from-class="opacity-0 translate-y-1"
            enter-active-class="transition-all duration-200"
            leave-to-class="opacity-0 translate-y-1"
            leave-active-class="transition-all duration-200"
        >
          <div v-if="localError"
               class="flex items-center msg-error gap-2">
            <AlertTriangle :size="15" class="shrink-0 mt-0.5"/>
            {{ localError }}
          </div>
        </transition>
      </div>

      </div>

      <div class="modal-ftr justify-end gap-2">
        <button type="button" class="btn-secondary" @click="handleCancel" :disabled="loading">
          {{ mode === 'unlock' ? '뒤로 가기' : '취소' }}
        </button>
        <button type="button" class="btn-primary" @click="handleSubmit" :disabled="loading">
          <span v-if="loading" class="w-4 h-4 border-2 border-white/30 border-t-white rounded-full animate-spin"/>
          <span v-else>{{ submitLabel }}</span>
        </button>
      </div>
    </div>
  </div>
</template>
