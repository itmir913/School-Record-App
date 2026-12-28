import {nextTick} from 'vue'

/**
 * KeepAlive 캐시를 즉시 버리고 보이는 화면을 새로 만든다(스냅샷 복원 뒤, #133 A1·A4).
 * 순서를 바꾸지 말 것: ① include를 비워 숨은 인스턴스를 지금 언마운트 ② nextTick
 * ③ **같은 틱에서** include를 되돌리고 key를 올린다(먼저 올리면 새 인스턴스의 onActivated가 불리지 않는다).
 *
 * @param {import('vue').Ref<string[]>} include
 * @param {import('vue').Ref<number>} key
 */
export async function resetKeepAlive(include, key, names) {
  include.value = []
  await nextTick()
  include.value = names
  key.value++
}
