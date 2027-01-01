# GLOBAL RULES

## ARCHITECTURE
- Component MUST NOT call invoke()
- ALWAYS use Store
- Rust handles ALL DB and core logic

## 무효화 규칙 (#133, `src/freshness-rules.test.js`가 강제)
- 스토어는 Rust를 `src/stores/ipc.js`의 `invoke`로만 부른다. **새 Rust 명령은 `COMMANDS`에 적는다**(`'read'` 또는 CASCADE까지 포함한 바꾸는 영역).
- **새 화면은 KeepAlive에 넣지 않는 것이 기본이다.** 넣은 화면의 `ref`는 `src/views/keepAlive.js`에 분류한다.
- `WizardLayout`·`BaseModal`에는 진행 중을 뜻하는 `:busy`를 넘긴다(저장이 없는 모달만 테스트의 예외 목록).

## PRINCIPLES
- Store = single source of truth
- Frontend = UI + state only
- No duplicated logic

## CONVENTIONS
- Rust commands: snake_case
- MUST handle errors explicitly
- Font size: `text-base` minimum. `text-sm` / `text-xs` only for exceptions (table cell preview, badge, caption) with explicit justification.

## DB SCHEMA RULES (정식 출시 이후 적용)
- **릴리스 기준 버전은 0.2.11이다.** 그보다 이전 버전(0.1.x~0.2.10)으로 만든 파일은 모두 개발용이었고 삭제되어 **실제로 존재하지 않는다.**
- 따라서 감사에서 **0.2.11 이전 스키마와의 호환성은 범위에서 제외**한다. "옛 릴리즈 파일에 테이블·컬럼이 없다"는 류의 발견은 보고하지 말 것.
- **스키마 버전(`SCHEMA_VERSION`)을 올리는 변경은 착수 전에 반드시 사용자에게 확인한다.** 아래 절차는 확인을 받은 뒤에 수행한다.
- 이미 배포된 앱이므로 사용자 PC에 기존 구조의 DB 파일이 존재한다. **`schema.sql`을 변경할 때, 또는 `ENCRYPTED_COLUMNS`(`commands/crypto.rs`)에 컬럼을 추가·제거해 저장된 값의 표현이 바뀔 때 아래를 모두 수행한다.**
  1. `db.rs`의 `SCHEMA_VERSION`을 올린다.
  2. `db.rs`의 `MIGRATIONS`에 이전 버전 → 새 버전 SQL을 추가한다.
  3. 수정한 `schema.sql`을 `src-tauri/src/tests/schema_history/vN.sql`로 복사한다.
  4. `schema_lock_tests.rs`의 `SCHEMA_FINGERPRINTS` / `SCHEMA_BASELINES`에 항목을 추가한다.
  5. `tauri.conf.json`의 앱 버전도 함께 올린다 (릴리즈 노트 모달 표시 조건).
- **`schema_history/vN.sql`과 기존 지문 값은 절대 수정 금지.** 배포된 DB 구조의 기록이다.
- 위를 빠뜨리면 `schema_lock_tests.rs`가 실패한다. 테스트를 맞추려고 지문만 고치는 것은 금지.
- **DDL이 그대로인 버전은 이전 버전과 지문이 같다**(v1·v2가 그렇다). 중복으로 보고 지우지 말 것. 어느 파일이 이미 변환됐는지 구분할 표식이 `user_version`뿐이라 버전을 나눈 것이다.
- 키가 필요한 데이터 변환은 `MIGRATIONS`(SQL)이 아니라 `db::migrate`의 `data_step` 훅으로 간다. 버전 승격과 한 트랜잭션이어야 하기 때문이다. 어느 버전에서 무엇을 암호화하는지는 `ENCRYPTED_COLUMNS`의 `since_version` 하나가 정한다 — 호출부에서 버전별로 분기하지 말 것.
- **컬럼을 추가하는 경로만 구현되어 있다**(`encrypt_columns_introduced_in`). 제거도 버전 bump 사유이긴 하나, 대응하는 복호화 훅이 없어 그냥 빼면 그 컬럼은 암호문인 채 읽기 경로에서 `maybe_decrypt`가 빠지고 `decrypt_all_data` 대상에서도 사라진다 — 값을 되찾을 방법이 없어진다. 빼야 한다면 훅부터 만들 것.

