/**
 * 학생 일괄 가져오기 결과(`bulk_upsert_students`의 반환값)를 한 줄 문구로 만든다.
 *
 * 학생 일괄 추가 모달과 학생 배정 모달이 같은 명령을 부르므로 문구를 한 곳에 둔다.
 * 0인 항목은 빼고 `·`로 잇는다. 셈은 Rust가 끝냈고 여기서는 표시만 한다.
 */
export function describeBulkResult(result) {
  const {inserted = 0, updated = 0, unchanged = 0} = result ?? {}
  const parts = []
  if (inserted > 0) parts.push(`${inserted}명 추가`)
  if (updated > 0) parts.push(`${updated}명 이름 변경`)
  if (unchanged > 0) parts.push(`${unchanged}명 변경 없음`)
  return parts.join(' · ')
}
