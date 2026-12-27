import {ref} from 'vue'
import {readSheet} from '../services/spreadsheet'

/**
 * 엑셀·CSV 파일을 읽어 표로 넘기는 공용 경로(#113).
 *
 * 파일을 받는 화면(가져오기, 학생 일괄 추가, 영역 학생 일괄배정, 치환 규칙·유의어 일괄 추가, 빠른 시작)이
 * 모두 이것을 쓴다. 따로 두면 화면마다 오류 문구가 갈리고, 읽는 중 막기 같은 대책이 한 곳에만
 * 들어간다.
 *
 * **읽는 중에는 새 파일을 받지 않는다(먼저 넣은 파일이 이긴다).** 읽기는 비동기라, 받으면 앞
 * 파일의 읽기가 늦게 끝날 때 뒤 파일의 상태를 덮는다(CDP로 재현). 드롭존 단추의 disabled는
 * click만 막고 drop 이벤트는 막지 못하므로 여기서 막는다.
 *
 * `multiple: true`면 한 번에 넣은 파일을 모두 **차례로** 읽는다(빠른 시작). 다 읽을 때까지 `reading`이
 * 참이다. 콜백의 둘째 인자로 그 파일이 온다. 기본(`false`)은 지금처럼 첫 파일 하나만 읽는다.
 *
 * @param {object} opts
 * @param {(t: {rows: unknown[][], firstRow: number}, file: File) => (void|Promise<void>)} opts.onTable
 *   2행 이상인 표를 받았을 때. 여기서 던진 예외는 해석 오류로 알린다.
 * @param {(message: string, file: File) => void} opts.onError  사용자에게 보일 오류
 * @param {(file: File) => void} [opts.onStart]  파일을 받아들였을 때(파일 이름·상태 초기화 자리)
 * @param {() => boolean} [opts.isBusy]  호출부 사정으로 지금 받으면 안 될 때 참
 * @param {boolean} [opts.multiple]  여러 파일을 차례로 읽는다
 */
export function useSheetFile({onTable, onError, onStart, isBusy, multiple = false}) {
  const reading = ref(false)
  // 여러 파일을 읽는 동안에는 한 파일이 끝나도 reading을 내리지 않는다.
  let batch = false

  /** 파일 하나를 읽는다. 끝나면(성공·오류 모두) 풀리는 Promise. */
  function run(file) {
    return new Promise(resolve => {
      const done = () => {
        if (!batch) reading.value = false
        resolve()
      }
      onStart?.(file)

      const ext = file.name.split('.').pop().toLowerCase()
      if (ext === 'xls') {
        onError('XLS 형식은 지원되지 않습니다. XLSX 형식으로 변환 후 다시 시도해주세요.', file)
        resolve()
        return
      }
      if (!['csv', 'xlsx'].includes(ext)) {
        onError('CSV(.csv) 또는 엑셀(.xlsx) 파일만 지원합니다.', file)
        resolve()
        return
      }

      reading.value = true
      const reader = new FileReader()
      reader.onerror = () => {
        onError('파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.', file)
        done()
      }
      reader.onload = async (ev) => {
        try {
          const table = await readSheet(ev.target.result, ext)
          if (table.rows.length < 2) {
            onError('데이터가 없습니다. 헤더 행 포함 최소 2행이 필요합니다.', file)
            return
          }
          await onTable(table, file)
        } catch (err) {
          onError('파일을 파싱하는 중 오류가 발생했습니다: ' + (err?.message ?? String(err)), file)
        } finally {
          done()
        }
      }
      try {
        reader.readAsArrayBuffer(file)
      } catch (err) {
        onError('파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.', file)
        done()
      }
    })
  }

  /** 받아들였으면 true, 무시했으면 false */
  function readFile(file) {
    if (reading.value || isBusy?.()) return false
    run(file)
    return true
  }

  /** 여러 파일을 차례로 읽는다. 다 읽으면 true, 받지 않았으면 false로 풀린다. */
  async function readFiles(files) {
    if (reading.value || isBusy?.()) return false
    const list = [...files]
    if (list.length === 0) return false
    batch = true
    reading.value = true
    try {
      for (const f of list) await run(f)
    } finally {
      batch = false
      reading.value = false
    }
    return true
  }

  // 드롭존과 파일 입력의 처리기. 읽는 중 거부는 모두 readFile·readFiles 안에서 한다.
  const dragging = ref(false)

  function onDragOver(e) {
    e.preventDefault()
    dragging.value = true
  }

  function onDragLeave() {
    dragging.value = false
  }

  function take(files) {
    if (multiple) readFiles(files)
    else if (files[0]) readFile(files[0])
  }

  function onDrop(e) {
    e.preventDefault()
    dragging.value = false
    take(e.dataTransfer.files)
  }

  function onFileChange(e) {
    take(e.target.files)
    e.target.value = ''
  }

  return {reading, readFile, readFiles, dragging, onDragOver, onDragLeave, onDrop, onFileChange}
}
