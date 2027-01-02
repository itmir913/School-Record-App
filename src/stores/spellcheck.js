import {defineStore} from 'pinia'
import {computed, reactive, ref, watch} from 'vue'
import {Channel, invoke, revisions} from './ipc.js'

// 검사 결과의 바탕 데이터. 바뀌면 결과를 비운다.
const BASIS = ['records', 'students', 'areas', 'activities']
const basis = () => BASIS.map((d) => revisions[d]).join(',')

// 단계·선택·결과를 스토어에 두어 다른 화면에 다녀와도 이어진다. 밑줄 계산·적용·예외는 Rust가 한다.
export const ENGINE_IDLE_MS = 3 * 60 * 1000

export const useSpellcheckStore = defineStore('spellcheck', () => {
    const status = ref(null)
    // 0은 검사 도구 설치·업데이트·삭제 단계다.
    const step = ref(0)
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
    // 검사 대상 전부. `checking`은 아직 끝나지 않음, `active`는 지금 검사 중, `unchecked`는 끝내 검사하지 못함.
    const items = ref([])
    const filter = ref('all') // 'all' | 'fix'
    // 적용·예외 등록은 한 번에 하나만 한다. 겹치면 옛 위치의 밑줄이 되살아난다.
    const acting = ref(false)
    // 이번 검사에서 밑줄을 하나라도 찾았는지
    const found = ref(false)
    let dismissals = 0
    const finished = ref(false)
    const error = ref('')
    // 검사 결과를 이 컴퓨터에 보관하거나 지우지 못했다는 경고. 검사는 계속하고, 문구는 하나만 둔다.
    // 저장 경고는 마지막 저장의 결과가 덮는다(성공하면 사라진다). 읽기·삭제 경고는 다음 검사까지 남는다.
    const saveWarning = ref('')
    const cacheNotice = ref('')
    const cacheWarning = computed(() => saveWarning.value || cacheNotice.value)
    const saved = (warning) => { saveWarning.value = warning || '' }
    const notice = (warning) => { if (warning) cacheNotice.value = warning }
    const clearWarnings = () => { saveWarning.value = cacheNotice.value = '' }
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
            clearWarnings()
            notice(await invoke('spellcheck_install', {onProgress}))
            await fetchStatus()
        } catch (e) {
            installError.value = String(e)
            // 일부만 바뀌었을 수 있다. 상태를 못 읽어도 위의 문구는 남는다.
            await fetchStatus().catch(() => {})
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
        clearWarnings()
        items.value = []
        filter.value = 'all'
        found.value = false
        progress.done = 0
        progress.total = 0
        try {
            cancelIdleStop()
            const session = await invoke('spellcheck_begin')
            const records = await invoke('spellcheck_records', {unit: by, ids})
            if (gen !== generation) return
            progress.total = records.length
            // 대상을 먼저 모두 보이고, 캐시로 알 수 있는 것부터 채운다. 남은 문장이 있는 기록만 검사한다.
            items.value = records.map((record) => ({
                ...record, suggestions: [], checking: true, active: false, unchecked: false,
                snapshotTaken: false, edited: false, error: '',
            }))
            const before = dismissals
            const {records: prepared, warning} = await invoke('spellcheck_prepare', {session, texts: records.map((r) => r.content)})
            if (gen !== generation) return
            notice(warning)
            const waiting = []
            records.forEach((record, i) => {
                const {suggestions, pending} = prepared[i]
                const item = items.value[i]
                item.suggestions = [...suggestions]
                item.checking = pending
                if (suggestions.length) found.value = true
                if (pending) waiting.push({record, item})
                else progress.done++
            })
            if (dismissals !== before) for (const item of [...items.value]) await dropDismissed(item)
            for (const {record, item} of waiting) {
                if (gen !== generation || stopping.value) break
                item.active = true
                try {
                    await checkItem(session, item, record.content)
                } finally {
                    item.active = false
                }
                if (gen !== generation) return
                item.checking = false
                progress.done++
            }
            if (gen === generation) finished.value = !stopping.value
        } catch (e) {
            // 중지는 검사기를 끝내는 것이라 진행 중이던 검사가 오류로 돌아온다.
            if (gen === generation && !stopping.value) error.value = String(e)
        } finally {
            if (gen === generation) {
                // 중지했거나 오류로 끝나면 검사하지 못한 기록이 남는다. 먼저 보인 밑줄은 적용할 수 있어야 한다.
                items.value.forEach((item) => {
                    if (item.checking) item.unchecked = true
                    item.checking = false
                })
                running.value = false
                // 검사가 끝나면 검사기를 끝내 메모리를 돌려준다.
                await invoke('spellcheck_stop')
                    .then((warning) => { if (gen === generation) saved(warning) })
                    .catch((e) => { error.value = String(e) })
            }
        }
    }

    // 밑줄은 문장마다 `item`에 붙는다.
    async function checkItem(session, item, text) {
        const channel = new Channel()
        let received = 0
        channel.onmessage = (list) => {
            received++
            if (list.length) found.value ||= items.value.includes(item)
            // 먼저 보인 밑줄이 다시 올 수 있다. 같은 자리는 하나만 두고 글의 순서로 둔다.
            const known = new Set(item.suggestions.map((s) => s.start))
            item.suggestions = [...item.suggestions, ...list.filter((s) => !known.has(s.start))]
                .sort((a, b) => a.start - b.start)
        }
        const dismissedAt = dismissals
        const {sent, warning} = await invoke('spellcheck_check', {session, text, onSentence: channel})
        // 파일을 닫은 뒤 늦게 온 경고는 버린다.
        if (items.value.includes(item) || single.value === item) saved(warning)
        await arrived(() => received >= sent)
        // 검사하는 사이에 예외 등록한 지적은 검사기가 아직 모른다.
        if (dismissals !== dismissedAt) await dropDismissed(item)
    }

    // 기록 화면에서는 칸마다 이어서 검사한다. 검사기를 바로 끄면 다음 칸에서 모델을 다시 읽어 오래 걸리므로,
    // 한동안 검사가 없을 때 끈다. 파일 닫기와 도구 설치·삭제는 Rust가 바로 끈다.
    let idleTimer = null

    function cancelIdleStop() {
        clearTimeout(idleTimer)
        idleTimer = null
    }

    function scheduleIdleStop() {
        cancelIdleStop()
        idleTimer = setTimeout(releaseEngine, ENGINE_IDLE_MS)
    }

    // 켜 둔 검사기를 지금 끈다. 검사 중이면 그 검사가 끝나며 정리한다.
    async function releaseEngine() {
        if (idleTimer === null) return
        cancelIdleStop()
        try {
            saved(await invoke('spellcheck_stop'))
        } catch (e) {
            error.value = String(e)
        }
    }

    // 기록 화면의 셀 하나. 모달이 열려 있는 동안만 산다.
    const single = ref(null)
    let singleGeneration = 0

    async function openSingle(record) {
        const gen = ++singleGeneration
        single.value = {
            ...record, suggestions: [], checking: true, active: true, unchecked: false,
            snapshotTaken: false, edited: false, error: '', notice: '',
        }
        const item = single.value
        const end = (notice) => {
            item.notice = notice
            item.checking = item.active = false
        }
        // 검사 도구는 하나만 띄운다.
        if (running.value) return end('running')
        cancelIdleStop()
        clearWarnings()
        try {
            await fetchStatus()
            if (gen !== singleGeneration) return
            if (!['ready', 'update'].includes(status.value.state)) return end('missing')
            const session = await invoke('spellcheck_begin')
            const {records: [{suggestions, pending}], warning} = await invoke('spellcheck_prepare', {session, texts: [item.content]})
            if (gen !== singleGeneration) return
            notice(warning)
            item.suggestions = [...suggestions]
            if (pending) await checkItem(session, item, item.content)
        } catch (e) {
            if (gen === singleGeneration) item.error = String(e)
        }
        if (gen !== singleGeneration) return
        end('')
        scheduleIdleStop()
    }

    async function closeSingle() {
        const item = single.value
        singleGeneration++
        single.value = null
        // 검사 중에 닫으면 검사기를 끝낸다.
        if (item?.checking && !running.value) await invoke('spellcheck_stop')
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

    // `to`는 교사가 고친 글일 수 있다. 자리(start·end·from)는 제안 그대로다.
    async function accept(item, suggestion, to = suggestion.to) {
        if (acting.value || item.checking) return false
        acting.value = true
        item.error = ''
        try {
            const applied = await invoke('spellcheck_apply', {
                activityId: item.activity_id,
                studentId: item.student_id,
                expected: item.content,
                target: {...suggestion, to},
                rest: item.suggestions.filter((s) => s !== suggestion),
                snapshot: !item.snapshotTaken,
            })
            item.snapshotTaken = true
            item.content = applied.content
            item.suggestions = applied.rest
            item.edited = true
            return true
        } catch (e) {
            item.error = String(e)
            return false
        } finally {
            // 이 적용이 올린 records 한 번만 반영한다. 그 사이의 바깥 변경은 낡음으로 남는다.
            // 기록 화면에서 적용한 것은 전체 검사 결과 밖의 변경이라 결과를 낡게 둔다.
            if (stamp.value !== null && items.value.includes(item)) {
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
            if (single.value) await dropDismissed(single.value)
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
        clearWarnings()
        notice(await invoke('spellcheck_remove'))
        await fetchStatus()
    }

    function clearResults() {
        stamp.value = null
        generation++
        running.value = false
        stopping.value = false
        finished.value = false
        error.value = ''
        clearWarnings()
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
        singleGeneration++
        single.value = null
        clearResults()
        step.value = 0
        unit.value = 'area'
        scopeMode.value = 'all'
        selectedIds.value = []
        staleNotice.value = ''
    }

    return {
        step, unit, scopeMode, selectedIds, staleNotice, isStale, dropIfStale,
        status, running, stopping, progress, items, filter, acting, found, finished, error, dismissed,
        cacheWarning, fetchStatus, installing, installPercent, installError, install,
        run, stop, single, openSingle, closeSingle, releaseEngine, accept, dismiss, fetchDismissed, restore, removeEngine, reset,
    }
})
