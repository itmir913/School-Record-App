<script setup>
import {onBeforeUnmount, ref} from 'vue'
import {openUrl} from '@tauri-apps/plugin-opener'
import {Check, Code, Copy, ExternalLink, ShieldCheck} from '@lucide/vue'

const HOMEPAGE = 'https://luminousky.com/teacher-utility-kit/neis-editor/'
const REPOSITORY = 'https://github.com/itmir913/School-Record-App'
// 저장소의 LICENSE.md를 가리킨다. 라이선스 원문(PolyForm Noncommercial)으로 바로 보내면
// 이 앱에 어떻게 적용되는지는 알 수 없다 — 저장소 문서가 그 설명까지 담는다.
const LICENSE_URL = 'https://github.com/itmir913/School-Record-App/blob/master/LICENSE.md'
const PRIVACY_URL = 'https://github.com/itmir913/School-Record-App/blob/master/PRIVACY.md'
const CONTACT_EMAIL = 'hello@luminousky.com'

// 링크를 열지 못하는 환경(기본 브라우저 미등록 등)에서 버튼이 아무 반응도 없는
// 것처럼 보이면 안 된다. 실패하면 주소를 그대로 보여 준다.
const linkError = ref('')

async function open(url) {
  linkError.value = ''
  try {
    await openUrl(url)
  } catch {
    linkError.value = url
  }
}

// 메일 클라이언트가 없는 PC가 흔하다. mailto로 여는 대신 주소를 복사하게 한다.
const copied = ref(false)
const copyError = ref('')
let copyTimer = null

async function copyEmail() {
  copyError.value = ''
  try {
    await navigator.clipboard.writeText(CONTACT_EMAIL)
    copied.value = true
    clearTimeout(copyTimer)
    copyTimer = setTimeout(() => { copied.value = false }, 1500)
  } catch {
    copyError.value = '복사하지 못했습니다. 주소를 직접 드래그해 복사해 주세요.'
  }
}

onBeforeUnmount(() => clearTimeout(copyTimer))
</script>

<template>
  <div class="flex flex-col gap-4">
    <dl class="grid grid-cols-[auto_1fr] gap-x-5 gap-y-2.5 m-0 text-base">
      <dt class="text-ink-4 m-0">개발자</dt>
      <dd class="text-ink-2 m-0">luminousky</dd>

      <!-- 복사 단추 때문에 이 행만 높다. 이름을 가운데로 맞춰 값과 같은 줄에 놓는다. -->
      <dt class="text-ink-4 m-0 self-center">문의</dt>
      <dd class="text-ink-2 m-0 flex items-center gap-2.5 flex-wrap">
        <span class="select-text break-all">{{ CONTACT_EMAIL }}</span>
        <button type="button" class="btn-ghost-sm"
                :aria-label="copied ? '복사됨' : '이메일 주소 복사'"
                :title="copied ? '복사됨' : '이메일 주소 복사'"
                @click="copyEmail">
          <Check v-if="copied" :size="16" class="text-green" aria-hidden="true"/>
          <Copy v-else :size="16" aria-hidden="true"/>
        </button>
        <span class="sr-only" aria-live="polite">{{ copied ? '이메일 주소를 복사했습니다' : '' }}</span>
        <span v-if="copyError" role="alert" class="text-base text-red">{{ copyError }}</span>
      </dd>

      <dt class="text-ink-4 m-0">라이선스</dt>
      <dd class="text-ink-2 m-0">
        PolyForm Noncommercial 1.0.0 — 교육·비상업 목적으로만 무료로 사용할 수 있습니다.
      </dd>
    </dl>

    <div class="flex gap-2.5 flex-wrap">
      <button type="button"
          class="flex items-center gap-2 h-control px-4 rounded-btn border border-line bg-transparent text-base text-ink-3 cursor-pointer transition-colors hover:bg-glass-hover hover:text-ink"
          @click="open(HOMEPAGE)"
      >
        <ExternalLink :size="15"/>
        공식 페이지
      </button>
      <button type="button"
          class="flex items-center gap-2 h-control px-4 rounded-btn border border-line bg-transparent text-base text-ink-3 cursor-pointer transition-colors hover:bg-glass-hover hover:text-ink"
          @click="open(REPOSITORY)"
      >
        <Code :size="15"/>
        GitHub
      </button>
      <button type="button"
          class="flex items-center gap-2 h-control px-4 rounded-btn border border-line bg-transparent text-base text-ink-3 cursor-pointer transition-colors hover:bg-glass-hover hover:text-ink"
          @click="open(PRIVACY_URL)"
      >
        <ShieldCheck :size="15"/>
        개인정보처리방침
      </button>
      <button type="button"
          class="flex items-center gap-2 h-control px-4 rounded-btn border border-line bg-transparent text-base text-ink-3 cursor-pointer transition-colors hover:bg-glass-hover hover:text-ink"
          @click="open(LICENSE_URL)"
      >
        <ExternalLink :size="15"/>
        라이선스
      </button>
    </div>

    <p v-if="linkError" class="text-base text-ink-4 m-0 leading-relaxed">
      브라우저를 열지 못했습니다. 아래 주소를 직접 입력해 주세요.<br>
      <span class="text-ink-3 select-text break-all">{{ linkError }}</span>
    </p>
  </div>
</template>
