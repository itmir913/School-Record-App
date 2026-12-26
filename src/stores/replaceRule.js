import { defineStore } from 'pinia'
import { invoke } from '@tauri-apps/api/core'
import { ref } from 'vue'
import { DEFAULT_REPLACE_RULES, DEFAULT_REPLACE_RULES_VERSION } from '../data/defaultReplaceRules'

const RULES_VERSION_KEY = 'replace_rules_version'

export const useReplaceRuleStore = defineStore('replaceRule', () => {
  const rules = ref([])
  const loading = ref(false)
  const error = ref('')
  const needsRuleUpdate = ref(false)

  async function fetchRules() {
    loading.value = true
    error.value = ''
    try {
      const fetched = await invoke('get_replace_rules')
      const stored = await invoke('get_config', { key: RULES_VERSION_KEY })
      // 시드는 "기본 규칙을 넣은 적이 없는 파일"에만 한다. 버전 키가 그 표식이다.
      // 목록이 비었다는 것만으로 판정하면, 사용자가 규칙을 전부 지운 순간
      // 재조회가 기본 규칙(정규식 포함)을 켜진 채로 되살린다.
      if (stored == null && (!Array.isArray(fetched) || fetched.length === 0)) {
        await invoke('apply_default_replace_rules', { rules: DEFAULT_REPLACE_RULES })
        await invoke('set_config', { key: RULES_VERSION_KEY, value: String(DEFAULT_REPLACE_RULES_VERSION) })
        rules.value = await invoke('get_replace_rules')
        needsRuleUpdate.value = false
      } else {
        rules.value = fetched
        needsRuleUpdate.value = stored !== String(DEFAULT_REPLACE_RULES_VERSION)
      }
    } catch (e) {
      // 이전 파일의 규칙이 남으면 그 id로 이 파일의 엉뚱한 행을 고칠 수 있다(synonymStore와 같은 처리).
      rules.value = []
      needsRuleUpdate.value = false
      error.value = e?.toString() ?? '규칙 목록을 불러오지 못했습니다.'
    } finally {
      loading.value = false
    }
  }

  async function applyRuleUpdate() {
    await invoke('apply_default_replace_rules', { rules: DEFAULT_REPLACE_RULES })
    await invoke('set_config', { key: RULES_VERSION_KEY, value: String(DEFAULT_REPLACE_RULES_VERSION) })
    needsRuleUpdate.value = false
    await fetchRules()
  }

  async function createRule(oldText, newText, priority, isRegex = false) {
    await invoke('create_replace_rule', { oldText, newText, isRegex, priority })
    await fetchRules()
  }

  async function updateRule(id, oldText, newText, enabled, priority, isRegex = false) {
    await invoke('update_replace_rule', { id, oldText, newText, isRegex, enabled, priority })
    await fetchRules()
  }

  async function deleteRule(id) {
    await invoke('delete_replace_rule', { id })
    await fetchRules()
  }

  // 일괄 추가(#76). 행 판정(추가/갱신/변경 없음/오류)은 Rust가 한다. 미리보기는 저장하지 않고,
  // 가져오기는 같은 판정으로 한 트랜잭션에 저장한다.
  async function previewImport(rows) {
    return await invoke('preview_replace_rule_import', { rows })
  }

  // 저장과 목록 다시 읽기를 나눈다. 저장은 끝났는데 다시 읽기만 실패하면 가져오기 실패로
  // 보이지 않게 결과에 reloadError를 담는다(fetchRules는 실패를 error에 담고 던지지 않는다).
  async function importRules(rows) {
    const result = await invoke('import_replace_rules', { rows })
    await fetchRules()
    if (error.value) result.reloadError = error.value
    return result
  }

  async function previewReplace(scopeType, areaIds = []) {
    return await invoke('preview_replace', { scopeType, areaIds })
  }

  async function applyReplace(scopeType, areaIds = []) {
    return await invoke('apply_replace', { scopeType, areaIds })
  }

  return {
    rules,
    loading,
    error,
    needsRuleUpdate,
    fetchRules,
    applyRuleUpdate,
    createRule,
    updateRule,
    deleteRule,
    previewImport,
    importRules,
    previewReplace,
    applyReplace,
  }
})
