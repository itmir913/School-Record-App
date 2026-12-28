import {defineStore} from 'pinia'
import {ref, computed} from 'vue'
import {getVersion} from '@tauri-apps/api/app'
import {Channel, invoke} from './ipc.js'
import {useRecordStore} from './record.js'

const RELEASES_API = 'https://api.github.com/repos/itmir913/School-Record-App/releases/latest'
// 다운로드 단추가 여는 주소. GitHub가 항상 최신 릴리즈 페이지로 넘겨 준다(조회 결과와 무관한 고정 주소).
const LATEST_RELEASE_PAGE = 'https://github.com/itmir913/School-Record-App/releases/latest'
const REQUEST_TIMEOUT_MS = 10_000

/**
 * 업데이트 확인·설치 상태.
 *
 * 시작 화면과 작업 화면 사이드바 두 곳에서 확인할 수 있고, 결과를 양쪽이 공유한다.
 * 시작 화면에서 확인해 새 버전을 찾았다면 파일을 연 뒤에도 사이드바에 배지가 남는다.
 *
 * **확인 경로는 둘이다(#80).** 설치형인지는 Rust가 판정한다(`can_auto_update`).
 * - 설치형: Tauri 업데이터로 확인한다(`fetch_app_update`). 찾으면 그대로 설치할 수 있다.
 * - 그 밖(포터블·판정 불확실): GitHub 릴리즈 조회로 알림만 한다. 설치는 사용자가 직접 한다.
 * 설치형인데 업데이터 확인이 실패하면(업데이트 정보가 없는 릴리즈 등) GitHub 조회로 내려가
 * 알림만 한다. 자동 설치를 못 해도 새 버전이 있다는 사실은 알린다.
 *
 * 앱을 켤 때 `checkSilently()`로 한 번 조용히 확인한다(App.vue). 조용히라는 것은:
 * - '확인 중' 상태를 거치지 않는다. 화면에 아무 표시도 나지 않는다.
 * - 실패해도 상태를 'idle'에 둔다. 인터넷이 없는 학교 망에서 오류를 띄우지 않고,
 *   나중에 사용자가 '업데이트 확인'을 누르면 그때 정식으로 다시 확인한다.
 * - 새 버전을 찾았을 때만 결과가 보인다(시작 화면 버튼과 사이드바의 배지).
 * 보내는 요청은 GitHub 조회뿐이고 사용자 데이터는 담지 않는다 — PRIVACY.md 1절.
 * 이 범위를 넓히면(다른 주소, 사용자 정보 동봉) PRIVACY.md도 함께 고칠 것.
 */
/**
 * `remote`가 `current`보다 높은 판인가. 앞의 v는 떼고 `주.부.수` 숫자를 차례로 견준다.
 * `-` 뒤(프리릴리스 꼬리표)는 보지 않는다. 숫자로 읽을 수 없으면 높다고 하지 않는다 —
 * 모르는 판을 새 버전이라 내밀지 않는 쪽이 안전하다.
 */
export function isNewerVersion(remote, current) {
  // Number('')는 0이라 빈 문자열이 "0"으로 읽힌다. 모양부터 숫자.숫자… 인지 본다.
  const parse = v => {
    const core = String(v ?? '').trim().replace(/^v/, '').split('-')[0]
    return /^\d+(\.\d+)*$/.test(core) ? core.split('.').map(Number) : null
  }
  const a = parse(remote)
  const b = parse(current)
  if (!a || !b) return false
  for (let i = 0; i < Math.max(a.length, b.length); i++) {
    const d = (a[i] ?? 0) - (b[i] ?? 0)
    if (d !== 0) return d > 0
  }
  return false
}

