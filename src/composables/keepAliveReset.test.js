import {describe, expect, it} from 'vitest'
import {createRenderer, defineComponent, h, KeepAlive, nextTick, onActivated, onUnmounted, ref, shallowRef} from 'vue'
import {resetKeepAlive} from './keepAliveReset.js'

// DOM 없이 도는 최소 렌더러.
const node = () => ({children: []})
const {createApp} = createRenderer({
  createElement: node, createText: node, createComment: node,
  insert: (child, parent) => { child.parent = parent; parent.children.push(child) },
  remove: (child) => { const c = child.parent?.children; c?.splice(c.indexOf(child), 1) },
  parentNode: (n) => n.parent ?? null,
  nextSibling: () => null,
  patchProp: () => {}, setText: () => {}, setElementText: () => {},
})

describe('resetKeepAlive', () => {
  it('숨은 화면은 바로 언마운트하고, 보이는 화면은 새로 만들며 onActivated가 불린다', async () => {
    const log = []
    const screen = (name) => defineComponent({
      name,
      setup() {
        onActivated(() => log.push(`activated ${name}`))
        onUnmounted(() => log.push(`unmounted ${name}`))
        return () => h('div')
      },
    })
    const A = screen('A')
    const B = screen('B')
    const current = shallowRef(A)
    const include = ref(['A', 'B'])
    const key = ref(0)
    createApp({
      setup: () => () => h(KeepAlive, {include: include.value}, [h(current.value, {key: `${current.value.name}-${key.value}`})]),
    }).mount(node())
    current.value = B
    await nextTick()
    log.length = 0

    await resetKeepAlive(include, key, ['A', 'B'])
    await nextTick()

    expect(log).toContain('unmounted A')
    expect(log).toContain('unmounted B')
    expect(log.at(-1)).toBe('activated B')
  })
})
