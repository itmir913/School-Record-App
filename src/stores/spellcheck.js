import {defineStore} from 'pinia'
import {computed, reactive, ref, watch} from 'vue'
import {Channel, invoke, revisions} from './ipc.js'

// 검사 결과의 바탕 데이터. 바뀌면 결과를 비운다.
const BASIS = ['records', 'students', 'areas', 'activities']
const basis = () => BASIS.map((d) => revisions[d]).join(',')

// 단계·선택·결과를 스토어에 두어 다른 화면에 다녀와도 이어진다. 밑줄 계산·적용·예외는 Rust가 한다.
export const useSpellcheckStore = defineStore('spellcheck', () => {
    const status = ref(null)
    const step = ref(1)
    const unit = ref('area') // 'area' | 'activity'
    const scopeMode = ref('all') // 'all' | 'specific'
    const selectedIds = ref([])
    // 단위를 바꾸면 고르는 대상이 달라진다.
    watch(unit, () => {
        scopeMode.value = 'all'
        selectedIds.value = []
    }, {flush: 'sync'})
    const staleNotice = ref('')
    // 이번 결과를 만들 때의 바탕 데이터 번호
    const stamp = ref(null)
    const isStale = computed(() => stamp.value !== null && stamp.value !== basis())
    const running = ref(false)
    const stopping = ref(false)
    const progress = reactive({done: 0, total: 0})
    const items = ref([])
    // 적용·예외 등록은 한 번에 하나만 한다. 겹치면 옛 위치의 밑줄이 되살아난다.
    const acting = ref(false)
    // 이번 검사에서 밑줄을 하나라도 찾았는지
    const found = ref(false)
    let dismissals = 0
    const finished = ref(false)
    const error = ref('')
    const dismissed = ref([])
    // reset이 올린다. 이전 파일의 검사가 뒤늦게 결과를 적지 않게 한다.
    let generation = 0

    async function fetchStatus() {
        status.value = await invoke('spellcheck_status')
    }

    // 다운로드는 다른 화면에 다녀와도 이어지므로 상태를 스토어에 둔다.
    const installing = ref(false)
    const installPercent = ref(0)
    const installError = ref('')

    async function install() {
        if (installing.value) return
        installing.value = true
        installPercent.value = 0
        installError.value = ''
        const onProgress = new Channel()
        onProgress.onmessage = ({received, total}) => {
            installPercent.value = Math.floor(received * 100 / total)
        }
        try {
            await invoke('spellcheck_install', {onProgress})
            await fetchStatus()
        } catch (e) {
            installError.value = String(e)
        } finally {
            installing.value = false
        }
    }

    async function run() {
        if (running.value) return
        const ids = scopeMode.value === 'all' ? null : [...selectedIds.value]
        const by = unit.value
        stamp.value = basis()
        staleNotice.value = ''
        step.value = 3
        const gen = ++generation
        running.value = true
        stopping.value = false
        finished.value = false
        error.value = ''
        items.value = []
        found.value = false
        progress.done = 0
        progress.total = 0
        try {
            const session = await invoke('spellcheck_begin')
            const records = await invoke('spellcheck_records', {unit: by, ids})
            if (gen !== generation) return
            progress.total = records.length
            for (const record of records) {
                if (gen !== generation || stopping.value) break
                const item = reactive({
                    ...record, suggestions: [], checking: true, snapshotTaken: false, error: '',
                })
                items.value.push(item)
                const channel = new Channel()
                let received = 0
                channel.onmessage = (list) => {
                    received++
                    if (list.length) found.value = true
                    item.suggestions.push(...list)
                }
                const before = dismissals
                try {
                    const sent = await invoke('spellcheck_check', {session, text: record.content, onSentence: channel})
                    await arrived(() => received >= sent)
                    // 검사하는 사이에 예외 등록한 지적은 검사기가 아직 모른다.
                    if (dismissals !== before) await dropDismissed(item)
                } finally {
                    item.checking = false
                }
                if (gen !== generation) return
                if (!item.suggestions.length) items.value.splice(items.value.indexOf(item), 1)
                progress.done++
            }
            if (gen === generation) finished.value = !stopping.value
        } catch (e) {
            // 중지는 검사기를 끝내는 것이라 진행 중이던 검사가 오류로 돌아온다.
            if (gen === generation && !stopping.value) error.value = String(e)
        } finally {
            if (gen === generation) {
                running.value = false
                // 검사가 끝나면 검사기를 끝내 메모리를 돌려준다.
                await invoke('spellcheck_stop').catch((e) => { error.value = String(e) })
            }
        }
    }

    async function stop() {
        stopping.value = true
        await invoke('spellcheck_stop')
    }

    async function arrived(done) {
        for (let waited = 0; !done(); waited += 10) {
            if (waited >= 5000) throw new Error('검사 결과를 다 받지 못했습니다.')
            await new Promise((resolve) => setTimeout(resolve, 10))
        }
    }

    // 거른 목록으로 통째로 바꾸지 않는다. 기다리는 사이에 새 밑줄이 붙을 수 있다.
    async function dropDismissed(item) {
        const asked = [...item.suggestions]
        if (!asked.length) return
        const kept = await invoke('spellcheck_filter', {list: asked})
        const pair = (s) => JSON.stringify([s.from, s.to])
        const keep = new Set(kept.map(pair))
        const drop = new Set(asked.map(pair).filter((p) => !keep.has(p)))
        item.suggestions = item.suggestions.filter((s) => !drop.has(pair(s)))
    }

    async function accept(item, suggestion) {
        if (acting.value || item.checking) return
        acting.value = true
        item.error = ''
        try {
            const applied = await invoke('spellcheck_apply', {
                activityId: item.activity_id,
                studentId: item.student_id,
                expected: item.content,
                target: suggestion,
                rest: item.suggestions.filter((s) => s !== suggestion),
                snapshot: !item.snapshotTaken,
            })
            item.snapshotTaken = true
            item.content = applied.content
            item.suggestions = applied.rest
        } catch (e) {
            item.error = String(e)
        } finally {
            // 이 적용이 올린 records 한 번만 반영한다. 그 사이의 바깥 변경은 낡음으로 남는다.
            if (stamp.value !== null) {
                const [records, ...others] = stamp.value.split(',')
                stamp.value = [Number(records) + 1, ...others].join(',')
            }
            acting.value = false
        }
    }

    async function dismiss(item, suggestion) {
        if (acting.value) return
        acting.value = true
        item.error = ''
        try {
            await invoke('spellcheck_dismiss', {from: suggestion.from, to: suggestion.to})
            dismissals++
            // 같은 지적은 다른 기록에서도 지운다.
            for (const other of [...items.value]) await dropDismissed(other)
        } catch (e) {
            item.error = String(e)
        } finally {
            acting.value = false
        }
    }

    async function fetchDismissed() {
        dismissed.value = await invoke('spellcheck_dismissed')
    }

    async function restore(rule) {
        await invoke('spellcheck_restore', {from: rule.from, to: rule.to})
        await fetchDismissed()
    }

    async function removeEngine() {
        await invoke('spellcheck_remove')
        await fetchStatus()
    }

    function clearResults() {
        stamp.value = null
        generation++
        running.value = false
        stopping.value = false
        finished.value = false
        error.value = ''
        items.value = []
        progress.done = 0
        progress.total = 0
        found.value = false
        // 조건 없이 끝낸다. 새로 고침 뒤에는 running이 거짓인데 검사기는 남아 있다.
        invoke('spellcheck_stop').catch((e) => { error.value = String(e) })
    }

    function dropIfStale() {
        if (step.value !== 3 || !isStale.value || acting.value) return
        clearResults()
        staleNotice.value = '맞춤법 검사 이후 학교생활기록부 내용이 바뀌어 검사 결과를 초기화하였습니다. 다시 검사하세요.'
        step.value = 2
    }

    // 화면이 없어도(기록 화면에서 고치는 중에도) 바로 멈춘다. 낡은 결과는 어차피 버리므로 더 계산할 이유가 없다.
    // 적용·예외 등록 중에는 미루고, 끝날 때 다시 본다.
    watch([isStale, acting], () => dropIfStale())

    function reset() {
        clearResults()
        step.value = 1
        unit.value = 'area'
        scopeMode.value = 'all'
        selectedIds.value = []
        staleNotice.value = ''
    }

    return {
        step, unit, scopeMode, selectedIds, staleNotice, isStale, dropIfStale,
        status, running, stopping, progress, items, acting, found, finished, error, dismissed,
        fetchStatus, installing, installPercent, installError, install,
        run, stop, accept, dismiss, fetchDismissed, restore, removeEngine, reset,
    }
})