export const useUpdateStore = defineStore('update', () => {
  // 'idle' | 'checking' | 'latest' | 'found' | 'error'
  const status = ref('idle')
  const currentVersion = ref('')
  const latestVersion = ref('')
  const releaseUrl = ref('')

  // 'found'일 때, 업데이터가 설치할 업데이트를 쥐고 있는가. true일 때만 설치 단추를 낸다.
  const installReady = ref(false)
  // 'idle' | 'downloading' | 'installing' | 'error'
  const installStatus = ref('idle')
  const installError = ref('')
  // 다운로드 진행률(0~100). 서버가 크기를 알려 주지 않으면 null.
  const downloadPercent = ref(null)

  // 개발 확인용: dev를 `VITE_UPDATE_STUB=found`로 띄우면 포터블처럼 새 버전 알림만,
  // `install`이면 설치형처럼 설치까지(끝에서 멈춘다 — 실제로는 앱이 재시작된다),
  // `install-fail`이면 설치가 실패한다. import.meta.env.DEV 안이라 배포 빌드에서는 코드째 빠진다.
  const stub = import.meta.env.DEV ? import.meta.env.VITE_UPDATE_STUB : undefined
  const stubInstalled = stub === 'install' || stub === 'install-fail'
  const sleep = ms => new Promise(r => setTimeout(r, ms))

  async function loadCurrentVersion() {
    if (!currentVersion.value) {
      currentVersion.value = await getVersion()
    }
    return currentVersion.value
  }

  /** 설치형인가. 판정을 못 하면 false — 알림만 하는 안전한 쪽이다. 실행 중에 바뀌지 않으므로 한 번만 묻는다. */
  let installedPromise = null
  function isInstalled() {
    if (stub) return Promise.resolve(stubInstalled)
    installedPromise ??= invoke('can_auto_update').catch(() => false)
    return installedPromise
  }

  /** GitHub 릴리즈 조회. 실패하면 던진다. 시간 제한은 학교 망의 응답 없는 프록시 때문에 필수다. */
  async function fetchFromGitHub() {
    if (stub) {
      await sleep(800)
      return 'v99.0.0'
    }
    const abort = new AbortController()
    const timer = setTimeout(() => abort.abort(), REQUEST_TIMEOUT_MS)
    try {
      const res = await fetch(RELEASES_API, {signal: abort.signal})
      if (!res.ok) throw new Error(`HTTP ${res.status}`)
      const data = await res.json()
      // 응답의 모양까지 확인한다. 프록시가 200과 함께 엉뚱한 JSON을 돌려주면
      // "새 버전이 있습니다 — "라는 빈 제목과 열리지 않는 다운로드 버튼이 뜬다.
      if (!data?.tag_name) throw new Error('릴리즈 정보를 알아볼 수 없습니다')
      return data.tag_name
    } finally {
      clearTimeout(timer)
    }
  }

  /** 업데이터 확인. 새 버전이 없으면 null. 찾은 업데이트는 Rust가 설치할 때까지 쥐고 있다. */
  async function fetchFromUpdater() {
    if (stub) {
      await sleep(800)
      return {version: '99.0.0'}
    }
    return invoke('fetch_app_update')
  }

  /** 새 버전을 알아본다. 결과: {version, installable}. 실패하면 던진다. */
  async function resolveLatest() {
    if (await isInstalled()) {
      try {
        const found = await fetchFromUpdater()
        return found
          ? {version: found.version, installable: true}
          : {version: currentVersion.value, installable: false}
      } catch {
        // 업데이터 확인 실패: 알림이라도 하도록 GitHub 조회로 내려간다(위 설명).
      }
    }
    return {version: await fetchFromGitHub(), installable: false}
  }

  function applyResult({version, installable}) {
    latestVersion.value = version.startsWith('v') ? version : `v${version}`
    releaseUrl.value = LATEST_RELEASE_PAGE
    // "다르다"가 아니라 "높다"여야 새 버전이다. GitHub의 latest가 지금보다 낮을 수 있다
    // (프리릴리스로 먼저 받은 판, 시험판). 그때 낮은 판을 "새 버전"이라 내밀면 안 된다.
    const isNew = isNewerVersion(version, currentVersion.value)
    status.value = isNew ? 'found' : 'latest'
    installReady.value = isNew && installable
  }

  /** 앱을 켤 때 부른다. 표시 없이 확인하고, 실패는 삼킨다(위 설명). */
  async function checkSilently() {
    if (status.value !== 'idle') return
    try {
      await loadCurrentVersion()
      const result = await resolveLatest()
      // 그사이 사용자가 직접 확인을 시작했으면 그쪽 결과를 따른다.
      if (status.value === 'idle') applyResult(result)
    } catch {
      // 조용한 확인의 실패는 알리지 않는다. 'idle'로 남아 수동 확인이 정식으로 다시 시도한다.
    }
  }

  async function checkUpdate() {
    // 확인 중이거나 설치 중이면 새로 요청하지 않는다. 중복 요청이 서로의 결과를 덮어쓰고,
    // 설치 중에 확인하면 Rust가 쥔 업데이트가 바뀐다.
    if (status.value === 'checking' || installStatus.value === 'downloading' || installStatus.value === 'installing') return

    // 버전 조회(IPC)는 'checking'에 들어가기 전에 끝낸다. 아래 시간 제한은 fetch만
    // 끊으므로, 이것을 안에 두면 IPC가 돌아오지 않을 때 '확인 중' 화면에 갇힌다.
    try {
      await loadCurrentVersion()
    } catch {
      status.value = 'error'
      return
    }

    status.value = 'checking'
    // 다시 확인은 새 시도다. 지난 자동 설치 실패를 남겨 두면 설치 단추가 영영 돌아오지 않는다.
    installStatus.value = 'idle'
    installError.value = ''
    installReady.value = false

    try {
      applyResult(await resolveLatest())
    } catch {
      // 인터넷이 없는 환경에서도 모든 기능이 정상 동작해야 한다. 오류는 업데이트 패널 안에서만
      // 알리고 앱의 다른 동작에는 영향을 주지 않는다.
      status.value = 'error'
    }
  }

  /** 내려받기·설치 중. */
  const installing = computed(() => installStatus.value === 'downloading' || installStatus.value === 'installing')
  /** 설치를 시작하지 않은 까닭(자동 설치 실패와 다르다). */
  const installBlocked = ref('')

  /**
   * 확인에서 찾은 업데이트를 내려받아 설치한다. 확인 대화상자에서 동의를 받은 뒤에만 부른다.
   * 성공하면 앱이 재시작되어 돌아오지 않는다. 돌아왔다면 실패한 것이다.
   */
  async function installUpdate() {
    if (!installReady.value || installing.value) return
    // **기다리기 전에** 켠다. 이 값이 작업 화면의 입력과 이동을 막는다 — 설치는 앱을 저장 가드 없이 끝내므로,
    // 받는 동안 친 글은 잃는다(#133 E1).
    installStatus.value = 'downloading'
    installBlocked.value = ''
    installError.value = ''
    downloadPercent.value = null

    let total = 0
    let received = 0
    const onEvent = new Channel()
    onEvent.onmessage = ({event, data}) => {
      if (event === 'started') {
        total = data.contentLength ?? 0
        // 주소를 바꿔 다시 받으면 started가 다시 온다. 받은 양을 처음부터 다시 센다.
        received = 0
        downloadPercent.value = null
      } else if (event === 'progress') {
        received += data.chunkLength
        if (total > 0) downloadPercent.value = Math.min(100, Math.floor((received / total) * 100))
      } else if (event === 'finished') {
        installStatus.value = 'installing'
      }
    }

    try {
      const record = useRecordStore()
      await record.waitLeavingSave()
      if (record.pendingSaveError) {
        installStatus.value = 'idle'
        installBlocked.value = '저장하지 못한 내용이 있어 설치를 시작하지 않았습니다. 화면 위의 알림을 확인하고 닫은 뒤 다시 눌러 주세요.'
        return
      }
      if (stub) {
        for (const p of [0, 35, 70, 100]) {
          onEvent.onmessage(p === 0
            ? {event: 'started', data: {contentLength: 100}}
            : {event: 'progress', data: {chunkLength: 35}})
          await sleep(400)
        }
        if (stub === 'install-fail') throw '업데이트를 설치하지 못했습니다: 서명이 일치하지 않습니다'
        onEvent.onmessage({event: 'finished'})
        return
      }
      await invoke('install_app_update', {onEvent})
    } catch (e) {
      installStatus.value = 'error'
      installError.value = String(e)
      // Rust는 설치를 시도하며 쥐고 있던 업데이트를 내놓았다. 다시 설치하려면 다시 확인해야 한다.
      installReady.value = false
    }
  }

  return {
    installing, installBlocked,
    status, currentVersion, latestVersion, releaseUrl, loadCurrentVersion, checkUpdate, checkSilently,
    installReady, installStatus, installError, downloadPercent, installUpdate,
  }
})
