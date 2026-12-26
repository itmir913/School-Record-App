//! 글자 규칙 두 가지: 공백뿐인 기록 판정과 영역·활동 이름의 정렬 순서.
//!
//! 화면마다 따로 판정하거나 따로 정렬하면 같은 기록·같은 영역이 화면마다 다르게 보인다.
//! 판정과 순서를 여기 하나에 두고, 목록을 돌려주는 조회가 모두 이것을 쓴다.

use std::cmp::Ordering;

// ── 공백뿐인 기록 ─────────────────────────────────────────────

/// 공백뿐인 글인가(빈 글 포함). 공백뿐인 기록은 빈 기록이다.
///
/// 프론트엔드 `recordText.ts`의 `isBlankText`(`\s` + U+0085)와 같은 집합이다.
/// Rust의 `is_whitespace()`에는 U+FEFF(BOM)가 없고 JS의 `\s`에는 있어 그것을 더한다.
pub fn is_blank(s: &str) -> bool {
    s.chars().all(|c| c.is_whitespace() || c == '\u{FEFF}')
}

/// 공백뿐인 글은 `""`로, 아니면 그대로. 기록을 저장하기 전에 부른다.
///
/// 암호화 파일에서는 공백뿐인 기록도 암호문이 되어 SQL의 `content != ''`로 거를 수 없다.
/// 저장할 때 `""`로 바꿔 두면 `maybe_encrypt`가 빈 글을 건너뛰어 평문·암호화 파일이 같아진다.
pub fn blank_to_empty(s: &str) -> &str {
    if is_blank(s) {
        ""
    } else {
        s
    }
}

// ── 이름 순서 ────────────────────────────────────────────────

/// 비교 키의 토큰. 변형 순서가 곧 종류의 순서다:
/// 공백·기호 < 숫자 < 한글 < 로마자 < 그 밖(한자, `é`, 전각 숫자 등).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Token {
    Symbol(char),
    /// (앞의 0을 뗀 길이, 그 숫자열). 정수로 바꾸지 않으므로 아무리 길어도 넘치지 않는다.
    Number(usize, String),
    Hangul(char),
    /// 소문자로 바꾼 ASCII 영문자
    Latin(char),
    Other(char),
}

/// 이름의 정렬 키. `(토큰 목록, 대소문자, 원문, id)`의 사전식 비교라 전순서다.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct NameKey {
    tokens: Vec<Token>,
    /// 글자마다 대문자인가. 소문자가 먼저다(`false < true`).
    upper: Vec<bool>,
    raw: String,
    id: i64,
}

const S_BASE: u32 = 0xAC00;
const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const L_COUNT: u32 = 19;
const V_COUNT: u32 = 21;
const T_COUNT: u32 = 28;
const N_COUNT: u32 = V_COUNT * T_COUNT;
const S_COUNT: u32 = L_COUNT * N_COUNT;

/// 분해형(NFD) 한글 자모를 완성형으로 합친다(유니코드 표준의 한글 조합 산식).
/// 한글이 아닌 글자는 그대로 둔다. 새 의존성 없이 한글 조합만 한다.
fn compose_hangul(s: &str) -> Vec<char> {
    let mut out: Vec<char> = Vec::with_capacity(s.len());
    for c in s.chars() {
        let cp = c as u32;
        if let Some(&last) = out.last() {
            let lp = last as u32;
            // 초성 + 중성 → LV
            if (L_BASE..L_BASE + L_COUNT).contains(&lp) && (V_BASE..V_BASE + V_COUNT).contains(&cp) {
                let lv = S_BASE + ((lp - L_BASE) * V_COUNT + (cp - V_BASE)) * T_COUNT;
                *out.last_mut().expect("방금 본 글자") = char::from_u32(lv).expect("완성형 범위");
                continue;
            }
            // LV + 종성 → LVT
            if (S_BASE..S_BASE + S_COUNT).contains(&lp)
                && (lp - S_BASE) % T_COUNT == 0
                && (T_BASE + 1..T_BASE + T_COUNT).contains(&cp)
            {
                *out.last_mut().expect("방금 본 글자") =
                    char::from_u32(lp + (cp - T_BASE)).expect("완성형 범위");
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// 가운뎃점 변형을 U+00B7로. U+318D(ㆍ)는 한글 자모 블록에 있어 바꾸지 않으면 한글로 분류된다.
fn unify_middle_dot(c: char) -> char {
    match c {
        '\u{2219}' | '\u{318D}' | '\u{30FB}' => '\u{00B7}',
        _ => c,
    }
}

fn is_hangul(c: char) -> bool {
    matches!(c as u32,
        0xAC00..=0xD7A3     // 완성형
        | 0x1100..=0x11FF   // 조합용 자모
        | 0x3130..=0x318F   // 호환 자모
        | 0xA960..=0xA97F   // 자모 확장 A
        | 0xD7B0..=0xD7FF)  // 자모 확장 B
}

/// 이름 하나의 정렬 키를 만든다. 정렬할 때 키를 한 번만 만들도록 `sort_by_cached_key`와 쓴다.
pub fn name_key(name: &str, id: i64) -> NameKey {
    let chars: Vec<char> = compose_hangul(name).into_iter().map(unify_middle_dot).collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let digits: String = chars[start..i].iter().collect();
            let stripped = digits.trim_start_matches('0').to_string();
            tokens.push(Token::Number(stripped.len(), stripped));
            continue;
        }
        tokens.push(if !c.is_alphanumeric() {
            Token::Symbol(c)
        } else if is_hangul(c) {
            Token::Hangul(c)
        } else if c.is_ascii_alphabetic() {
            Token::Latin(c.to_ascii_lowercase())
        } else {
            Token::Other(c)
        });
        i += 1;
    }
    NameKey {
        tokens,
        upper: chars.iter().map(|c| c.is_uppercase()).collect(),
        raw: name.to_string(),
        id,
    }
}

/// 영역·활동 이름의 순서. 공백·기호 < 숫자(자연수 순, `2반` < `10반`) < 한글(가나다)
/// < 로마자(대소문자 무시, 같으면 소문자 먼저) < 그 밖. 이름까지 같으면 id 순.
pub fn compare_names(a: (&str, i64), b: (&str, i64)) -> Ordering {
    name_key(a.0, a.1).cmp(&name_key(b.0, b.1))
}

/// 이름 순서로 제자리 정렬한다(안정 정렬).
pub fn sort_by_name<T>(items: &mut [T], name_and_id: impl Fn(&T) -> (&str, i64)) {
    items.sort_by_cached_key(|x| {
        let (name, id) = name_and_id(x);
        name_key(name, id)
    });
}
