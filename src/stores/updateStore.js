import {defineStore} from 'pinia'
import {ref} from 'vue'
import {getVersion} from '@tauri-apps/api/app'

const RELEASES_API = 'https://api.github.com/repos/itmir913/School-Record-App/releases/latest'
// 내려받기 단추가 여는 주소. GitHub가 항상 최신 릴리즈 페이지로 넘겨 준다(조회 결과와 무관한 고정 주소).
const LATEST_RELEASE_PAGE = 'https://github.com/itmir913/School-Record-App/releases/latest'
const REQUEST_TIMEOUT_MS = 10_000

/**
 * 업데이트 확인 상태.
 *
 * 시작 화면과 작업 화면 사이드바 두 곳에서 확인할 수 있고, 결과를 양쪽이 공유한다.
 * 시작 화면에서 확인해 새 버전을 찾았다면 파일을 연 뒤에도 사이드바에 배지가 남는다.
 *
 * 앱을 켤 때 `checkSilently()`로 한 번 조용히 확인한다(App.vue). 조용히라는 것은:
 * - '확인 중' 상태를 거치지 않는다. 화면에 아무 표시도 나지 않는다.
 * - 실패해도 상태를 'idle'에 둔다. 인터넷이 없는 학교 망에서 오류를 띄우지 않고,
 *   나중에 사용자가 '업데이트 확인'을 누르면 그때 정식으로 다시 확인한다.
 * - 새 버전을 찾았을 때만 결과가 보인다(시작 화면 버튼과 사이드바의 배지).
 * 보내는 것은 GitHub 릴리즈 조회 한 건뿐이고 사용자 데이터는 담지 않는다 — PRIVACY.md 1절.
 * 이 범위를 넓히면(다른 주소, 사용자 정보 동봉) PRIVACY.md도 함께 고칠 것.
 */
export const useUpdateStore = defineStore('update', () => {
  // 'idle' | 'checking' | 'latest' | 'found' | 'error'
  const status = ref('idle')
  const currentVersion = ref('')
  const latestVersion = ref('')
  const releaseUrl = ref('')

  /** 앞의 v를 떼고 비교한다. 태그는 `v0.3.0`, 앱 버전은 `0.3.0`으로 들어온다. */
  function normalize(version) {
    return String(version ?? '').replace(/^v/, '').trim()
  }

  async function loadCurrentVersion() {
    if (!currentVersion.value) {
      currentVersion.value = await getVersion()
    }
    return currentVersion.value
  }

  /** 릴리즈 정보를 받아 온다. 실패하면 던진다. 시간 제한은 학교 망의 응답 없는 프록시 때문에 필수다. */
  async function fetchLatest() {
    // 개발 확인용: `VITE_UPDATE_STUB=found`로 dev를 띄우면 새 버전이 있는 것처럼 답한다.
    // import.meta.env.DEV 안에 있어 배포 빌드에서는 코드째 빠진다.
    if (import.meta.env.DEV && import.meta.env.VITE_UPDATE_STUB === 'found') {
      await new Promise(r => setTimeout(r, 800))
      return {tag_name: 'v99.0.0'}
    }
    const abort = new AbortController()
    const timer = setTimeout(() => abort.abort(), REQUEST_TIMEOUT_MS)
    try {
      const res = await fetch(RELEASES_API, {signal: abort.signal})
      if (!res.ok) throw new Error(`HTTP ${res.status}`)
      const data = await res.json()
      // 응답의 모양까지 확인한다. 프록시가 200과 함께 엉뚱한 JSON을 돌려주면
      // "새 버전이 있습니다 — "라는 빈 제목과 열리지 않는 내려받기 버튼이 뜬다.
      if (!data?.tag_name) throw new Error('릴리즈 정보를 알아볼 수 없습니다')
      return data
    } finally {
      clearTimeout(timer)
    }
  }

  function applyResult(data) {
    latestVersion.value = data.tag_name
    releaseUrl.value = LATEST_RELEASE_PAGE
    status.value = normalize(data.tag_name) === normalize(currentVersion.value) ? 'latest' : 'found'
  }

  /** 앱을 켤 때 부른다. 표시 없이 확인하고, 실패는 삼킨다(위 설명). */
  async function checkSilently() {
    if (status.value !== 'idle') return
    try {
      await loadCurrentVersion()
      const data = await fetchLatest()
      // 그사이 사용자가 직접 확인을 시작했으면 그쪽 결과를 따른다.
      if (status.value === 'idle') applyResult(data)
    } catch {
      // 조용한 확인의 실패는 알리지 않는다. 'idle'로 남아 수동 확인이 정식으로 다시 시도한다.
    }
  }

  async function checkUpdate() {
    // 이미 확인 중이면 새로 요청하지 않는다. 중복 요청이 서로의 결과를 덮어쓴다.
    if (status.value === 'checking') return

    // 버전 조회(IPC)는 'checking'에 들어가기 전에 끝낸다. 아래 시간 제한은 fetch만
    // 끊으므로, 이것을 안에 두면 IPC가 돌아오지 않을 때 '확인 중' 화면에 갇힌다.
    try {
      await loadCurrentVersion()
    } catch {
      status.value = 'error'
      return
    }

    status.value = 'checking'

    try {
      applyResult(await fetchLatest())
    } catch {
      // 인터넷이 없는 환경에서도 모든 기능이 정상 동작해야 한다. 오류는 업데이트 패널 안에서만
      // 알리고 앱의 다른 동작에는 영향을 주지 않는다.
      status.value = 'error'
    }
  }

  return {status, currentVersion, latestVersion, releaseUrl, loadCurrentVersion, checkUpdate, checkSilently}
})
