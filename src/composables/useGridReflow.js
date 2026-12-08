import {nextTick, onBeforeUnmount, onMounted, ref, watch} from 'vue'
import {createReflowScheduler} from './reflowScheduler'

/**
 * 기록 화면 셀 높이 재계산의 **유일한 입구**.
 *
 * 재계산 계기는 `sources` 한 곳에 모은다. 새 계기는 그 배열에 한 줄 더한다.
 * 감시 형태(단일 getter가 배열을 돌려주는 watch, 기본 flush)는 바꾸지 말 것 — 값이
 * 교체될 때만 발화한다. 그래서 Set·객체 계기는 늘 **교체**로 바꿔야 한다.
 *
 * 계기 목록(호출부 RecordSection의 sources와 함께 볼 것):
 * - 툴바: 틀고정·개인정보 접기·미리보기·셀 높이 고정 / 셀 글자 크기 / 활동 열 접기
 * - 그리드 채움(영역 전환·다시 불러오기·빠른 교체 완료)
 * - 열 너비 단계
 * - 루트 폭 변화(창·사이드바) — 아래 ResizeObserver, 안정 후 1회
 * - 셀 입력 — 행 단위 syncRow(즉시 + 미리보기가 있으면 렌더 뒤 한 번 더)
 *
 * 측정 질의는 document 전역 선택자다. 표는 로딩마다 사라졌다 다시 생기므로 ref로 붙잡지 않는다.
 */
const RESIZE_SETTLE_MS = 150

function verticalPadding(el) {
  const cs = getComputedStyle(el)
  return parseFloat(cs.paddingTop) + parseFloat(cs.paddingBottom)
}

// 활동 셀에서 textarea를 뺀 나머지 높이 (바이트/Copy 줄 + td 상하 패딩)
function cellOverhead(input) {
  const td = input.closest('td')
  if (!td) return 0
  // 입력칸 자신의 위아래 바깥 여백(mb-1.5)도 행 높이에 들어간다. 빼면 3)의 픽셀 올림이
  // 그만큼 어긋나 배율 125%·150%에서 행 경계가 다시 반 픽셀에 걸린다(6px × 1.25 = 7.5).
  const ics = getComputedStyle(input)
  let extra = verticalPadding(td) + parseFloat(ics.marginTop) + parseFloat(ics.marginBottom)
  for (const child of td.children) {
    if (child !== input) extra += child.offsetHeight
  }
  return extra
}

// 내용이 잘리지 않는 최소 높이. box-sizing이 border-box이므로
// scrollHeight(테두리 미포함)에 테두리 높이를 더해야 2px이 잘리지 않는다.
function naturalHeight(el) {
  el.style.height = 'auto'
  return el.scrollHeight + (el.offsetHeight - el.clientHeight)
}

function fitInputs(tr, inputs) {
  // 1) 모든 셀을 내용에 맞는 자연 높이로 되돌린 뒤 가장 큰 값을 찾는다.
  let target = Math.max(...inputs.map(naturalHeight))

  // 2) 미리보기 열이 켜져 있으면 그 내용까지 담기도록 높이를 키운다.
  //    td는 행 높이만큼 늘어나므로 td.scrollHeight를 재면 이미 늘어난 행 높이를
  //    되먹임해 셀이 실제 필요보다 계속 커진다. 내부 래퍼를 재야 한다.
  const previewInner = tr.querySelector('.preview-inner')
  if (previewInner) {
    const needed = previewInner.offsetHeight
        + verticalPadding(previewInner.parentElement)
        - cellOverhead(inputs[0])
    target = Math.max(target, needed)
  }

  inputs.forEach(el => { el.style.height = target + 'px' })
  alignRowToDevicePixel(tr)
}

/**
 * 3) 행 높이를 화면 픽셀 단위로 올린다. 소수 픽셀 높이가 쌓이면 행 경계가 픽셀 사이에 걸려,
 *    틀고정 열의 1px 구분선이 스크롤 위치에 따라 흐려지거나 사라진다.
 *    셀 높이로 계산하지 않고 **실제 행을 재서 행 자체의 높이(tr height = 최소 높이)로 맞춘다.**
 *    학생 이름 칸이 활동 칸보다 높아 그 칸이 행 높이를 정하는 경우, 입력칸이 없는 행(활동 열이
 *    모두 접힘)도 같이 맞추기 위해서다.
 *    높이가 아니라 **표 위쪽부터 잰 행의 아래 경계**를 맞춘다. 레이아웃 값은 1/64px 단위라
 *    배율 125%에서 35.2px 같은 값이 정확히 안 되고, 높이만 맞추면 그 오차가 행마다 쌓인다.
 */
