<script setup>
import {computed, onBeforeUnmount, ref} from 'vue'
import {revealItemInDir} from '@tauri-apps/plugin-opener'
import {splitPath} from '../utils/pathLabel'
import {
  BookOpen,
  BookMarked,
  Camera,
  Check,
  CircleAlert,
  ClipboardList,
  FileInput,
  FileOutput,
  FolderOpen,
  GitBranch,
  Layers,
  LayoutDashboard,
  Loader2,
  PenLine,
  Replace,
  SpellCheck,
  ScanSearch,
  Blend,
  RefreshCw,
  Rocket,
  Settings,
  Users,
  X,
} from '@lucide/vue'
import {useRouter} from 'vue-router'
import {WebviewWindow} from '@tauri-apps/api/webviewWindow'
import {useUpdateStore} from '../stores/updateStore.js'
import {useSnapshotStore} from '../stores/snapshot.js'
import {useRecordStore} from '../stores/record.js'
import {useSpellcheckStore} from '../stores/spellcheck.js'

const props = defineProps({
  collapsed: Boolean,
  activeSection: String,
  filePath: String,
})

const emit = defineEmits(['update:collapsed', 'select', 'snapshot-error'])

const router = useRouter()
const update = useUpdateStore()
const snapshotStore = useSnapshotStore()
const recordStore = useRecordStore()
const spellcheck = useSpellcheckStore()
// 다른 화면에 가 있어도 검사가 도는 것을 알 수 있게 메뉴에 스피너를 단다.
const isBusy = (id) => id === 'spellcheck' && spellcheck.running

// 빠른 저장: 메모 없이 즉시 스냅샷을 만든다. 결과는 아이콘(성공=초록 체크,
// 실패=빨간 경고)과 aria-live로 알리고, 실패는 작업 화면 배너에도 띄운다.
const quickState = ref('idle') // idle | saving | done | error
const quickError = ref('')
const quickAnnounce = ref('')
let quickTimer = null

function resetQuickLater(ms) {
  clearTimeout(quickTimer)
  quickTimer = setTimeout(() => {
    quickState.value = 'idle'
    quickError.value = ''
    quickAnnounce.value = ''
  }, ms)
}

async function quickSave() {
  if (quickState.value === 'saving') return
  clearTimeout(quickTimer)
  quickState.value = 'saving'
  quickError.value = ''
  quickAnnounce.value = ''
  try {
    // 방금 친 글이 빠진 스냅샷을 만들지 않는다. 저장하지 못하면 스냅샷도 만들지 않고 알린다.
    await recordStore.flushScreen()
    await snapshotStore.createSnapshot('')
    quickState.value = 'done'
    quickAnnounce.value = '스냅샷을 저장했습니다'
    resetQuickLater(1500)
  } catch (e) {
    quickState.value = 'error'
    quickError.value = String(e)
    quickAnnounce.value = `스냅샷을 저장하지 못했습니다. ${e}`
    emit('snapshot-error', String(e))
    resetQuickLater(4000)
  }
}

onBeforeUnmount(() => clearTimeout(quickTimer))

const fileName = computed(() => {
  if (!props.filePath) return ''
  return splitPath(props.filePath).name
})

function select(section) {
  emit('select', section)
}

async function openFolder() {
  if (props.filePath) {
    await revealItemInDir(props.filePath)
  }
}

async function openManual() {
  const existing = await WebviewWindow.getByLabel('manual')
  if (existing) {
    await existing.setFocus()
    return
  }
  new WebviewWindow('manual', {
    url: '/manual.html',
    title: '사용 매뉴얼 — All-in-One 학교생활기록부 에디터',
    // 앱 창(tauri.conf.json의 windows[0])과 같은 크기. 설정 파일에 두면 앱 시작 때 같이 열려 여기서 만든다.
    width: 1360,
    height: 720,
    minWidth: 900,
    minHeight: 600,
    resizable: true,
    center: true,
  })
}

