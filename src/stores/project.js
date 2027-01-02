import { defineStore } from 'pinia'
import { ref } from 'vue'
import { invoke } from './ipc.js'
import { useRecordStore } from './record'

export const useProjectStore = defineStore('project', () => {
  const isOpen = ref(false)
  const filePath = ref('')

  // 열기 흐름(비밀번호·마이그레이션·백업·릴리즈 노트)이 끝났다는 표시. 작업 화면은 이것만 본다.
  // isOpen은 비밀번호 모달이 떠 있는 동안에도 참이라, 그것을 보면 앞으로 가기로 잠금 해제·
  // 마이그레이션·백업을 건너뛰고 작업 화면에 들어갈 수 있었다.
  const ready = ref(false)

  // 기록 화면을 떠나는 중(저장을 기다리는 동안). 셀은 `!ready || leaving`이면 입력을 받지 않는다.
  // 기다리는 사이 친 글은 닫기 뒤에 저장이 나가 잃기 때문이다. 떠나기가 취소돼 작업 화면에 남으면
  // 라우터의 afterEach가 푼다.
  const leaving = ref(false)

  // 파일을 여는 도중 나왔지만 **열기를 막을 정도는 아닌** 문제들.
  //
  // 홈 화면에서 띄우면 곧바로 작업 화면으로 넘어가며 사라지므로 여기 담아 두고
  // WorkspaceView가 배너로 보여준다. 조용히 넘기면 사용자는 파일 안에 평문이
  // 남았다는 것도, 이번 열기에 백업이 없다는 것도 알 수 없다.
  const openWarnings = ref([])

  // 파일을 닫으며 생긴 문제(닫기 실패, 잃은 저장). 시작 화면이 보여 준 뒤 비운다.
  // **덧붙인다.** 떠나기 훅이 담은 "잃은 내용" 문구를 뒤이은 닫기 오류가 덮어쓰지 않게 한다.
  const closeError = ref('')

  function appendCloseError(msg) {
    closeError.value = closeError.value ? `${closeError.value}\n${msg}` : msg
  }

  // 암호화를 바꾸는 중. 라우터가 본다.
  const encrypting = ref(false)

  function setProject(path) {
    filePath.value = path
    isOpen.value = true
    ready.value = false
    leaving.value = false
    // 경고는 그 파일 한 번의 열기에만 해당한다. 여기서 비우지 않으면 앞서 실패한
    // 파일의 경고가 다음에 연 파일 — 새로 만든 빈 파일까지 — 에 그대로 따라붙는다.
    openWarnings.value = []
  }

  /** 열기 흐름이 끝났다. 작업 화면으로 보내기 직전에 부른다. */
  function markReady() {
    ready.value = true
  }

  function beginLeave() {
    leaving.value = true
  }

  function endLeave() {
    leaving.value = false
  }

  /**
   * 파일을 닫고 잠금을 푼다(Rust `close_project`).
   *
   * 화면 상태는 **기다리기 전에** 지운다. 그 사이 앞으로 가기를 눌러도 `ready`가 이미 거짓이라
   * 작업 화면에 남지 않는다(router의 afterEach). 섹션을 옮기며 맡긴 저장은 닫기 전에 기다린다.
   * 닫기가 실패하면 closeError에 덧붙이고 던진다.
   */
  async function closeProject() {
    filePath.value = ''
    isOpen.value = false
    ready.value = false
    leaving.value = false
    openWarnings.value = []

    const recordStore = useRecordStore()
    await recordStore.waitLeavingSave()
    let failure = null
    try {
      // 닫기는 됐지만 맞춤법 검사 결과를 보관하지 못했다는 경고다.
      const warning = await invoke('close_project')
      if (warning) appendCloseError(warning)
    } catch (e) {
      failure = e
    }
    // 이 파일의 저장 실패는 시작 화면에서 보여 준다. 다음 파일의 작업 화면으로 따라가지 않게 옮긴다.
    if (recordStore.pendingSaveError) {
      appendCloseError(recordStore.pendingSaveError)
      recordStore.pendingSaveError = ''
    }
    if (failure !== null) {
      appendCloseError(`파일을 닫지 못했습니다. ${failure}`)
      throw failure
    }
  }

  async function newProject(path) {
    await invoke('new_project', { path })
    setProject(path)
  }

  async function openProject(path) {
    await invoke('open_project', { path })
    setProject(path)
  }

  async function backupProject() {
    await invoke('backup_project')
  }

  async function migrateSchema() {
    await invoke('migrate_schema')
  }

  // 반환값: null = 버전 동일(모달 불필요), string = 이전 버전(모달 표시)
  // migrateSchema() 이후 호출해야 함
  async function checkAndUpdateVersion() {
    return await invoke('check_and_update_app_version')  // null | "" | "0.2.x"
  }

  return { encrypting,
    isOpen, filePath, ready, leaving, openWarnings, closeError, appendCloseError,
    setProject, markReady, beginLeave, endLeave, closeProject,
    newProject, openProject, backupProject, migrateSchema, checkAndUpdateVersion,
  }
})
