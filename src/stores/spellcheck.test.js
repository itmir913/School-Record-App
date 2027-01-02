import {afterEach, beforeEach, describe, expect, it, vi} from 'vitest'
import {createPinia, setActivePinia} from 'pinia'

const tauri = vi.fn()
vi.mock('@tauri-apps/api/core', () => ({
    invoke: (...args) => tauri(...args),
    Channel: class {},
}))

const {useSpellcheckStore, ENGINE_IDLE_MS} = await import('./spellcheck.js')
const {invoke} = await import('./ipc.js')

const first = {start: 0, end: 2, from: '역활', to: '역할'}
const second = {start: 3, end: 5, from: '함.', to: '함!'}
const item = (suggestions) => ({content: '역활 함.', suggestions, checking: false, error: ''})

describe('맞춤법 검사 스토어', () => {
    let store
    beforeEach(() => {
        setActivePinia(createPinia())
        tauri.mockReset()
        store = useSpellcheckStore()
    })

    // 앞 테스트의 감시자가 남아 다음 테스트의 명령을 부르지 않게 한다.
    afterEach(() => store.$dispose())

    it('예외 등록하는 동안에는 적용하지 않고, 그 사이에 붙은 밑줄을 버리지 않는다', async () => {
        const target = item([first, second])
        store.items.push(target)
        const late = {start: 6, end: 7, from: '가', to: '나'}
        let answer
        tauri.mockImplementation((command) => {
            if (command === 'spellcheck_filter') return new Promise((resolve) => { answer = resolve })
            return Promise.resolve()
        })
        const dismissing = store.dismiss(store.items[0], first)
        await vi.waitFor(() => expect(answer).toBeTruthy())
        store.items[0].suggestions.push(late)
        await store.accept(store.items[0], second)
        answer([second])
        await dismissing
        expect(tauri.mock.calls.map((c) => c[0])).not.toContain('spellcheck_apply')
        expect(store.items[0].suggestions).toEqual([second, late])
        expect(store.acting).toBe(false)
    })

    it('다운로드는 진행률을 적고, 끝나면 설치 상태를 다시 읽는다. 실패하면 문구를 남긴다', async () => {
        const seen = []
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_install') {
                args.onProgress.onmessage({received: 1, total: 4})
                seen.push([store.installing, store.installPercent])
                return Promise.resolve()
            }
            return Promise.resolve({installed: true})
        })
        await store.install()
        expect(seen).toEqual([[true, 25]])
        expect(store.status).toEqual({installed: true})
        expect(store.installing).toBe(false)

        tauri.mockRejectedValue('다운로드하지 못했습니다.')
        await store.install()
        expect(store.installError).toBe('다운로드하지 못했습니다.')
        expect(store.installing).toBe(false)
    })

    it('검사 중에 기록이 바뀌면, 화면이 없어도 바로 남은 기록을 보내지 않고 검사기를 끝낸다', async () => {
        const record = (id) => ({id, content: '역활 함.', activity_id: 1, student_id: id})
        let answer
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true}))})
            if (command === 'spellcheck_records') return Promise.resolve([record(1), record(2), record(3)])
            if (command === 'spellcheck_check') return new Promise((resolve) => { answer = resolve })
            return Promise.resolve()
        })
        const sent = () => tauri.mock.calls.map((c) => c[0])
        const running = store.run()
        await vi.waitFor(() => expect(answer).toBeTruthy())

        // 기록 화면에서 고친다. 맞춤법 화면을 거치지 않아도 검사기를 끝낸다.
        await invoke('upsert_record', {})
        await vi.waitFor(() => expect(sent()).toContain('spellcheck_stop'))
        expect(store.running).toBe(false)
        answer({sent: 0})
        await running
        expect(sent().filter((c) => c === 'spellcheck_check')).toHaveLength(1)
        expect(store.items).toEqual([])
        expect(store.running).toBe(false)
        expect(store.step).toBe(2)
    })

    it('캐시로 아는 것은 먼저 보이고, 남은 문장이 있는 기록만 검사한다', async () => {
        const record = (id) => ({id, content: '역활 함.', activity_id: 1, student_id: id})
        tauri.mockImplementation((command) => {
            if (command === 'spellcheck_records') return Promise.resolve([record(1), record(2), record(3)])
            if (command === 'spellcheck_prepare') {
                return Promise.resolve({records: [
                    {suggestions: [first], pending: false},
                    {suggestions: [], pending: false},
                    {suggestions: [], pending: true},
                ]})
            }
            return Promise.resolve({sent: 0})
        })
        await store.run()
        expect(tauri.mock.calls.filter((c) => c[0] === 'spellcheck_check')).toHaveLength(1)
        expect(store.items.map((i) => [i.id, i.suggestions.length, i.checking])).toEqual([[1, 1, false], [2, 0, false], [3, 0, false]])
        expect(store.progress).toEqual({done: 3, total: 3})
        expect(store.finished).toBe(true)
    })

    it('중지하거나 오류로 끝나도 먼저 보인 밑줄은 적용할 수 있게 남는다', async () => {
        const record = (id) => ({id, content: '역활 함.', activity_id: 1, student_id: id})
        tauri.mockImplementation((command) => {
            if (command === 'spellcheck_records') return Promise.resolve([record(1), record(2)])
            if (command === 'spellcheck_prepare') {
                return Promise.resolve({records: [{suggestions: [], pending: true}, {suggestions: [first], pending: true}]})
            }
            if (command === 'spellcheck_check') return Promise.reject('검사기 오류')
            return Promise.resolve()
        })
        await store.run()
        expect(store.error).toBe('검사기 오류')
        // 검사하지 못한 기록은 '이상 없음'으로 보이면 안 된다.
        expect(store.items.map((i) => [i.id, i.checking, i.unchecked])).toEqual([[1, false, true], [2, false, true]])
    })

    it('검사가 끝나면 검사기를 끝내 메모리를 돌려준다', async () => {
        tauri.mockImplementation((command) => Promise.resolve(command === 'spellcheck_records' ? [] : command === 'spellcheck_prepare' ? {records: []} : null))
        await store.run()
        expect(tauri.mock.calls.at(-1)[0]).toBe('spellcheck_stop')
    })

    it('닫을 때는 검사 중이 아니어도 검사기를 끝낸다', () => {
        tauri.mockResolvedValue()
        store.reset()
        expect(tauri).toHaveBeenCalledWith('spellcheck_stop')
    })

    it('검사한 뒤 내용이 바뀌면 결과를 비우고 범위 선택으로 돌아간다. 여기서 적용한 것은 비우지 않는다', async () => {
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true}))})
            if (command === 'spellcheck_records') {
                return Promise.resolve([{id: 1, content: '역활 함.', activity_id: 1, student_id: 1}])
            }
            if (command === 'spellcheck_check') {
                args.onSentence.onmessage([first, second])
                return Promise.resolve({sent: 1})
            }
            if (command === 'spellcheck_apply') return Promise.resolve({content: '역할 함.', rest: [second]})
            return Promise.resolve()
        })
        await store.run()
        await store.accept(store.items[0], first)
        store.dropIfStale()
        expect(store.step).toBe(3)
        await invoke('upsert_record', {})
        store.dropIfStale()
        expect(store.step).toBe(2)
        expect(store.items).toEqual([])
        expect(store.staleNotice).toContain('다시 검사')
    })

    it('직접 고친 글은 제안의 자리에 넣고, 고친 기록으로 표시한다', async () => {
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_records') return Promise.resolve([{id: 1, content: '역활 함.', activity_id: 1, student_id: 1}])
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [first], pending: false}))})
            if (command === 'spellcheck_apply') return Promise.resolve({content: '직책 함.', rest: []})
            return Promise.resolve()
        })
        await store.run()
        expect(await store.accept(store.items[0], store.items[0].suggestions[0], '직책')).toBe(true)
        const [, args] = tauri.mock.calls.find((c) => c[0] === 'spellcheck_apply')
        expect(args.target).toEqual({...first, to: '직책'})
        expect(args.rest).toEqual([])
        expect(store.items[0].edited).toBe(true)
    })

    it('적용하는 사이에 낀 바깥 변경은 적용이 끝나면 결과를 비운다', async () => {
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true}))})
            if (command === 'spellcheck_records') {
                return Promise.resolve([{id: 1, content: '역활 함.', activity_id: 1, student_id: 1}])
            }
            if (command === 'spellcheck_check') {
                args.onSentence.onmessage([first, second])
                return Promise.resolve({sent: 1})
            }
            if (command === 'spellcheck_apply') {
                return invoke('upsert_record', {}).then(() => ({content: '역할 함.', rest: [second]}))
            }
            return Promise.resolve()
        })
        await store.run()
        await store.accept(store.items[0], first)
        await vi.waitFor(() => expect(store.step).toBe(2))
        expect(store.items).toEqual([])
        expect(store.staleNotice).not.toBe('')
    })

    it('응답보다 늦게 온 밑줄을 기다린다', async () => {
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true}))})
            if (command === 'spellcheck_records') {
                return Promise.resolve([{id: 1, content: '역활 함.', activity_id: 1, student_id: 1}])
            }
            if (command === 'spellcheck_check') {
                setTimeout(() => args.onSentence.onmessage([first]), 30)
                return Promise.resolve({sent: 1})
            }
            return Promise.resolve(0)
        })
        await store.run()
        expect(store.items.map((i) => i.suggestions)).toEqual([[first]])
        expect(store.finished).toBe(true)
    })

    it('보관 경고는 검사를 멈추지 않고 문구 하나로 남는다', async () => {
        const record = (id) => ({id, content: '역활 함.', activity_id: 1, student_id: id})
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_records') return Promise.resolve([record(1), record(2)])
            if (command === 'spellcheck_prepare') {
                return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true})), warning: null})
            }
            if (command === 'spellcheck_check') return Promise.resolve({sent: 0, warning: '보관하지 못했습니다.'})
            if (command === 'spellcheck_stop') return Promise.resolve('보관하지 못했습니다.')
            return Promise.resolve()
        })
        await store.run()
        expect(store.finished).toBe(true)
        expect(store.error).toBe('')
        expect(called().filter((c) => c === 'spellcheck_check')).toHaveLength(2)
        expect(store.cacheWarning).toBe('보관하지 못했습니다.')
    })

    it('다음 저장이 되면 보관 경고를 지운다', async () => {
        let stops = '보관하지 못했습니다.'
        tauri.mockImplementation((command, args) => {
            if (command === 'spellcheck_records') return Promise.resolve([{id: 1, content: '역활 함.', activity_id: 1, student_id: 1}])
            if (command === 'spellcheck_prepare') return Promise.resolve({records: args.texts.map(() => ({suggestions: [], pending: true}))})
            if (command === 'spellcheck_check') return Promise.resolve({sent: 0, warning: '보관하지 못했습니다.'})
            if (command === 'spellcheck_stop') return Promise.resolve(stops)
            return Promise.resolve()
        })
        stops = null
        await store.run()
        expect(store.cacheWarning).toBe('')
    })

    const record = () => ({content: '역활 함.', activity_id: 1, student_id: 1})
    const called = () => tauri.mock.calls.map((c) => c[0])

    it('셀 하나 검사: 도구가 없으면 검사기를 띄우지 않고 안내만 한다', async () => {
        tauri.mockResolvedValue({state: 'missing'})
        await store.openSingle(record())
        expect(store.single.notice).toBe('missing')
        expect(store.single.checking).toBe(false)
        expect(called()).not.toContain('spellcheck_begin')
    })

    const answerCell = () => tauri.mockImplementation((command, args) => {
        if (command === 'spellcheck_status') return Promise.resolve({state: 'ready'})
        if (command === 'spellcheck_prepare') return Promise.resolve({records: [{suggestions: [], pending: true}]})
        if (command === 'spellcheck_check') {
            args.onSentence.onmessage([first])
            return Promise.resolve({sent: 1})
        }
        return Promise.resolve()
    })
    const stops = () => called().filter((c) => c === 'spellcheck_stop').length

    it('셀 하나 검사: 검사기를 켜 두고, 한동안 검사가 없으면 끝낸다', async () => {
        vi.useFakeTimers()
        try {
            answerCell()
            await store.openSingle(record())
            expect(store.single.suggestions).toEqual([first])
            await store.closeSingle()
            await vi.advanceTimersByTimeAsync(ENGINE_IDLE_MS - 1)
            expect(stops()).toBe(0)
            await store.openSingle(record())
            await vi.advanceTimersByTimeAsync(ENGINE_IDLE_MS - 1)
            expect(stops()).toBe(0)
            await vi.advanceTimersByTimeAsync(1)
            expect(stops()).toBe(1)
        } finally {
            vi.useRealTimers()
        }
    })

    it('기록 화면을 벗어나면 켜 둔 검사기를 바로 끝낸다', async () => {
        answerCell()
        await store.releaseEngine()
        expect(stops()).toBe(0)
        await store.openSingle(record())
        await store.releaseEngine()
        await store.releaseEngine()
        expect(stops()).toBe(1)
    })

    it('셀 하나 검사: 검사 중에 닫으면 검사기를 끝내고 결과를 버린다', async () => {
        let answer
        tauri.mockImplementation((command) => {
            if (command === 'spellcheck_status') return Promise.resolve({state: 'ready'})
            if (command === 'spellcheck_prepare') return Promise.resolve({records: [{suggestions: [], pending: true}]})
            if (command === 'spellcheck_check') return new Promise((resolve) => { answer = resolve })
            return Promise.resolve()
        })
        const opening = store.openSingle(record())
        await vi.waitFor(() => expect(answer).toBeTruthy())
        await store.closeSingle()
        answer({sent: 0})
        await opening
        expect(store.single).toBeNull()
        expect(called().filter((c) => c === 'spellcheck_stop')).toHaveLength(1)
    })
})
