/**
 * 치환 규칙·유의어 일괄 추가(#76)의 파일 열 정의.
 *
 * 내보내기가 쓰는 머리글(`header`)과 가져오기가 알아보는 별칭(`aliases`)을 한곳에 둔다.
 * 따로 두면 내보낸 파일을 다시 넣었을 때 열을 못 알아보는 일이 생긴다. 별칭은 자동 인식과
 * 같은 규칙(소문자, 공백 제거)으로 적는다. 첫 별칭은 `header`를 그 규칙으로 바꾼 것이어야 한다.
 *
 * 값의 해석(TRUE/FALSE — 대소문자 무시, 우선순위 숫자)과 검증은 Rust가 맡는다. 여기서는 열만 짝짓는다.
 */

export interface RuleImportField {
  key: string
  header: string
  aliases: string[]
  required: boolean
}

export interface RuleImportSpec {
  title: string
  intro: string[]
  fields: RuleImportField[]
  /** 내보내기·샘플 파일의 시트 이름과 기본 파일 이름. 샘플 내용은 src/services/ruleExport.ts에 있다
   *  (내보내기와 같은 변환을 지나야 하므로 여기 행으로 적지 않는다). */
  sheetName: string
  exportFileName: string
  sampleFileName: string
  /** 가져오기 단추·결과 문구의 단위 */
  unit: string
}

export const REPLACE_IMPORT_SPEC: RuleImportSpec = {
  title: '치환 규칙 일괄 추가',
  intro: [
    '치환 규칙이 담긴 CSV 또는 엑셀 파일을 업로드해 주세요.',
    "'찾을 텍스트, 바꿀 텍스트' 열은 꼭 있어야 합니다. '정규식 사용, 활성화'는 TRUE·FALSE로 적고, 비워 두면 각각 FALSE·TRUE로 봅니다.",
    '우선순위를 비워 두면 새 규칙은 목록 맨 아래에 파일 순서대로 붙고, 기존 규칙은 지금 순위를 유지합니다.',
  ],
  fields: [
    {key: 'oldText', header: '찾을 텍스트', aliases: ['찾을텍스트', '찾을내용', '찾을말', '찾기', 'old', 'oldtext', 'old_text', 'find'], required: true},
    {key: 'newText', header: '바꿀 텍스트', aliases: ['바꿀텍스트', '바꿀내용', '바꿀말', '바꾸기', 'new', 'newtext', 'new_text', 'replace'], required: true},
    {key: 'isRegex', header: '정규식 사용', aliases: ['정규식사용', '정규식', 'regex', 'isregex', 'is_regex'], required: false},
    {key: 'enabled', header: '활성화', aliases: ['활성화', '사용', '사용여부', 'enabled'], required: false},
    {key: 'priority', header: '우선순위', aliases: ['우선순위', '순위', 'priority'], required: false},
  ],
  sheetName: '치환 규칙',
  exportFileName: '치환규칙.xlsx',
  sampleFileName: '예시_치환_규칙.xlsx',
  unit: '개',
}

export const SYNONYM_IMPORT_SPEC: RuleImportSpec = {
  title: '유의어 일괄 추가',
  intro: [
    '유의어가 담긴 CSV 또는 엑셀 파일을 업로드해 주세요.',
    "'그룹, 단어' 열이 있어야 하며 한 행에 단어 하나를 적습니다. 단어 칸이 빈 행은 그룹만 만듭니다.",
    '이미 있는 그룹에는 새 단어만 더하고 기존 단어는 지우지 않습니다. 단어 삭제는 화면에서 직접 해 주세요.',
  ],
  fields: [
    {key: 'group', header: '그룹', aliases: ['그룹', '그룹명', '그룹이름', 'group', 'groupname'], required: true},
    {key: 'word', header: '단어', aliases: ['단어', '유의어', 'word', 'synonym'], required: true},
  ],
  sheetName: '유의어',
  exportFileName: '유의어.xlsx',
  sampleFileName: '예시_유의어.xlsx',
  unit: '개 그룹',
}
