import HomeView from '../views/HomeView.vue'
import WorkspaceView from '../views/WorkspaceView.vue'
import { useProjectStore } from '../stores/project'
import { useUpdateStore } from '../stores/updateStore.js'

// 기록(history) 종류와 무관한 경로·가드. 테스트가 메모리 기록으로 같은 가드를 돌리려고 index.js와 나눴다.
export const routes = [
  {
    path: '/',
    component: HomeView,
    // 시작 화면으로 오면 **조건 없이** 파일을 닫아 잠금을 푼다(뒤로 가기, 왼쪽 메뉴의 닫기 단추).
    // isOpen을 조건으로 삼으면 새로 고침(F5)을 놓친다 — store는 초기화되지만 Rust 연결과 잠금은 남는다.
    // 열린 파일이 없으면 Rust 쪽은 아무것도 하지 않는다.
    //
    // **이 가드는 오류를 던지지 않는다.** 던지면 이동이 취소되는데, 이미 화면 상태를 지운 뒤라 빈 작업 화면에
    // 갇힌다. 실패는 closeError에 담겨 시작 화면에 보인다. (아래 afterEach가 replace의 결과를 잡지 않는 근거)
    beforeEnter: async () => {
      try {
        await useProjectStore().closeProject()
      } catch {
        // closeProject가 이미 closeError에 담았다.
      }
    },
  },
  {
    path: '/workspace',
    component: WorkspaceView,
    beforeEnter: () => {
      if (!useProjectStore().ready) return '/'
    },
  },
]

/**
 * 이동이 확정된 뒤 작업 화면에 남았는지 본다.
 * - 파일이 닫혔으면(ready 거짓) 시작 화면으로 내보낸다. 뒤로 가기 뒤 닫기를 기다리는 사이 앞으로 가기를
 *   누르면 첫 이동이 취소되고, 둘째 이동은 /workspace→/workspace라 beforeEnter가 돌지 않는다.
 * - 열려 있으면 떠나기가 취소돼 남은 것이다. 기록 화면의 입력 막기를 푼다.
 *
 * replace의 결과는 잡지 않는다. 중복·취소된 이동은 오류 없이 끝나고, 거부되는 것은 가드가 던질 때뿐인데
 * 위 두 가드와 기록 화면의 떠나기 훅은 던지지 않는다.
 */
export function installGuards(router) {
  // 업데이트를 받거나 암호화를 바꾸는 동안에는 작업 화면을 떠나지 않는다(뒤로 가기 포함). 떠나면 파일을 닫는다.
  router.beforeEach((to, from) => {
    if (from.path === '/workspace' && to.path !== '/workspace' && (useUpdateStore().installing || useProjectStore().encrypting)) return false
  })

  router.afterEach((to) => {
    if (to.path !== '/workspace') return
    const project = useProjectStore()
    if (!project.ready) router.replace('/')
    else project.endLeave()
  })
}
