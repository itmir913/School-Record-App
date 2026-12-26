/**
 * 가져오기 미리보기 항목 분류.
 *
 * 미리보기의 개수 표시, 기본 체크, 실제로 넣을지가 모두 이 규칙 하나를 쓴다. 따로 두면
 * 화면에 "변경 N건"이라고 보인 것과 실제로 들어가는 것이 갈린다.
 *
 * 앱의 기존 내용(`existing`)과 파일 내용(`next`)만 비교한다. 백엔드 미리보기는 "기록 없음"과
 * "빈 기록 있음"을 구분해 주지 않지만, 빈 칸에 빈 값을 넣으면 어느 쪽이든 결과가 같다.
 */
export type PreviewKind =
  | 'newEmpty'   // 빈 칸 → 빈 칸: 빈 기록으로 넣는다(나이스 파일에서만 온다)
  | 'new'        // 빈 칸 → 내용: 넣는다
  | 'same'       // 내용 → 같은 내용: 넣지 않는다
  | 'changed'    // 내용 → 다른 내용·빈 칸: 사용자가 고른다(기본 체크)

export function classifyPreviewItem(existing: string, next: string): PreviewKind {
  if (existing === '') return next === '' ? 'newEmpty' : 'new'
  return existing === next ? 'same' : 'changed'
}

/** 고르지 않아도 넣는 항목인가. */
export function isAlwaysIncluded(kind: PreviewKind): boolean {
  return kind === 'new' || kind === 'newEmpty'
}

/** 파일이 가져오기 규칙에 걸렸을 때(충돌·이름 불일치 등)의 문구. 사용자가 파일을 고쳐야 한다. */
export function rejectedMessage(message: string): string {
  return `가져올 수 없습니다: ${message}`
}

/**
 * 미리보기 단계의 오류 문구. Rust 미리보기는 `{kind: 'rejected' | 'failed', message}`로 실패를 돌려준다.
 * 판정 거부는 `rejectedMessage`로, 그 밖(DB 읽기 실패, 예상하지 못한 오류)은 로드 실패로 보인다.
 */
export function describePreviewError(e: unknown): string {
  if (e && typeof e === 'object' && 'kind' in e && 'message' in e) {
    const {kind, message} = e as {kind: unknown; message: unknown}
    if (kind === 'rejected') return rejectedMessage(String(message))
    return `미리보기 로드 실패: ${String(message)}`
  }
  return `미리보기 로드 실패: ${e instanceof Error ? e.message : String(e)}`
}
