//! 트랜잭션을 **타입 검사 없이** 여는 코드를 막는다.
//!
//! 트랜잭션은 `with_transaction`(db.rs)이나 `conn.transaction()`으로만 연다. 둘 다 `&mut Connection`을
//! 요구하므로, 트랜잭션 안(`&Connection`)에서 또 여는 코드는 컴파일되지 않는다(db.rs의 문서 테스트가 고정한다).
//! 그 타입 검사를 건너뛰는 길은 두 가지뿐이고, 이 테스트가 둘을 찾는다.
//! - `unchecked_transaction()` — `&Connection`으로 트랜잭션을 연다.
//! - 트랜잭션 SQL(`BEGIN`·`SAVEPOINT`·`RELEASE`·`COMMIT`·`ROLLBACK`·`END`)을 문자열로 직접 실행.
//!   허용되는 곳은 `db.rs`의 `with_transaction` 하나다.
//!
//! 소스는 `syn`으로 구문 트리로 읽는다(정규식이 아니다). 매크로 안의 문자열(`format!` 등)도 본다.

use std::path::{Path, PathBuf};
use syn::visit::Visit;

const TX_KEYWORDS: &[&str] = &["BEGIN", "SAVEPOINT", "RELEASE", "COMMIT", "ROLLBACK", "END"];
/// 트랜잭션 SQL을 직접 써도 되는 곳: (파일, 함수)
const ALLOWED: &[(&str, &str)] = &[("db.rs", "with_transaction")];

/// SQL 문자열이 트랜잭션 문장을 담고 있는가(문장마다 첫 낱말을 본다).
fn starts_transaction_statement(sql: &str) -> bool {
    sql.split(';').any(|stmt| {
        let first = stmt.split_whitespace().next().unwrap_or("").to_ascii_uppercase();
        TX_KEYWORDS.contains(&first.as_str())
    })
}

struct Finder<'a> {
    file: &'a str,
    func: Vec<String>,
    found: Vec<String>,
}

impl Finder<'_> {
    fn here(&self) -> String {
        format!("{}::{}", self.file, self.func.last().map(String::as_str).unwrap_or("(모듈)"))
    }

    fn allowed(&self) -> bool {
        let f = self.func.last().map(String::as_str).unwrap_or("");
        ALLOWED.iter().any(|(file, func)| *file == self.file && *func == f)
    }

    fn check_str(&mut self, value: &str) {
        if starts_transaction_statement(value) && !self.allowed() {
            self.found.push(format!("{}: 트랜잭션 SQL을 직접 실행합니다: {value:?}", self.here()));
        }
    }

    /// 매크로 안의 문자열 리터럴(구문 트리가 없는 토큰 흐름이다).
    fn check_tokens(&mut self, ts: &proc_macro2::TokenStream) {
        for tt in ts.clone() {
            match tt {
                proc_macro2::TokenTree::Group(g) => self.check_tokens(&g.stream()),
                proc_macro2::TokenTree::Literal(l) => {
                    if let Ok(s) = syn::parse_str::<syn::LitStr>(&l.to_string()) {
                        self.check_str(&s.value());
                    }
                }
                _ => {}
            }
        }
    }
}

impl<'ast> Visit<'ast> for Finder<'_> {
    fn visit_item_fn(&mut self, f: &'ast syn::ItemFn) {
        self.func.push(f.sig.ident.to_string());
        syn::visit::visit_item_fn(self, f);
        self.func.pop();
    }

    fn visit_impl_item_fn(&mut self, f: &'ast syn::ImplItemFn) {
        self.func.push(f.sig.ident.to_string());
        syn::visit::visit_impl_item_fn(self, f);
        self.func.pop();
    }

    fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
        if m.method == "unchecked_transaction" {
            self.found.push(format!(
                "{}: unchecked_transaction()은 &Connection으로 트랜잭션을 엽니다. with_transaction을 쓰세요.",
                self.here()
            ));
        }
        syn::visit::visit_expr_method_call(self, m);
    }

    fn visit_lit_str(&mut self, s: &'ast syn::LitStr) {
        self.check_str(&s.value());
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        self.check_tokens(&m.tokens);
        syn::visit::visit_macro(self, m);
    }
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            // 테스트는 일부러 BEGIN을 실행해 열린 트랜잭션을 재현하기도 한다. 앱 코드만 본다.
            if p.file_name().is_some_and(|n| n == "tests") {
                continue;
            }
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

fn scan(file: &str, src: &str) -> Vec<String> {
    let ast = syn::parse_file(src).unwrap_or_else(|e| panic!("{file}을 읽지 못했습니다: {e}"));
    let mut f = Finder { file, func: Vec::new(), found: Vec::new() };
    f.visit_file(&ast);
    f.found
}

#[test]
fn test_no_transaction_opened_without_type_check() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&root, &mut files);
    assert!(files.iter().any(|f| f.ends_with("db.rs")), "검사 대상을 찾지 못했다");
    let mut found = Vec::new();
    for p in &files {
        let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
        found.extend(scan(&rel, &std::fs::read_to_string(p).unwrap()));
    }
    assert!(found.is_empty(), "타입 검사 없이 트랜잭션을 여는 코드가 있습니다:\n{}", found.join("\n"));
}

#[test]
fn test_bypass_finder_catches_known_shapes() {
    let src = r#"
        fn ok(conn: &Connection) { conn.execute_batch("PRAGMA foreign_keys = ON;").unwrap(); }
        fn raw(conn: &Connection) { conn.execute_batch("begin immediate").unwrap(); }
        fn later(conn: &Connection) { conn.execute_batch("INSERT INTO t VALUES (1); COMMIT").unwrap(); }
        fn fmt(conn: &Connection, n: &str) { conn.execute_batch(&format!("SAVEPOINT {n}")).unwrap(); }
        fn unchecked(conn: &Connection) { let _tx = conn.unchecked_transaction(); }
        struct S;
        impl S { fn method(&self, conn: &Connection) { conn.execute("ROLLBACK", []).unwrap(); } }
        fn with_transaction(conn: &Connection) { conn.execute_batch("BEGIN").unwrap(); }
    "#;
    let found = scan("t.rs", src);
    let at: Vec<&str> = found.iter().map(|f| f.split(':').next().unwrap()).collect();
    assert_eq!(at, ["t.rs", "t.rs", "t.rs", "t.rs", "t.rs", "t.rs"], "{found:#?}");
    for name in ["::raw", "::later", "::fmt", "::unchecked", "::method", "::with_transaction"] {
        assert!(found.iter().any(|f| f.contains(name)), "{name}를 잡아야 한다: {found:#?}");
    }
    // 허용 목록은 db.rs의 with_transaction 하나다.
    assert!(scan("db.rs", src).iter().all(|f| !f.contains("::with_transaction")));
}
