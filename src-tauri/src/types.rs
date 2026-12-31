use serde::{Deserialize, Serialize};

// ── Area / Activity 관련 ──────────────────────────────────────

#[derive(Serialize, Clone)]
pub struct ActivityItem {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Clone)]
pub struct AreaItem {
    pub id: i64,
    pub name: String,
    pub byte_limit: i64,
    pub activities: Vec<ActivityItem>,
}

#[derive(Serialize, Clone, Debug)]
pub struct AreaRef {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Clone)]
pub struct ActivityDetail {
    pub id: i64,
    pub name: String,
    pub areas: Vec<AreaRef>,
    pub record_count: i64,
}

// ── Student 관련 ─────────────────────────────────────────────

#[derive(Serialize, Clone)]
pub struct StudentItem {
    pub id: i64,
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub name: String,
}

#[derive(Deserialize)]
pub struct StudentInput {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub name: String,
}

#[derive(Serialize)]
pub struct BulkUpsertResult {
    pub inserted: i64,
    pub updated: i64,
    /// 이미 있는 학번이고 이름도 같아 건드리지 않은 수.
    pub unchanged: i64,
}

// ── 치환 규칙 관련 ───────────────────────────────────────────

#[derive(Serialize, Clone, Debug)]
pub struct ReplaceRule {
    pub id: i64,
    pub old_text: String,
    pub new_text: String,
    pub is_regex: bool,
    pub enabled: bool,
    pub priority: i64,
    pub created_at: String,
    pub updated_at: String,
    pub conflicts: Vec<i64>,
}

#[derive(Serialize)]
pub struct ReplacePreviewItem {
    pub activity_id: i64,
    pub student_id: i64,
    pub activity_name: String,
    pub student_name: String,
    pub original: String,
    pub result: String,
}

#[derive(Serialize)]
pub struct ReplaceApplyResult {
    pub changed_count: i64,
    pub total_count: i64,
}

// ── 기록 그리드 / 히스토리 관련 ─────────────────────────────

#[derive(Serialize, Clone)]
pub struct RecordCell {
    pub activity_id: i64,
    pub student_id: i64,
    pub content: String,
}

/// 한 영역의 열 너비 단계. 활동 키는 JSON에서 문자열이 된다.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ColumnWidths {
    pub preview: i64,
    pub activities: std::collections::BTreeMap<i64, i64>,
}

#[derive(Deserialize, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum ColumnWidthTarget {
    Preview,
    Activity { id: i64 },
}

#[derive(Serialize, Clone)]
pub struct AreaGridData {
    pub column_widths: ColumnWidths,
    pub activities: Vec<ActivityItem>,
    pub students: Vec<StudentItem>,
    pub records: Vec<RecordCell>,
}

#[derive(Serialize)]
pub struct HistoryEntry {
    pub id: i64,
    /// 손상돼 풀리지 않으면 None이고 `content_damaged`가 참이다. 안내 문구는 화면이 그린다.
    pub content: Option<String>,
    pub content_damaged: bool,
    pub changed_at: String,
    pub note: Option<String>,
    pub note_damaged: bool,
}

// ── 가져오기 관련 ────────────────────────────────────────────

#[derive(Deserialize)]
pub struct ImportRecordInput {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub name: Option<String>,
    /// 기존 활동 id. 미리보기에서는 0이면 새로 만들 활동이고 `activity_name`이 그 이름이다.
    pub activity_id: i64,
    pub content: String,
    /// 이 기록이 온 파일 행 번호들(안내용)
    pub rows: Vec<i64>,
    pub activity_name: Option<String>,
}