function alignRowToDevicePixel(tr) {
  const table = tr.closest('table')
  if (!table) return
  const dpr = window.devicePixelRatio || 1
  const r = tr.getBoundingClientRect()
  const top = r.top - table.getBoundingClientRect().top
  const target = Math.ceil((top + r.height) * dpr - 0.01) / dpr - top
  if (target - r.height < 0.001) return
  tr.style.height = target + 'px'
}

function syncRowHeights(tr) {
  // 이전에 맞춰 둔 행 높이(입력칸이 없던 때의 것)는 걷어내고 다시 잰다.
  tr.style.height = ''
  const inputs = Array.from(tr.querySelectorAll('.cell-input'))
  if (!inputs.length) {
    alignRowToDevicePixel(tr)
    return
  }
  fitInputs(tr, inputs)
}

// 머리 행은 CSS(줄 높이 정수 px 올림)가 맡는다.
function syncAllRows() {
  document.querySelectorAll('.record-table tbody tr').forEach(syncRowHeights)
}

// 셀높이 고정(compact)일 때는 인라인 높이를 걷어내 CSS의 max-h가 적용되게 한다.
function clearAllRowHeights() {
  document.querySelectorAll('.cell-input').forEach(el => { el.style.height = '' })
  document.querySelectorAll('.record-table tbody tr').forEach(tr => { tr.style.height = '' })
}

export function useGridReflow({sources, compact, observe}) {
  const scheduler = createReflowScheduler({
    nextTick,
    run: () => (compact() ? clearAllRowHeights() : syncAllRows()),
  })

  watch(sources, () => scheduler.mark())

  // 창(또는 사이드바) 폭이 바뀌면 줄바꿈 위치가 달라진다. 리사이즈 도중에는 매 프레임
  // 콜백이 오므로 크기 변경이 멈춘 뒤 1회만 예약한다.
  let observer = null
  let timer = null
  let lastWidth = -1
  // 관찰 대상의 현재 폭(px). 레이아웃 제약 판단용(예: 틀고정 열이 화면을 덮지 않게). 재계산 계기와는 무관.
  const width = ref(0)

  function onResize(entries) {
    const w = entries[0].contentRect.width
    width.value = w
    // 세로만 변한 경우(알림 배너 표시 등)는 줄바꿈에 영향이 없다.
    if (w === lastWidth) return
    const isInitial = lastWidth < 0
    lastWidth = w
    // 관찰 시작 직후 오는 첫 콜백은 초기 렌더와 중복이므로 건너뛴다.
    if (isInitial) return
    clearTimeout(timer)
    timer = setTimeout(() => scheduler.mark(), RESIZE_SETTLE_MS)
  }

  onMounted(() => {
    if (observe.value) {
      observer = new ResizeObserver(onResize)
      observer.observe(observe.value)
    }
  })

  onBeforeUnmount(() => {
    clearTimeout(timer)
    timer = null
    observer?.disconnect()
    observer = null
    scheduler.dispose()
  })

  return {
    /**
     * 셀 입력 전용. compact면 아무것도 안 한다. 스케줄러 상태와 무관.
     * 1) 즉시(동기) 그 행을 잰다 — 타자 중 셀 높이가 바로 따라오게.
     * 2) 미리보기 열이 있으면 렌더 뒤 한 번 더 잰다. 입력 직후에는 미리보기가 아직 갱신 전이라
     *    1)만으로는 미리보기가 길어진 만큼 행이 모자라 미리보기 글이 잘린다.
     */
    syncRow(tr) {
      if (compact()) return
      syncRowHeights(tr)
      if (tr.querySelector('.preview-inner')) {
        nextTick(() => {
          if (tr.isConnected && !compact()) syncRowHeights(tr)
        })
      }
    },
    settled: () => scheduler.settled(),
    request: () => scheduler.request(),
    width,
  }
}
