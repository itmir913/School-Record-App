<script setup>
import {computed, onMounted, ref} from 'vue'
import {getCurrentWindow} from '@tauri-apps/api/window'
import {LogicalSize} from '@tauri-apps/api/dpi'
import {useProjectStore} from '../stores/project'
import {useConfigStore} from '../stores/configStore'
import {useRecordStore} from '../stores/record'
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
import SnapshotSection from '../sections/SnapshotSection.vue'
import SettingsSection from '../sections/SettingsSection.vue'
import UpdateSection from '../sections/UpdateSection.vue'

const project = useProjectStore()
const config = useConfigStore()
const recordStore = useRecordStore()
const collapsed = ref(false)
const activeSection = ref('overview')
const sectionKey = ref(0)

const sectionMap = {
  overview: OverviewSection,
  area: AreaSection,
  activity: ActivitySection,
  student: StudentSection,
  record: RecordSection,
  import: ImportSection,
  export: ExportSection,
  checklist: ChecklistSection,
  replace: ReplaceSection,
  inspect: InspectSection,
  snapshot: SnapshotSection,
  settings: SettingsSection,
  update: UpdateSection,
}

const currentSection = computed(() => sectionMap[activeSection.value])

onMounted(async () => {
  try {
    const win = getCurrentWindow()
    // 창은 tauri.conf.json에서 처음부터 리사이즈 가능하다(최소 760×580). 여기서는
    // 작업 화면에 필요한 하한만 올린다 — 표와 사이드바가 들어가려면 더 넓어야 한다.
    await win.setMinSize(new LogicalSize(900, 600))
    // 기록 화면의 도구줄이 한 줄에 들어가도록 잡은 크기. 영역 선택은 제목 표시줄로
    // 옮겨 폭 상한이 있으므로 이름 길이와 무관하다. 논리 픽셀이라 배율 100%의
    // 1366×768에 들어간다.
    await win.setSize(new LogicalSize(1360, 720))
    await win.center()
  } catch {
    // 창 리사이즈 실패는 비치명적이므로 무시
  }
  try {
    await config.loadAll()
  } catch (e) {
    // 환경설정 로드 실패는 loadAll이 preferencesError에 담고 삼킨다. 여기까지
    // 오는 것은 암호화 상태 조회 실패다. 새로 만든 파일은 홈에서 이 값을 읽지
    // 않으므로, 알리지 않으면 설정 화면이 이전 파일의 암호화 상태를 그대로 보여준다.
    project.openWarnings.push(
        `암호화 상태를 확인하지 못했습니다. 설정 화면의 암호화 표시가 실제와 다를 수 ` +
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
      <AreaPicker v-if="activeSection === 'record'"/>
    </template>
  </TitleBar>
  <div class="flex flex-1 min-h-0 overflow-hidden">
    <WorkspaceSidebar
        v-model:collapsed="collapsed"
        :active-section="activeSection"
        :file-path="project.filePath"
        @select="activeSection = $event"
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
            class="bg-transparent border-none p-0 text-base text-red/70 cursor-pointer hover:text-red hover:underline"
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
            class="bg-transparent border-none p-0 text-base text-amber/70 cursor-pointer hover:text-amber hover:underline"
            @click="project.openWarnings.splice(i, 1)"
        >닫기</button>
      </div>
      <!-- 복원 뒤 sectionKey를 올려 다른 화면이 복원된 데이터를 새로 읽게 한다.
           스냅샷 화면 자신은 키를 고정해 복원 완료 안내가 사라지지 않게 한다. -->
      <component
          :is="currentSection"
          :key="activeSection === 'snapshot' ? 'snapshot' : sectionKey"
          @navigate="activeSection = $event"
          @restored="sectionKey++"
      />
    </main>
  </div>
  </div>
</template>