const navGroups = [
  {
    items: [
      {id: 'overview', label: '개요', icon: LayoutDashboard},
      {id: 'manual', label: '매뉴얼', icon: BookMarked},
      {id: 'quickstart', label: '빠른 시작', icon: Rocket},
    ],
  },
  {
    items: [
      {id: 'student', hue: 'hue-student', label: '학생 관리', icon: Users},
      {id: 'area', hue: 'hue-area', label: '영역 관리', icon: Layers},
      {id: 'activity', hue: 'hue-activity', label: '활동 관리', icon: BookOpen},
    ],
  },
  {
    items: [
      {id: 'record', hue: 'hue-record', label: '생기부 작성', icon: PenLine},
    ],
  },
  {
    items: [
      {id: 'spellcheck', label: '맞춤법 검사', icon: SpellCheck},
      {id: 'similarity', label: '유사도 검증', icon: Blend},
      {id: 'inspect', label: '기재 유의어 점검', icon: ScanSearch},
      {id: 'replace', label: '텍스트 치환', icon: Replace},
      {id: 'checklist', label: '활동 체크리스트', icon: ClipboardList},
    ],
  },
  {
    items: [
      {id: 'import', label: '가져오기', icon: FileInput},
      {id: 'export', label: '내보내기', icon: FileOutput},
    ],
  },
]
</script>


<template>
  <aside
      class="flex flex-col glass-soft border-r border-glass-edge text-ink-3 transition-[width] duration-150 ease-out overflow-hidden shrink-0"
      :class="collapsed ? 'w-(--rail-w)' : 'w-60'"
  >

    <!--
      항목 키는 h-9(36px)다. 창 높이 720에서 제목줄을 뺀 676px 안에 내보내기·체크리스트까지
      스크롤 없이 보여야 하는데, 모든 항목을 h-control(40px)로 두면 그 높이를 넘는다.
      대신 모든 항목(위·아래)을 같은 키·여백·글자로 맞춰 한 계열로 보이게 한다.
    -->
    <nav aria-label="섹션" :class="collapsed ? 'px-1' : 'px-2'" class="scrollbar-hidden flex-1 py-1.5 flex flex-col overflow-y-auto">
      <template v-for="(group, gi) in navGroups" :key="gi">
        <div v-if="gi > 0" class="sidebar-divider my-1.5 mx-1 shrink-0"/>
        <button type="button"
            v-for="item in group.items"
            :key="item.id"
            class="sb-item"
            :class="[
              collapsed ? 'justify-center' : '',
              activeSection === item.id ? 'sb-item--active' : '',
              item.hue,
            ]"
            :aria-current="activeSection === item.id ? 'page' : undefined"
            :aria-label="collapsed ? item.label + (isBusy(item.id) ? ', 검사 중' : '') : undefined"
            @click="item.id === 'manual' ? openManual() : select(item.id)"
            :title="collapsed ? item.label : ''"
        >
          <!-- 접힌 메뉴는 자리가 하나라 아이콘 대신 스피너를 보인다. -->
          <Loader2 v-if="collapsed && isBusy(item.id)" :size="20" class="sb-icon shrink-0 animate-spin" aria-hidden="true"/>
          <component v-else :is="item.icon" :size="20" class="sb-icon shrink-0"/>
          <span v-if="!collapsed" class="truncate">{{ item.label }}</span>
          <template v-if="!collapsed && isBusy(item.id)">
            <Loader2 :size="16" class="ml-auto shrink-0 animate-spin" aria-hidden="true"/>
            <span class="sr-only">검사 중</span>
          </template>
        </button>
      </template>
    </nav>

    <!-- 하단: 파일 정보 + 저장 -->
    <div class="flex flex-col pb-1.5 pt-0" :class="collapsed ? 'px-1' : 'px-2'">
      <div class="sidebar-divider mb-1.5 mx-1"/>

      <!-- 파일 경로 버튼과 파일 닫기 버튼. 스냅샷 행과 같은 구조다(버튼 안 버튼 금지, 행 키 h-9). -->
      <div v-if="fileName" class="flex items-center gap-1 h-9 shrink-0">
        <button type="button"
            class="sb-item flex-1 min-w-0"
            :class="collapsed ? 'justify-center' : ''"
            @click="openFolder"
            :title="filePath"
        >
          <FolderOpen :size="20" class="sb-icon shrink-0"/>
          <span v-if="!collapsed" class="truncate">{{ fileName }}</span>
        </button>
        <!-- 시작 화면으로 나간다. 파일은 시작 화면의 라우터 가드가 닫는다(잠금 해제).
             replace인 이유: push면 기록에 작업 화면이 남아 앞으로 가기로 그 칸에 다시 갈 수 있다. -->
        <button
            v-if="!collapsed"
            type="button"
            class="btn-ghost-sm shrink-0"
            aria-label="파일 닫기"
            title="파일 닫기"
            @click="router.replace('/')"
        >
          <X :size="18"/>
        </button>
      </div>

      <!-- 스냅샷: 화면 이동 버튼과 빠른 저장 버튼을 나란히 둔다(버튼 안 버튼 금지).
           행 키는 다른 항목과 같은 h-9라 접힘·펼침에 따라 아래가 밀리지 않는다. -->
      <div v-if="fileName" class="flex items-center gap-1 h-9 shrink-0">
        <button
            type="button"
            class="sb-item flex-1 min-w-0"
            :class="[
              collapsed ? 'justify-center' : '',
              activeSection === 'snapshot' ? 'sb-item--active' : ''
            ]"
            :aria-current="activeSection === 'snapshot' ? 'page' : undefined"
            @click="select('snapshot')"
            title="스냅샷"
        >
          <GitBranch :size="20" class="sb-icon shrink-0"/>
          <span v-if="!collapsed" class="truncate">스냅샷</span>
        </button>
        <button
            v-if="!collapsed"
            type="button"
            class="btn-ghost-sm shrink-0"
            :disabled="quickState === 'saving'"
            :aria-busy="quickState === 'saving'"
            aria-label="지금 스냅샷 저장"
            :title="quickState === 'error' ? `저장 실패: ${quickError}` : '지금 스냅샷 저장'"
            @click="quickSave"
        >
          <Check v-if="quickState === 'done'" :size="18" class="text-green"/>
          <CircleAlert v-else-if="quickState === 'error'" :size="18" class="text-red"/>
          <Camera v-else :size="18"/>
        </button>
        <span class="sr-only" aria-live="polite">{{ quickAnnounce }}</span>
      </div>

      <!-- 업데이트 확인 버튼 -->
      <!--
        새 버전을 찾았을 때만 배지를 단다. 앱을 켤 때 조용히 확인한 결과다
        (updateStore.checkSilently, PRIVACY.md 1절).
      -->
      <button type="button"
          class="sb-item relative"
          :class="[
            collapsed ? 'justify-center' : '',
            activeSection === 'update' ? 'sb-item--active' : ''
          ]"
          @click="select('update')"
          title="업데이트 및 정보"
      >
        <RefreshCw :size="20" class="sb-icon shrink-0"/>
        <span v-if="!collapsed" class="truncate">업데이트 및 정보</span>
        <span
            v-if="!collapsed && update.status === 'found'"
            class="badge badge--amber badge--new ml-auto shrink-0"
        >New</span>
        <span
            v-else-if="collapsed && update.status === 'found'"
            class="absolute top-1.5 right-1.5 w-2 h-2 rounded-full dot-new"
        />
      </button>

      <!-- 설정 버튼 -->
      <button type="button"
          class="sb-item"
          :class="[
            collapsed ? 'justify-center' : '',
            activeSection === 'settings' ? 'sb-item--active' : ''
          ]"
          @click="select('settings')"
          title="프로그램 설정"
      >
        <Settings :size="20" class="sb-icon shrink-0"/>
        <span v-if="!collapsed" class="truncate">프로그램 설정</span>
      </button>
    </div>
  </aside>
