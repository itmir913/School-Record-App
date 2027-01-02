<script setup>
import {computed, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {useProjectStore} from '../stores/project'
import {useConfigStore} from '../stores/configStore'
import {useRecordStore} from '../stores/record'
import {useUpdateStore} from '../stores/updateStore.js'
import {Loader2} from '@lucide/vue'
import {useAreaStore} from '../stores/area'
import {useSpellcheckStore} from '../stores/spellcheck'
import {restoreCount} from '../stores/ipc.js'
import {resetKeepAlive} from '../composables/keepAliveReset'
import {KEEP_ALIVE} from './keepAlive.js'
import WorkspaceSidebar from '../components/WorkspaceSidebar.vue'
import TitleBar from '../components/TitleBar.vue'
import AreaPicker from '../components/AreaPicker.vue'
import OverviewSection from '../sections/OverviewSection.vue'
import AreaSection from '../sections/AreaSection.vue'
import ActivitySection from '../sections/ActivitySection.vue'
import StudentSection from '../sections/StudentSection.vue'
import RecordSection from '../sections/RecordSection.vue'
import ImportSection from '../sections/ImportSection.vue'
import ExportSection from '../sections/ExportSection.vue'
import ChecklistSection from '../sections/ChecklistSection.vue'
import ReplaceSection from '../sections/ReplaceSection.vue'
import InspectSection from '../sections/InspectSection.vue'
import SimilaritySection from '../sections/SimilaritySection.vue'
import SnapshotSection from '../sections/SnapshotSection.vue'
import SettingsSection from '../sections/SettingsSection.vue'
import UpdateSection from '../sections/UpdateSection.vue'
import QuickStartSection from '../sections/QuickStartSection.vue'
import SpellcheckSection from '../sections/SpellcheckSection.vue'

const project = useProjectStore()
const config = useConfigStore()
const recordStore = useRecordStore()
const update = useUpdateStore()
// 스토어는 작업 화면보다 오래 산다. 이전 파일에서 보던 영역을 넘겨받지 않는다.
useAreaStore().forgetLastArea()
// 맞춤법 검사 결과도 같다. 파일을 닫으면 검사를 멈춘다.
const spellcheck = useSpellcheckStore()
spellcheck.reset()
onBeforeUnmount(() => spellcheck.reset())
const collapsed = ref(false)
const activeSection = ref('overview')
const sectionKey = ref(0)

const sectionMap = {
  overview: OverviewSection,
  quickstart: QuickStartSection,
  area: AreaSection,
  activity: ActivitySection,
  student: StudentSection,
  record: RecordSection,
  import: ImportSection,
  export: ExportSection,
  checklist: ChecklistSection,
  replace: ReplaceSection,
  inspect: InspectSection,
  similarity: SimilaritySection,
  spellcheck: SpellcheckSection,
  snapshot: SnapshotSection,
  settings: SettingsSection,
  update: UpdateSection,
}

const keptAlive = ref(KEEP_ALIVE)

// 스냅샷을 복원하면 화면 캐시를 버려 복원된 데이터를 새로 읽게 한다. 복원 중에 화면을 옮겨도
// 동작하도록 화면의 이벤트가 아니라 관문(ipc.js)의 번호를 본다. 스냅샷 화면은 key를 고정해 완료 안내가 남는다.
watch(restoreCount, () => resetKeepAlive(keptAlive, sectionKey, KEEP_ALIVE))

const currentSection = computed(() => sectionMap[activeSection.value])

// 화면을 바꾸는 유일한 길(왼쪽 메뉴와 화면 안의 이동). 기록 화면을 떠날 때는 남은 저장을 먼저 끝낸다.
async function go(section) {
  if (section === activeSection.value) return
  // 이미 떠나는 중(닫기 ✕, 앞선 메뉴 이동)이면 무시한다.
  if (project.leaving || update.installing) return
  if (activeSection.value !== 'record') {
    activeSection.value = section
    return
  }
  if (!await recordStore.leaveByMenu()) return
  activeSection.value = section
  project.endLeave()
}

onMounted(async () => {
  // 창 크기는 tauri.conf.json이 처음부터 작업 화면 크기(1360×720, 최소 900×600)로 띄운다.
  // 홈과 같은 크기라 여기서 다시 맞추지 않는다 — 사용자가 바꾼 크기를 파일을 열 때마다 되돌리지 않기 위해서다.
  try {
    await config.loadAll()
  } catch (e) {
    // 환경설정 로드 실패는 loadAll이 preferencesError에 담고 삼킨다. 여기까지
    // 오는 것은 암호화 상태 조회 실패다. 새로 만든 파일은 홈에서 이 값을 읽지
    // 않으므로, 알리지 않으면 설정 화면이 이전 파일의 암호화 상태를 그대로 보여준다.
    project.openWarnings.push(
        `암호화 상태를 확인하지 못했습니다. 프로그램 설정 화면의 암호화 표시가 실제와 다를 수 ` +
        `있으니 파일을 다시 열어 주세요. ${e}`
    )
  }
})
</script>

<template>
  <div class="flex flex-col h-screen overflow-hidden">
  <TitleBar
      show-menu
      show-theme
      :menu-expanded="!collapsed"
      @toggle-menu="collapsed = !collapsed"
      @error="project.openWarnings.push($event)"
  >
    <template #trailing>
      <AreaPicker v-if="activeSection === 'record' && !update.installing"/>
    </template>
  </TitleBar>
  <!-- 업데이트를 받고 설치하는 동안은 전부 막는다(inert는 키보드까지). 창 단추(제목 표시줄)는 남는다. -->
  <div class="relative flex flex-1 min-h-0 overflow-hidden" :inert="update.installing">
    <div v-if="update.installing" class="install-cover" role="status">
      <Loader2 :size="32" class="animate-spin"/>
      <p class="text-lg font-semibold m-0">
        {{ update.installStatus === 'installing' ? '설치 중…' : '업데이트를 내려받는 중…' }}
        <span v-if="update.installStatus === 'downloading' && update.downloadPercent !== null" class="tabular-nums">{{ update.downloadPercent }}%</span>
      </p>
      <p class="text-base text-ink-4 m-0">끝나면 앱이 다시 시작됩니다. 그동안 다른 작업은 할 수 없습니다.</p>
    </div>
    <WorkspaceSidebar
        v-model:collapsed="collapsed"
        :active-section="activeSection"
        :file-path="project.filePath"
        @select="go"
        @snapshot-error="project.openWarnings.push(`스냅샷을 저장하지 못했습니다. ${$event}`)"
    />
    <main class="flex-1 overflow-y-auto flex flex-col">
      <!-- 화면을 떠나는 순간 저장에 실패한 경우. 그 배너를 띄우던 컴포넌트는 이미
           사라졌으므로 여기서 대신 보여준다. 사용자가 닫을 때까지 남는다. -->
      <div
          v-if="recordStore.pendingSaveError"
          class="px-6 py-2 border-b border-line-2 shrink-0 bg-red/[0.08] flex items-center gap-3"
      >
        <p class="text-base text-red m-0 flex-1">{{ recordStore.pendingSaveError }}</p>
        <button
            class="bg-transparent border-none p-0 text-base text-red cursor-pointer hover:text-red hover:underline"
            @click="recordStore.pendingSaveError = ''"
        >닫기</button>
      </div>
      <!-- 파일을 여는 도중 나온 경고. 홈 화면에서 띄우면 곧바로 이 화면으로
           넘어가며 사라지므로 여기서 보여준다. 사용자가 닫을 때까지 남는다. -->
      <div
          v-for="(warning, i) in project.openWarnings"
          :key="i"
          class="px-6 py-2 border-b border-line-2 shrink-0 bg-amber/[0.08] flex items-center gap-3"
      >
        <p class="text-base text-amber m-0 flex-1">{{ warning }}</p>
        <button
            class="bg-transparent border-none p-0 text-base text-amber cursor-pointer hover:text-amber hover:underline"
            @click="project.openWarnings.splice(i, 1)"
        >닫기</button>
      </div>
      <!-- 검증 결과를 만드는 화면(유사도·유의어 점검·치환·체크리스트)만 다른 화면에 다녀와도 상태를 기억한다.
           결과는 그 시점의 사진이라 다시 검증하면 되고, 목록은 들어올 때마다(onActivated) 다시 읽는다.
           다른 화면은 들어올 때 읽고 나갈 때 저장하는 일에 기대므로 넣지 않는다.
           캐시는 key로 구분되므로 화면 이름을 key에 넣는다. 복원 뒤 sectionKey가 오르면 새로 만든다. -->
      <KeepAlive :include="keptAlive" :max="KEEP_ALIVE.length">
        <component
            :is="currentSection"
            :key="activeSection === 'snapshot' ? 'snapshot' : `${activeSection}-${sectionKey}`"
            @navigate="go"
        />
      </KeepAlive>
    </main>
  </div>
  </div>
</template>
