//! Harper 영어 검사 시험. 예문은 전부 지어낸 것이다.

use harper_core::linting::{LintGroup, Linter};
use harper_core::parsers::PlainEnglish;
use harper_core::spell::FstDictionary;
use harper_core::{Dialect, Document};
use std::time::Instant;

/// 맞는 영어와 영어가 섞인 생기부 문장
const CLEAN: &[&str] = &[
    "The student presented a thoughtful analysis of climate change.",
    "She read the original novel and wrote a short review of it.",
    "Our team designed an experiment to measure water quality.",
    "He explained how vaccines help the immune system respond.",
    "They discussed the ethical issues of artificial intelligence.",
    "I would like to study renewable energy at university.",
    "The results were different from what we had expected.",
    "Reading this book changed the way I think about history.",
    "Each member of the group was responsible for one section.",
    "We should reduce the amount of plastic we use every day.",
    "영어 원서 'The Giver'를 읽고 주인공의 선택에 대한 감상문을 씀.",
    "파이썬(Python)을 활용하여 등차수열의 합을 구하는 프로그램을 작성함.",
    "DNA 추출 실험에서 ethanol의 역할을 정확히 이해하고 있음.",
    "'The Selfish Gene'(Richard Dawkins)을 읽고 자연선택의 단위에 대해 토론함.",
    "지역 하천의 pH를 측정하고 개선 방안을 제안하는 보고서를 작성함.",
    "3D printer를 활용하여 분자 구조 모형을 제작함.",
    "TED 강연 'The power of vulnerability'를 듣고 느낀 점을 발표함.",
    "AI 챗봇의 작동 방식에 관심을 갖고 NLP의 기초를 학습함.",
    "UNESCO 세계유산을 조사하여 카드 뉴스를 만듦.",
    "SDGs 가운데 기후 행동을 주제로 캠페인을 기획함.",
];

/// (틀린 문장, 틀린 곳, 유형)
const ERR: &[(&str, &str, &str)] = &[
    ("The student recieved high praise for the project.", "recieved", "철자"),
    ("This experiment was definately successful.", "definately", "철자"),
    ("We observed the enviroment around the river.", "enviroment", "철자"),
    ("She wrote a sumary of the article.", "sumary", "철자"),
    ("He showed great responsability as a leader.", "responsability", "철자"),
    ("The goverment announced a new policy.", "goverment", "철자"),
    ("I learned alot from this activity.", "alot", "철자"),
    ("They seperated the mixture using filter paper.", "seperated", "철자"),
    ("The data shows a clear diffrence between groups.", "diffrence", "철자"),
    ("Our class visited the libary last week.", "libary", "철자"),
    ("She have finished the report on time.", "have", "문법"),
    ("He don't understand the question.", "don't", "문법"),
    ("This is an useful method for solving equations.", "an", "문법"),
    ("There is many reasons to protect forests.", "is", "문법"),
    ("I am interested on biology.", "on", "문법"),
    ("The team discussed about the problem.", "about", "문법"),
    ("Yesterday we go to the science museum.", "go", "문법"),
    ("Their going to present the results tomorrow.", "Their", "문법"),
    ("The method is more easier than the old one.", "more easier", "문법"),
    ("Its important to check the the sources.", "the the", "문법"),
    ("파이썬(Pyhton)을 활용하여 프로그램을 작성함.", "Pyhton", "혼합"),
    ("DNA 추출 실험에서 ethnaol의 역할을 이해함.", "ethnaol", "혼합"),
    ("영어 원서를 읽고 enviroment 문제를 토론함.", "enviroment", "혼합"),
    ("'The Selfsh Gene'을 읽고 감상문을 씀.", "Selfsh", "혼합"),
];

fn main() {
    let started = Instant::now();
    let mut linter = LintGroup::new_curated(FstDictionary::curated(), Dialect::American);
    let mut lint = |text: &str| {
        let doc = Document::new_curated(text, &PlainEnglish);
        let chars: Vec<char> = text.chars().collect();
        linter
            .lint(&doc)
            .into_iter()
            .map(|l| {
                let part: String = chars[l.span.start..l.span.end].iter().collect();
                (part, format!("{:?}", l.lint_kind), l.suggestions.first().map(|s| s.to_string()))
            })
            .collect::<Vec<_>>()
    };
    lint("warm up");
    println!("load_ms {}", started.elapsed().as_millis());

    let started = Instant::now();
    let mut flagged = 0;
    for s in CLEAN {
        let found = lint(s);
        if !found.is_empty() {
            flagged += 1;
            println!("CLEAN {s} => {found:?}");
        }
    }
    println!("clean {} flagged {flagged}", CLEAN.len());

    let mut hits = std::collections::BTreeMap::<&str, (u32, u32)>::new();
    for (s, wrong, kind) in ERR {
        let found = lint(s);
        let hit = found.iter().any(|(part, _, _)| part.contains(wrong) || wrong.contains(part.as_str()) && !part.is_empty());
        let e = hits.entry(kind).or_default();
        e.0 += 1;
        e.1 += u32::from(hit);
        println!("ERR {kind} {wrong} hit={hit} {found:?}");
    }
    println!("err (n, flagged) {hits:?} total_ms {}", started.elapsed().as_millis());
}