</template>

<style scoped>
.sb-item {
  /* 높이를 34px로 줄이고 위아래 1px씩 띄운다. 한 칸의 간격(36px)은 그대로라 빽빽함은
     유지되지만, hover·선택 면이 서로 맞닿아 한 덩어리로 보이던 것이 떨어진다. */
  display: flex; align-items: center; gap: 0.75rem; width: 100%; height: 2.125rem; padding: 0 0.75rem;
  margin-block: 1px;
  flex-shrink: 0; border: none; border-radius: var(--radius-btn); background: transparent; cursor: pointer;
  font-size: 1rem; font-weight: 500; text-align: left; white-space: nowrap; overflow: hidden;
  color: var(--c-ink-3); transition: background-color 150ms ease-out, color 150ms ease-out;
}
.sb-item:hover,
.sb-item--active {
  background-color: var(--c-glass-hover);
  color: var(--c-ink);
}
/* 선택 면과 호버 면이 같은 색이라 선택된 항목은 호버가 안 보였다. 같은 면을 한 겹 더 얹어 진하게. */
.sb-item--active:hover {
  background-image: linear-gradient(var(--c-glass-hover), var(--c-glass-hover));
}
/* 선택한 항목은 아이콘과 글자를 같은 색으로: 영역 항목은 그 영역의 도메인 색조, 나머지는 강조색(파랑).
   :hover까지 적어야 한다 — `.sb-item:hover`가 더 구체적이라 빠지면 호버 때 기본 글자색으로 돌아간다. */
.sb-item--active,
.sb-item--active:hover,
.sb-item--active .sb-icon {
  color: var(--hue, var(--c-blue-2));
}
</style>
