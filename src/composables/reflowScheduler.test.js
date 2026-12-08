import {describe, expect, it} from 'vitest'
import {nextTick as vueNextTick, ref, watch} from 'vue'
import {createReflowScheduler} from './reflowScheduler'

const tick = () => Promise.resolve()

function make() {
  const calls = {n: 0}
  const s = createReflowScheduler({run: () => { calls.n++ }, nextTick: tick})
  return {s, calls}
}

describe('createReflowScheduler', () => {
  it('같은 동기 구간의 여러 mark는 run 한 번', async () => {
    const {s, calls} = make()
    s.mark(); s.mark(); s.mark()
    await s.settled()
    expect(calls.n).toBe(1)
  })

  it('mark한 동기 구간에서 부른 settled는 run 뒤에 끝난다', async () => {
    const {s, calls} = make()
    s.mark()
    const p = s.settled()
    expect(calls.n).toBe(0)
    await p
    expect(calls.n).toBe(1)
  })

  it('계기 없이 settled는 run 없이 끝난다', async () => {
    const {s, calls} = make()
    await s.settled()
    expect(calls.n).toBe(0)
  })

  it('실행 중 mark가 오면 한 번 더 돌고, settled는 그 뒤에 끝난다', async () => {
    let s
    const calls = {n: 0}
    s = createReflowScheduler({
      run: () => { calls.n++; if (calls.n === 1) s.mark() },
      nextTick: tick,
    })
    s.mark()
    await s.settled()
    expect(calls.n).toBe(2)
  })

  it('request는 계기 없이도 한 번 돌고 그 완료에 resolve', async () => {
    const {s, calls} = make()
    await s.request()
    expect(calls.n).toBe(1)
  })

  it('dispose 뒤에는 mark·request가 무시되고 promise는 바로 끝난다', async () => {
    const {s, calls} = make()
    s.dispose()
    s.mark()
    await s.request()
    await s.settled()
    expect(calls.n).toBe(0)
  })

  it('대기 중 dispose되면 run 없이 settled가 끝난다', async () => {
    const {s, calls} = make()
    s.mark()
    const p = s.settled()
    s.dispose()
    await p
    expect(calls.n).toBe(0)
  })

  it('실제 Vue watch: 계기 변경 직후 settled는 watch와 run 뒤에 끝난다', async () => {
    const order = []
    const s = createReflowScheduler({run: () => order.push('run'), nextTick: vueNextTick})
    const src = ref(0)
    const stop = watch(() => [src.value], () => { order.push('watch'); s.mark() })
    src.value++
    await s.settled()
    expect(order).toEqual(['watch', 'run'])
    stop()
  })
})