/// 파일의 이름 있는 행 하나. 기록이 되지 않는 행의 이름도 새 학생 이름 판정에 쓴다.
#[derive(Deserialize)]
pub struct ImportStudentName {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub name: String,
    pub row: i64,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ImportExcludeReason {
    NewStudentNameEmpty,
}

/// 미리보기가 제외한 학생. 제외는 학생 단위이며 `rows`는 그 학생의 기록 행 번호를 모두 모은 것이다.
#[derive(Serialize, Debug)]
pub struct ImportExcludedStudent {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub rows: Vec<i64>,
    pub reason: ImportExcludeReason,
}

#[derive(Serialize, Debug)]
pub struct BulkImportResult {
    pub students_created: i64,
    pub students_updated: i64,
    pub records_saved: i64,
}

#[derive(Serialize, Debug)]
pub struct PreviewImportItem {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub student_name: String,
    pub activity_id: i64,
    pub activity_name: String,
    pub new_content: String,
    pub existing_content: String,
    /// 보낸 기록의 위치. 프론트가 자기 쪽 key를 이 항목에 붙이는 데 쓴다.
    pub input_index: usize,
}

#[derive(Serialize, Debug)]
pub struct PreviewImportResult {
    pub items: Vec<PreviewImportItem>,
    pub excluded: Vec<ImportExcludedStudent>,
}

// ── 활동 기록 명단 관련 ──────────────────────────────────────

#[derive(Serialize, Clone)]
pub struct ActivityRecordItem {
    pub student_id: i64,
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub student_name: String,
    pub content: String,
}

// ── 학생 전체 기록 미리보기 (#78) ────────────────────────────

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OverviewActivity {
    pub id: i64,
    pub name: String,
    /// 기록이 없으면 빈 문자열.
    pub content: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct OverviewArea {
    pub id: i64,
    pub name: String,
    pub byte_limit: i64,
    pub activities: Vec<OverviewActivity>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct StudentOverview {
    pub student_id: i64,
    pub areas: Vec<OverviewArea>,
    /// 활동이 이 학생이 속한 어떤 영역에도 들어 있지 않은 기록(내용이 있는 것만).
    pub unassigned: Vec<OverviewActivity>,
}

// ── 스냅샷 관련 ──────────────────────────────────────────────

#[derive(Serialize)]
pub struct SnapshotItem {
    pub id: i64,
    pub memo: Option<String>,
    pub memo_damaged: bool,
    pub created_at: String,
}

// ── 유의어 점검 관련 ─────────────────────────────────────────

#[derive(Serialize)]
pub struct SynonymWordItem {
    pub id: i64,
    pub group_id: i64,
    pub word: String,
}

#[derive(Serialize)]
pub struct SynonymGroupFull {
    pub id: i64,
    pub name: String,
    pub created_at: String,
    pub items: Vec<SynonymWordItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DefaultAreaInput {
    pub name: String,
    pub byte_limit: i64,
    /// 영역과 함께 만들어 연결할 샘플 활동 이름. 없으면 영역만 만든다.
    #[serde(default)]
    pub activity: Option<String>,
}

#[derive(Deserialize)]
pub struct SeedGroupInput {
    pub name: String,
    pub words: Vec<String>,
}

#[derive(Serialize, Debug)]
pub struct InspectRecord {
    pub id: i64,
    pub activity_name: String,
    pub student_name: String,
    pub area_name: String,
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub content: String,
    pub activity_id: i64,
    pub student_id: i64,
    /// 활동이 속하고 학생이 배정된 영역(이름순, `areas` 범위는 고른 것만). 영역마다 그 영역의 기록 화면에서 이 칸을 연다.
    /// 비었으면 기록 화면에 칸이 없다. `area_name`은 이 이름들을 `,`로 이은 값이다.
    pub areas: Vec<AreaRef>,
}

// ── 치환 규칙·유의어 일괄 추가(#76) ─────────────────────────────
// 기존 ReplaceRule(snake_case)·ReplacePreviewItem과
// 이름을 겹치지 않게 RuleImport*/SynonymImport*로 시작한다.

/// 파일 한 행. `row`는 파일 행 번호(머리글 = 1), 나머지는 원문 문자열(매핑 안 한 열은 빈 문자열).
#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleImportRow {
    pub row: i64,
    pub old_text: String,
    pub new_text: String,
    pub is_regex: String,
    pub enabled: String,
    pub priority: String,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SynonymImportRow {
    pub row: i64,
    pub group: String,
    pub word: String,
}

/// `add`·`update`·`same` = 항목(규칙·그룹) 수, `error` = 오류 행 수, `blank` = 모든 칸이 빈 행 수.
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
pub struct ImportSummary {
    pub add: usize,
    pub update: usize,
    pub same: usize,
    pub error: usize,
    pub blank: usize,
}

#[derive(Serialize, Debug)]
pub struct ImportPreview<T> {
    pub items: Vec<T>,
    pub summary: ImportSummary,
}

/// 값은 저장될 값(빈 칸 기본값·유지값·매겨질 우선순위 반영). 해석에 실패한 칸은 None.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct RuleImportItem {
    pub row_label: String,
    pub status: &'static str,
    pub old_text: String,
    pub new_text: String,
    pub is_regex: Option<bool>,
    pub enabled: Option<bool>,
    pub priority: Option<i64>,
    pub changes: Vec<String>,
    pub warnings: Vec<String>,
    pub message: Option<String>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SynonymImportItem {
    pub row_label: String,
    pub status: &'static str,
    pub group: String,
    /// 저장 후 그 그룹의 전체 단어(기존 + 추가)
    pub words: Vec<String>,
    /// 이번에 더해질 단어
    pub added: Vec<String>,
    pub warnings: Vec<String>,
    pub message: Option<String>,
}

/// `skipped` = 그 저장 시점의 오류 행 수.
#[derive(Serialize, Default, Clone, Debug, PartialEq)]
pub struct ImportResult {
    pub added: usize,
    pub updated: usize,
    pub same: usize,
    pub skipped: usize,
    pub blank: usize,
}

// ── 빠른 시작 ────────────────────────────────────────────────
// 입력은 프론트가 판정을 끝낸 최종 계획이다(docs/plans/quick-start.md). Rust는 나이스 양식을 모른다.
// 필드 이름은 다른 입력 타입과 같이 snake_case 그대로 받는다.

/// 학번 하나.
#[derive(Deserialize, Clone, Copy)]
pub struct QuickStartStudentKey {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
}

/// 영역이 쓸 활동. `existing_id`(기존 활동에 연결)와 `new_name`(새로 만듦) 중 정확히 하나.
#[derive(Deserialize)]
pub struct QuickStartActivity {
    pub key: String,
    pub existing_id: Option<i64>,
    pub new_name: Option<String>,
}

#[derive(Deserialize)]
pub struct QuickStartArea {
    pub name: String,
    pub byte_limit: i64,
    pub activity_key: String,
    /// 배정할 학생. 이름 없는 기존 학생도 들어온다(`students`에는 없고 DB에만 있다).
    pub students: Vec<QuickStartStudentKey>,
}

/// 저장할 기록 하나(신규·변경만, 빈 칸은 보내지 않는다).
#[derive(Deserialize)]
pub struct QuickStartRecord {
    pub grade: i64,
    pub class_num: i64,
    pub number: i64,
    pub activity_key: String,
    pub content: String,
    pub rows: Vec<i64>,
}

#[derive(Deserialize)]
pub struct QuickStartInput {
    /// 등록·이름 갱신할 학생(이름 있는 것만). 이름은 파일의 이름으로 덮어쓴다.
    pub students: Vec<StudentInput>,
    pub activities: Vec<QuickStartActivity>,
    pub areas: Vec<QuickStartArea>,
    pub records: Vec<QuickStartRecord>,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct QuickStartResult {
    pub area_ids: Vec<i64>,
    pub activities_created: i64,
    pub students_created: i64,
    pub students_updated: i64,
    /// 배정한 학생 수(여러 영역에 배정돼도 한 명).
    pub students_assigned: i64,
    pub records_saved: i64,
}
