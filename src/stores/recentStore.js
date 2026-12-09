import {defineStore} from 'pinia'
import {ref} from 'vue'
import {invoke} from '@tauri-apps/api/core'

/**
 * 홈 화면의 최근 파일 목록.
 *
 * 파일(DB)이 아니라 이 컴퓨터의 웹뷰 저장소(localStorage)에 둔다 — 어느 파일을 열었는지는
 * 파일 안에 적을 수 없고, 파일을 다른 PC로 옮겨도 목록이 따라가면 안 된다. 홈의 테마와
 * 같은 자리다. 기록을 끄면 그 자리에서 목록도 지운다(묻지 않는다, 소유자 결정).
 */
export const RECENT_KEY = 'recentFiles'
export const RECENT_MAX = 10
const FORMAT = 1

function storage() {
  // 저장소 자체에 접근하지 못하는 환경(보안 정책 등)이면 여기서 예외가 난다.
  return globalThis.localStorage
}

/** 저장된 값을 검사해 고친 형태로 돌려준다. 알아볼 수 없으면 null. */
function parse(raw) {
  const data = JSON.parse(raw)
  if (!data || typeof data !== 'object' || data.v !== FORMAT || !Array.isArray(data.items)) return null
  const items = data.items
      .filter(it => it && typeof it.path === 'string' && it.path && typeof it.openedAt === 'number')
      .map(it => ({path: it.path, openedAt: it.openedAt, locked: it.locked === true}))
      .slice(0, RECENT_MAX)
  return {enabled: data.enabled !== false, items}
}

export const useRecentStore = defineStore('recent', () => {
  const enabled = ref(true)
  const items = ref([])
  /** path → false 인 항목은 그 자리에 파일이 없다. 확인 전이거나 확인 실패면 비어 있다. */
  const missing = ref({})
  /** 목록을 읽거나 저장하거나 확인하지 못했을 때의 문구. 홈 화면에 알린다. */
  const error = ref('')

  function persist() {
    storage().setItem(RECENT_KEY, JSON.stringify({v: FORMAT, enabled: enabled.value, items: items.value}))
  }

  /** 저장소에서 읽는다. 깨진 값은 지우고 알린다 — 조용히 빈 목록으로 보이게 두지 않는다. */
  function load() {
    error.value = ''
    let raw
    try {
      raw = storage().getItem(RECENT_KEY)
    } catch (e) {
      items.value = []
      error.value = `최근 파일 목록을 읽지 못했습니다: ${e}`
      return
    }
    if (raw == null) {
      enabled.value = true
      items.value = []
      return
    }
    let parsed = null
    try {
      parsed = parse(raw)
    } catch {
      parsed = null
    }
    if (!parsed) {
      enabled.value = true
      items.value = []
      error.value = '최근 파일 목록이 손상되어 비웠습니다.'
      try {
        storage().removeItem(RECENT_KEY)
      } catch (e) {
        error.value = `최근 파일 목록이 손상되었고, 지우지도 못했습니다: ${e}`
      }
      return
    }
    enabled.value = parsed.enabled
    items.value = parsed.enabled ? parsed.items : []
  }

  /** 각 항목의 파일이 아직 있는지 Rust에 묻는다. 실패하면 표시를 바꾸지 않고 알린다. */
  async function refreshExistence() {
    if (items.value.length === 0) {
      missing.value = {}
      return
    }
    const paths = items.value.map(it => it.path)
    try {
      const exists = await invoke('paths_exist', {paths})
      const next = {}
      paths.forEach((p, i) => { if (exists[i] === false) next[p] = true })
      missing.value = next
    } catch (e) {
      missing.value = {}
      error.value = `최근 파일이 아직 있는지 확인하지 못했습니다: ${e}`
    }
  }

  /**
   * 파일을 연 뒤 목록 맨 위에 올린다. 기록이 꺼져 있으면 아무것도 하지 않는다.
   * 저장 실패는 던진다 — 부르는 쪽(열기 흐름)이 열기를 막지 않고 배너로 알린다.
   */
  function record(path, {locked = false} = {}) {
    if (!enabled.value || !path) return
    const rest = items.value.filter(it => it.path !== path)
    items.value = [{path, openedAt: Date.now(), locked}, ...rest].slice(0, RECENT_MAX)
    const {[path]: _, ...others} = missing.value
    missing.value = others
    persist()
  }

  /**
   * 목록에 있는 파일의 잠금(암호화) 표시만 바꾼다. 순서와 연 시각은 그대로 둔다.
   * 설정에서 암호화를 켜거나 끈 직후 부른다 — 다음에 열 때까지 옛 표시가 남지 않게.
   * 저장 실패는 화면 표시용 오류로만 남긴다(암호화 작업 자체는 이미 끝났다).
   */
  function setLocked(path, locked) {
    const prev = items.value
    if (!prev.some(it => it.path === path && it.locked !== locked)) return
    items.value = prev.map(it => (it.path === path ? {...it, locked} : it))
    try {
      persist()
    } catch (e) {
      items.value = prev
      error.value = `최근 파일 목록을 갱신하지 못했습니다: ${e}`
    }
  }

  /** 목록에서만 뺀다. 파일은 건드리지 않는다. */
  function remove(path) {
    const prev = items.value
    items.value = prev.filter(it => it.path !== path)
    try {
      persist()
    } catch (e) {
      items.value = prev
      error.value = `목록에서 지우지 못했습니다: ${e}`
    }
  }

  /** 목록만 비운다. 기록은 계속한다. */
  function clear() {
    const prev = items.value
    items.value = []
    try {
      persist()
    } catch (e) {
      items.value = prev
      error.value = `목록을 비우지 못했습니다: ${e}`
    }
  }

  /** 기록 켜기/끄기. 끄면 지금까지의 목록도 지운다. */
  function setEnabled(on) {
    const prev = {enabled: enabled.value, items: items.value}
    enabled.value = !!on
    if (!on) items.value = []
    try {
      persist()
    } catch (e) {
      enabled.value = prev.enabled
      items.value = prev.items
      error.value = `최근 파일 기록 설정을 저장하지 못했습니다: ${e}`
    }
  }

  return {enabled, items, missing, error, load, refreshExistence, record, setLocked, remove, clear, setEnabled}
})