## DESIGN DECISIONS (의도된 설계, 버그 아님)
- `restore_snapshot_impl`은 복원 전 현재 상태를 `ActivityRecordHistory`에 저장하지 않는다. 복원은 명시적 사용자 액션이므로, 히스토리 자동 저장 없이 스냅샷 시점으로 덮어쓰는 것이 의도된 동작이다.
- `upsert_record_impl`은 셀 편집 시 히스토리를 생성하지 않는다. 과도한 히스토리 누적 방지를 위한 설계다. 히스토리는 치환 적용(`apply_replace_impl`)과 수동 스냅샷 생성 시에만 기록된다.
- `ExportSection`의 `normalizeForJoin`(`services/recordText.ts`, 줄바꿈·이중 공백 정리)은 치환 규칙과 무관하게 항상 적용된다. 기본 치환 규칙에 같은 정규식이 있지만, 사용자가 그 규칙을 꺼도 내보내기는 정리해야 하므로 의도적으로 독립된 로직이다. 치환 엔진과 묶지 말 것.
- `backup_project`는 파일을 열 때마다 백업본을 만든다. 앱이 백업 파일을 스캔하거나 자동 삭제하지 않는 것도 의도된 동작이다. 파일명만으로는 그 파일이 이 앱이 만든 것인지 사용자가 보관 중인 것인지 구분할 수 없기 때문이다.
- **`restore_snapshot_impl`은 스냅샷 시점 이후에 만들어진 기록을 빈 값으로 되돌린다.** `COALESCE(..., '')`의 `''`가 "그 시점에 이 기록은 비어 있었다"는 뜻이다. 셀 편집은 히스토리를 남기지 않으므로(위 항목) 스냅샷 이후에 입력한 내용은 되찾을 수 없지만, **그것이 스냅샷의 정의다** — 남겨 두면 복원 결과가 그 시점의 상태가 아니게 된다. 감사에서 "데이터 손실"로 반복 보고되는 지점이니 고치지 말 것.
- **`save_snapshot_internal`은 내용이 같으면 새 히스토리 행을 만들지 않고, 가장 최근 행의 `note`를 이번 작업 이름으로 갱신한다.** 같은 내용의 행이 쌓이는 것을 막기 위한 설계다. `note`는 사용자가 쓴 메모이든 앱이 붙인 라벨(`"치환 적용 전"` 등)이든 **"이 상태가 마지막으로 어떤 작업 직전에 보존됐는가"**를 가리키므로, 최신 작업 이름으로 덮어쓰는 것이 맞다. 사용자가 직접 쓴 메모가 덮이는 경우가 있다는 보고가 반복되지만 의도된 동작이다. 직접 편집한 메모도 보호하지 않는다(#62에서 확정).
- **기록 화면의 영역 선택은 제목 표시줄에 둔다(기록 화면에서만, 테마 단추 왼쪽).** 폭 상한은 `clamp(220px,28vw,420px)`이고, 폭이 모자라면 **이름의 가운데를 줄인다**(앞…끝, `splitMiddle`). 이름의 구조(괄호·구분자)는 보지 않는다 — 사용자가 영역 이름을 어떻게 짓는지 앱은 알 수 없다. 펼친 네이티브 목록과 `title`에는 전체 이름이 나온다. 사유: 이름이 길면 도구줄이 두 줄로 접히던 문제를 없애면서, 끝만 자를 때 사라지던 뒷부분도 남기기 위해서다(소유자 결정). 선택값·전환·되돌리기는 `areaStore.selectArea`가 맡는다. 끝을 자르는 단순 `truncate`로 되돌리지 말 것.
- **유의어 일치 판정은 프론트엔드(`src/services/synonymService.ts`)에 둔다.** 유의어 점검과 기록 화면의 실시간 탐지(#60)가 **같은 함수**를 써야 결과가 같다(소유자 결정). 이미 화면에 있는 글과 그룹으로 위치를 찾는 표시용 계산이라 DB를 읽거나 바꾸지 않고, Rust로 보내면 셀 저장마다 IPC가 생겨 배지가 비동기·순서 뒤바뀜 문제를 안게 된다(2026-12-08 감사 결정). "비즈니스 로직이 프론트엔드에 있다"로 다시 보고하지 말 것. 옮긴다면 점검과 실시간 탐지를 **함께** 옮긴다.
- **마이그레이션이 끝난 뒤의 단계는 무엇이든 열기를 막지 않는다.** 백업(`backupProject`)만이 아니라 버전 기록(`checkAndUpdateVersion`), 정리 상태 조회(`refreshEncryptionStatus`)도 마찬가지다. 파일이 이미 새 형식이라 **이전 버전으로도 열 수 없으므로**, 여기서 막으면 사용자가 파일에 갇힌다. 암호화 파일이면 그 오류가 비밀번호 모달에 떠 "비밀번호가 틀렸다"로 오해된다. 실패는 `openWarnings`에 담아 작업 화면 배너로 알린다. **`showReleaseNotesOrNavigate`에 단계를 추가할 때는 try/catch로 감쌌는지 반드시 확인할 것.**
- **백업은 마이그레이션 뒤에 한다.** `backup_project_impl`이 `ensure_migrated`로 그 순서를 강제하고, 프론트엔드도 `migrateSchema()` → `backupProject()` 순서로 부른다. 변환 전에 뜨면 메모 암호화로 넘어가는 그 한 번의 열기에서 **평문 메모가 담긴 사본**이 만들어지고, 본 DB만 암호화된 채 비밀번호 없이 읽히는 파일이 그 옆에 영구히 남는다. 마이그레이션이 실패하면 그 열기에는 백업을 만들지 않는다(열기 흐름이 거기서 멈춘다). 반대로 **백업 실패는 열기를 막지 않는다** — 마이그레이션이 이미 끝났으면 파일은 정상이고, 거기서 막으면 사본을 못 뜨는 사용자는 파일이 이미 새 형식이라 이전 버전으로도 열 수 없게 되어 갇힌다. 실패는 작업 화면 배너로 알린다.
- **같은 파일은 한 창에서만 연다 — SQLite 독점 잠금(2026-12-27 소유자 결정, 설계 `docs/plans/same-file-lock.md`).**
  두 창이 같은 암호화 파일에 쓰면 한쪽의 비밀번호 변경 뒤 다른 쪽이 옛 키로 저장해 복호화할 수 없는 행이 생겼다(감사 재현).
  `db::open_existing`·`create_new`가 `locking_mode = EXCLUSIVE`로 잠그고, 두 번째 창은 `OpenError::InUse`로 거부된다.
  서로 다른 파일을 창 두 개로 쓰는 것은 그대로 된다.
  - **`journal_size_limit = 0`을 빼지 말 것.** 독점 모드는 커밋해도 `-journal`을 지우지 않고 머리글만 덮어, 암호화 전 평문·옛 키의
    암호문 페이지가 그 파일에 남았다(실측). 이 설정이 커밋마다 0바이트로 자른다. `lock_tests.rs`가 고정한다.
  - **`-journal` 파일은 지우지 말 것.** 열려 있는 동안 보이고(커밋 사이엔 0바이트), 쓰기 도중 끊겼다면 되돌리기에 필요하다.
    **macOS는 다르다** — 쓰기가 끝날 때마다 SQLite가 지운다(앱 코드가 파일을 지우지 않는다).
  - **macOS는 쓰기 뒤에 저널을 놓는다(`db::release_journal`, `docs/plans/mac-onedrive-journal.md`).** OneDrive 폴더에서
    쥐고 있던 `-journal`이 새 파일로 바뀌어 저장이 `disk I/O error`가 됐다. `DbState`의 guard와 `with_transaction`이 부른다.
    **한 명령 안에서 트랜잭션 없이 두 번 이상 쓰면 그 사이에 `release_journal`을 부를 것.** "먼저 읽기"를 빼지 말 것 —
    취소한 변경이 DB에 남는다. 열린 DB를 같은 프로세스에서 파일로 열고 닫지 말 것(POSIX 잠금이 풀린다).
  - **잠금은 검사를 통과한 파일에만 잡는다.** 0바이트 파일에 빈 독점 트랜잭션을 걸면 4096바이트가 된다.
  - 읽기 전용 파일은 잠금을 쥐지 못해 두 창 모두 열린다. 쓰기가 안 되니 무해하다. 막는 쪽으로 "고치지" 말 것.
  - 0.4.2 이하 창과 섞어 쓰면 옛 창은 잠금을 잡지 않는다(옛 창이 먼저 열고 새 창이 비밀번호를 바꾸는 순서는 여전히 위험). 자동 업데이트로 좁힌다.
- **Rust 쪽 닫기 명령 `close_project`가 있다**(2026-12-26의 "두지 않는다"를 2026-12-27에 뒤집음). 잠금 때문에 남은 연결이
  다른 창을 막는 형태로 사용자에게 보이게 됐기 때문이다.
  - **열기·만들기도 먼저 닫고 연다**(`close_current`). 새 연결을 연 뒤 바꿔 끼우면 같은 파일을 다시 열 때 자기 자신에게 막힌다.
    그 결과 실패한 열기·만들기는 이전 파일을 닫은 채 끝난다. 이 때문에 `project_tests.rs`의 키 지우기 실패 테스트와
    `no_overwrite_tests.rs`의 새 파일 만들기 실패 테스트를 **설계 변경으로 뒤집었다**(테스트 맞추기가 아니다).
    `close_current`가 오류를 하나라도 내면 새 연결을 열지 않는다(#101: 옛 키를 단 새 파일 금지).
  - 키·salt·캐시는 mutex가 오염돼도 지우고 오염 표시를 푼다. **`DbState` 오염은 복구하지 않는다**(연결 자체라 믿을 수 없다).
    재시작까지 닫기·열기가 실패하고 문구가 재시작을 안내한다. `Connection::close()` 실패 분기는 테스트로 고정할 수 없다.
  - 시작 화면(`/`)의 `beforeEnter`가 **조건 없이** 닫는다. `isOpen`을 조건으로 삼으면 새로 고침(F5)을 놓친다. 이 가드와
    기록 화면의 떠나기 훅은 오류를 던지지 않는다(그래서 afterEach가 `replace` 결과를 잡지 않는다).
  - 작업 화면은 `projectStore.ready`(열기 흐름 완료)만 본다. 전역 `afterEach`(`router/routes.js`)가 닫힌 파일의 작업 화면에서
    내보내고, 떠나기가 취소돼 남으면 기록 화면의 입력 막기(`leaving`)를 푼다. 왼쪽 메뉴의 ✕는 `router.replace('/')`만 한다.
- **데이터 키 조회는 salt를 확인한다**(`resolve_data_key_unchecked`, 모든 경로의 단일 관문). 메모리의 키를 만든 salt가 파일의
  지금 salt와 다르면 키를 내주지 않는다. 잠금이 동작하지 않는 저장소에서의 옛 키 저장을 **좁힌다**(확인이 쓰기 트랜잭션 밖이라
  막지는 못한다). 호출부에서 따로 확인하지 말 것. 상태 조회(`get_encryption_status_impl`)는 표시용이라 비교하지 않는다.
- **영역 일괄 배정(`AreaStudentModal`의 엑셀 넣기)은 열을 자동으로 못 찾으면 열 지정 화면 없이 오류로 끝낸다.**
  명단 해석 규칙은 모든 가져오기 화면이 하나(`src/services/roster.ts`)를 쓰지만, 이 경로는 파일을 넣으면 바로 처리하는
  간이 경로라 수동 열 지정을 두지 않는다(2026-12-26 소유자 결정, 나중에 바꿀 수 있음). 오류에는 빠진 열 이름이 나온다.
  감사에서 "이 화면만 열 지정이 없다"로 다시 보고하지 말 것.
- **빠른 시작(`quick_start`)은 학생 이름을 파일의 이름으로 덮어쓰고, 기록은 빈 칸을 건너뛴다.** 가져오기 탭(`judge_import`:
  저장된 이름이 있으면 파일 이름을 쓰지 않음, 나이스 파일의 빈 칸도 넣음)과 **의도적으로 다르다**(2026-12-27 소유자 결정).
  학기 초 나이스 파일은 전부 빈 칸인 경우가 많아, 빈 칸을 넣으면 이미 적어 둔 기록이 지워진다. 파일 하나 = 영역 하나 + 활동 하나이고,
  판정은 `services/quickStart.ts`가 기존 공용 해석 함수를 조합해 하며, 저장은 기존 함수(`upsert_students_in_tx`·`create_area_impl`·
  `create_activity_impl`·`bulk_import_records_impl`)를 한 트랜잭션 안에서 차례로 부른다. 그 안에서 트랜잭션을 여는 함수를 부르지 말 것(아래 "트랜잭션은 타입으로 막는다").
- **트랜잭션은 타입으로 막는다(중첩 금지).** `with_transaction`은 BEGIN 하나라 중첩되지 않는다. 그래서 트랜잭션을 **여는**
  함수는 `&mut Connection`을 받고, 트랜잭션 **안에서 도는** 함수는 `&Connection`을 받는다 — 클로저에는 `&Connection`만 넘어가므로
  안에서 여는 함수를 부르는 코드는 컴파일되지 않는다(db.rs의 compile_fail 문서 테스트가 고정). 타입을 우회하는 길
  (`unchecked_transaction()`, `BEGIN`·`SAVEPOINT` 등 SQL 직접 실행)은 `tests/transaction_bypass_tests.rs`가 막는다(`syn`으로 구문 트리를 읽는다).
  새 함수가 트랜잭션을 열어야 하면 `with_transaction`을 쓰고 `&mut Connection`을 받는다. `&mut`를 피하려고 우회하지 말 것.

- **체크리스트 미리보기·내보내기 단계에서 돌아올 때 기록을 다시 읽지 못하면, 문구 없이 1단계로만 돌아간다**(`ChecklistSection.vue` `onActivated`, 2026-12-27 소유자 결정).
  단계를 되돌리는 것으로 옛 데이터로 내보내는 길이 막히고, 다음 단추를 다시 누르면 그 실패는 1단계에 뜬다. "조용한 실패"로 다시 보고하지 말 것.
  영역 목록 읽기 실패는 문구를 띄운다.

- **검증 뒤에 바탕 데이터가 바뀌면 점검·유사도 결과는 비우고 실행 직전 단계로 돌린다**(고른 범위·기준은 남긴다, 2026-12-28 소유자 결정).
  "낡음" 띠나 내보내기 차단을 더하지 말 것. 유사도 → 기록에서 열기 → 고치기 → 복귀 때 결과가 사라지는 것은 알고 고른 것이다.
- **학번이 같고 이름이 다른 학생은 따로 알리지 않는다**(2026-12-28 소유자 결정). 거의 없는 경우(외국인 학생 등)라 지금 동작이 가장 단순하다.
  감사에서 "경고 없이 저장된 학생에게 들어간다/이름을 덮는다"로 다시 보고하지 말 것.
- **기본 치환 규칙·유의어 "갱신"은 사용자가 지우거나 고친 기본 항목을 되살린다.** 의도된 동작이다(2026-12-28 소유자 결정).
- **유사도에서 대표와의 점수가 낮은 기록이 보이는 것은 의도다**(#133 F1, 2026-12-28 소유자 결정). 거르기는 그 기록의 모든 상대 중
  최고값(`best_pct`·`best_run`)으로 하고, "기준 미달" 표시나 상대 이름은 붙이지 않는다 — 함께 묶인 것이 군집이다.

## 감사 보류 항목
감사에서 나왔지만 지금은 고치지 않기로 한 항목은 `docs/audit/deferred.md`에 있다. 감사 전에 읽고, 거기 있는 것은 다시 보고하지 말 것.
새로 나왔는데 고치지 않은 항목도 반드시 그 문서에 올린다(이 파일에 적지 않는다).

## PROHIBITED
- Silent failures
- Business logic in frontend

## 문서에 낡는 숫자를 적지 않는다
주석·README·매뉴얼·설계 문서에 **세면 바뀌는 수**를 적지 말 것. 테스트 개수,
파일 개수, 줄 수, 단어 수, 커맨드 개수 따위는 다음 커밋에 바로 틀린 값이 되고,
아무도 고치지 않아 결국 문서 전체의 신뢰를 깎는다.

- ❌ `// 엣지 케이스 (32개)` → ✅ `// 엣지 케이스`
- ❌ `테스트 161개 전부 통과` → ✅ `전체 통과` (수는 `cargo test`가 알려준다)
- ❌ `유의어 345개 제공` → ✅ `경쟁 앱 수준 이상` 또는 수를 아예 언급하지 않기

**예외 — 적어도 되는 수:**
- 날짜가 붙은 **이력**. "2026-08-29 기준 통과", 세션 로그(`.claude/SESSIONS.md`),
  "그 세션에 테스트 3개 추가" 같은 과거 사실은 낡지 않는다.
- **고정 상수**: PBKDF2 반복 600,000, nonce 12바이트, `SCHEMA_VERSION`, 스키마 지문.
- **UI 목업 속 예시 숫자**(매뉴얼의 가짜 화면 등) — 실제 값에 대한 주장이 아니다.

판단 기준은 하나다: **"코드가 바뀌면 이 문장이 틀려지는가?"** 그렇다면 수를 빼고
확인 방법을 대신 적는다.

## 실행 가능한 명령은 넷뿐이다 — `dev` / `build` / `ci` / `release`
로컬·IntelliJ 실행 구성(`.idea/runConfigurations/`)은 **이 네 이름만** 부른다.
GitHub Actions의 관문(`gate.yml`)만은 `ci`가 잇는 조각(`test:rust`, `test:ts`)을 잡으로 나눠 부른다 —
나눈 것은 실행뿐이고 검사의 정의는 `ci` 하나다(2026-10-22, 784d540). 조각을 더하거나 빼면 `ci`와
`gate.yml`을 함께 고친다. `package.json`의 나머지는 이 넷이 부르는 내부 단계다.
**자동 CI(push·PR)는 macOS를 돌리지 않는다**(2027-01-01 소유자 결정, 호스티드 맥 러너 대기 실패). **머지 전에 맥에서
`npm run ci`를 돌린다.** GitHub의 맥 러너가 필요하면 `gh workflow run ci.yml --ref <브랜치> -f macos=true`.
릴리스 경로(`publish.yml` → `build.yml` → `gate.yml`)는 맥까지 그대로 검사한다.

```
dev        tauri dev            ← 진입점
build      node scripts/build.mjs   ← 진입점(tauri build + 업데이터 서명 키 `--key`)
ci         npm run test:rust && npm run test:ts   ← 진입점(검증)
release    node scripts/release.mjs ← 진입점(로컬 Windows 굽기 + gh 릴리스 업로드)
vite:dev   vite                 ← tauri.conf.json의 beforeDevCommand가 부른다
vite:build vite build           ← tauri.conf.json의 beforeBuildCommand가 부른다
test:rust  cargo test --manifest-path src-tauri/Cargo.toml && cargo check … --features webdriver
test:ts    vitest run
```

- **진입점을 늘리지 말 것.** 늘 때마다 "어디까지 돌려야 검증인지"가 갈린다. `release`는
  소유자 결정으로 넷째가 됐다(2026-12-09, #80) — 업데이터 서명이 든 시험판을 로컬에서
  올리는 길이 필요했다. 검증 진입점은 여전히 `ci` 하나다.
- **어느 한 곳에 개별 명령을 직접 적지 말 것.** 워크플로우에 `cargo test`를 따로 적거나
  IntelliJ 구성에 다른 스크립트를 넣으면 로컬과 CI가 갈라진다. 검사를 더하거나 빼려면
  `ci` 스크립트만 고친다.
- **`dev`/`build`는 `tauri`를 부르고(`build`는 `scripts/build.mjs`를 거쳐), tauri는 다시 `vite:*`를 부른다.** `tauri.conf.json`의
  `beforeDevCommand`/`beforeBuildCommand`가 진입점 이름(`npm run dev`/`npm run build`)을
  가리키면 **무한 재귀**가 된다. 이름을 바꿀 때 반드시 같이 확인할 것.
- **Windows·macOS 설치 파일은 업데이터 서명 키가 있어야 구워진다**(`tauri.windows.conf.json`·
  `tauri.macos.conf.json`의 `createUpdaterArtifacts`, 같은 키). macOS는 애플 공증 없이 임시 서명(`-`)한다. 로컬은 `npm run build -- --key <개인키 파일>`, 워크플로는 시크릿
  `TAURI_SIGNING_PRIVATE_KEY`를 환경변수로 넣는다. `--no-bundle`(포터블)은 키가 필요 없다.
- 빌드 옵션은 `npm run build -- <옵션>`으로 넘긴다. 플랫폼별 스크립트를 따로 만들지 말 것
  (배포 워크플로우가 이 방식을 쓴다).
- `.idea/`는 `.gitignore`에 있지만 실행 구성은 **추적 대상이다**. 새로 추가하려면
  `git add -f`가 필요하다.

## 실제 앱 실측 (맥)
화면을 실제 앱(WKWebView + 실제 Rust)에서 재야 하면 `scripts/webdriver.mjs`를 쓴다. 방법과 주의는
`docs/plans/webdriver-measure.md`. 사용자의 파일은 열지 않는다. `webdriver` 기능을 `default`에 넣지 말 것.

## 셸 힙독 금지
- **Bash 도구에서 셸 힙독(`<<EOF`, `<<'EOF'` 등)을 쓰지 않는다.** 힙독은 백슬래시를 조용히
  먹어 `\b`가 제어문자, `\n`이 진짜 줄바꿈이 된다 — 정규식·이스케이프가 든 파일이 문법 오류
  없이 망가진 채 초록불이 될 수 있다.
- 파일은 Write/Edit 도구로 쓴다. 여러 줄을 셸로 넘겨야 하면 파일로 쓰고 경로를 넘긴다
  (`git commit -F <파일>`처럼). 히어스트링(`<<<`)은 허용한다.
- 규칙만으로는 지켜지지 않아 `.claude/hooks/no-heredoc.mjs`(PreToolUse 훅, `.claude/settings.json`)가
  도구 단계에서 막는다. `.claude/`는 `.gitignore`에 있지만 **이 두 파일은 추적 대상이다**
  (새로 추가하려면 `git add -f`).

## GIT / COMMIT RULES
- **GPG 서명 필수**: 모든 커밋에 `-S` 플래그 사용. `git commit -S -m "..."`
- **Co-Authored-By / Co-Worked 문구 삽입 금지**: 커밋 메시지에 Claude 관련 문구 일절 포함하지 않는다.
- 커밋 메시지: 한국어 또는 영어, 간결하게 작성.

### PR 머지는 로컬에서 (웹 UI 머지 금지)
GitHub 웹 UI나 `gh pr merge`로 머지하면 **GitHub이 자기 키(web-flow)로 서명**한다.
로컬에 그 공개키가 없으면 `git log --format=%G?`에서 `E`(검증 불가)로 뜨고,
"모든 커밋에 서명" 규칙이 히스토리상 깨진다. 그래서 **로컬에서 머지하고 직접 서명한다.**

```
git fetch origin
git checkout master && git pull --ff-only
git merge --no-ff origin/<PR 브랜치> -m "Merge pull request #N from <브랜치>"
git log --format="%h %G? %s" -1     # G인지 확인
git push origin master
```
- `commit.gpgsign = true`가 설정돼 있어 `git merge`도 자동으로 서명한다(확인 완료).
  명시하고 싶으면 `git merge -S`.
- `--no-ff`로 머지 커밋을 남긴다. PR head가 조상이 되므로 GitHub이 PR을 자동으로
  Merged 처리한다. 별도로 닫지 않아도 된다.
- **`merge.verifySignatures`는 켜지 말 것.** dependabot 커밋은 GitHub 키로 서명돼
  있는데 로컬에 그 공개키가 없으면 켜는 순간 머지가 전부 거부된다.

### GitHub 서명 검증용 공개키 (import 완료)
GitHub이 서명한 커밋이 `%G?`에서 `E`(검증 불가)로 뜨지 않게 하려면 공개키가 필요하다.
```
curl -fsSL https://github.com/web-flow.gpg -o web-flow.gpg
"C:/Program Files/GnuPG/bin/gpg.exe" --import web-flow.gpg
```
- **반드시 `gpg.program`이 가리키는 GnuPG에 넣어야 한다.** Git Bash의 `/usr/bin/gpg`는
  키링이 따로라 거기 넣으면 git이 못 찾는다(실제로 한 번 헛짚었다).
- 파일에 키가 둘 들어 있다. `4AEE18F83AFDEB23`은 **2024-01-16 만료된 구 키**이고,
  현재 서명에 쓰이는 것은 `B5690EEEBB952194`다.
- import 후에도 `%G?`는 `U`(유효하나 신뢰도 미지정)다. `G`로 만들려면 해당 키에
  ownertrust를 부여해야 하는데, 이는 "이 키가 GitHub의 것"이라는 신뢰 선언이므로
  선택 사항이다. 검증 자체는 `U`로도 이미 되고 있다.