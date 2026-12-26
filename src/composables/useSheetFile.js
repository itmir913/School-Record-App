import {ref} from 'vue'
import {readSheet} from '../services/spreadsheet'

/**
 * 엑셀·CSV 파일 하나를 읽어 표로 넘기는 공용 경로(#113).
 *
 * 파일을 받는 화면(가져오기, 학생 일괄 추가, 영역 학생 일괄배정, 치환 규칙·유의어 일괄 추가)이
 * 모두 이것을 쓴다. 따로 두면 화면마다 오류 문구가 갈리고, 읽는 중 막기 같은 대책이 한 곳에만
 * 들어간다.
 *
 * **읽는 중에는 새 파일을 받지 않는다(먼저 넣은 파일이 이긴다).** 읽기는 비동기라, 받으면 앞
 * 파일의 읽기가 늦게 끝날 때 뒤 파일의 상태를 덮는다(CDP로 재현). 드롭존 단추의 disabled는
 * click만 막고 drop 이벤트는 막지 못하므로 여기서 막는다.
 *
 * @param {object} opts
 * @param {(t: {rows: unknown[][], firstRow: number}) => (void|Promise<void>)} opts.onTable
 *   2행 이상인 표를 받았을 때. 여기서 던진 예외는 해석 오류로 알린다.
 * @param {(message: string) => void} opts.onError  사용자에게 보일 오류
 * @param {(file: File) => void} [opts.onStart]  파일을 받아들였을 때(파일 이름·상태 초기화 자리)
 * @param {() => boolean} [opts.isBusy]  호출부 사정으로 지금 받으면 안 될 때 참
 */
export function useSheetFile({onTable, onError, onStart, isBusy}) {
  const reading = ref(false)

  /** 받아들였으면 true, 무시했으면 false */
  function readFile(file) {
    if (reading.value || isBusy?.()) return false
    onStart?.(file)

    const ext = file.name.split('.').pop().toLowerCase()
    if (ext === 'xls') {
      onError('XLS 형식은 지원되지 않습니다. XLSX 형식으로 변환 후 다시 시도해주세요.')
      return true
    }
    if (!['csv', 'xlsx'].includes(ext)) {
      onError('CSV(.csv) 또는 엑셀(.xlsx) 파일만 지원합니다.')
      return true
    }

    reading.value = true
    const reader = new FileReader()
    reader.onerror = () => {
      reading.value = false
      onError('파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.')
    }
    reader.onload = async (ev) => {
      try {
        const table = await readSheet(ev.target.result, ext)
        if (table.rows.length < 2) {
          onError('데이터가 없습니다. 헤더 행 포함 최소 2행이 필요합니다.')
          return
        }
        await onTable(table)
      } catch (err) {
        onError('파일을 파싱하는 중 오류가 발생했습니다: ' + (err?.message ?? String(err)))
      } finally {
        reading.value = false
      }
    }
    try {
      reader.readAsArrayBuffer(file)
    } catch (err) {
      reading.value = false
      onError('파일을 읽지 못했습니다. 파일이 열려 있거나 접근 권한이 없을 수 있습니다.')
    }
    return true
  }

  // 드롭존과 파일 입력의 처리기. 읽는 중 거부는 모두 readFile 안에서 한다.
  const dragging = ref(false)

  function onDragOver(e) {
    e.preventDefault()
    dragging.value = true
  }

  function onDragLeave() {
    dragging.value = false
  }

  function onDrop(e) {
    e.preventDefault()
    dragging.value = false
    const file = e.dataTransfer.files[0]
    if (file) readFile(file)
  }

  function onFileChange(e) {
    const file = e.target.files[0]
    if (file) readFile(file)
    e.target.value = ''
  }

  return {reading, readFile, dragging, onDragOver, onDragLeave, onDrop, onFileChange}
}
