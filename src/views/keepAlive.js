/**
 * KeepAlive로 상태를 남기는 화면과, 그 화면이 들고 있는 상태의 선언표(#133).
 * **새 화면은 넣지 않는 것이 기본이다.** 넣지 않은 화면은 들어올 때마다 새로 만들어진다.
 *
 * freshness-rules.test.js가 화면의 모든 최상위 ref/shallowRef를 이 표와 대조한다.
 * - 'selection': DB의 id를 든 선택. 소스에 `useLiveSelection(이름`이 있어야 한다.
 * - ['result', 사유]: DB에서 온 결과. 낡았을 때 어떻게 새로 고치는지 적는다.
 * - 'ui': 화면 조작 상태. `ref(null)`·`ref([])`이면 ['ui', 사유]로 적는다.
 */
export const KEEP_ALIVE = ['StudentSection', 'SimilaritySection', 'InspectSection', 'ReplaceSection', 'ChecklistSection', 'QuickStartSection']
