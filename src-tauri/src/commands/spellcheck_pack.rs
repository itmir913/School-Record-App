// korean-spellcheck-rs의 Release에 고정한 값. 새 버전을 쓰려면 버전·주소·SHA-256과 어림 크기를 손으로 바꾼다.

const ENGINE_VERSION: &str = "0.2.0";
const MODELS_VERSION: &str = "1.0.0";
/// 이보다 낮은 도구로는 검사할 수 없다. 옛 도구가 동작할 수 없을 때만 올린다.
const MIN_ENGINE_VERSION: &str = "0.2.0";
const MIN_MODELS_VERSION: &str = "1.0.0";

/// 화면에 알리는 어림 크기(MB).
const ENGINE_MB: u64 = 15;
const MODELS_MB: u64 = 410;

const MODEL_FILES: &[PackFile] = &[
    PackFile {
        path: "neospike.safetensors",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/neospike-ko-gec-f16.safetensors",
        sha256: "d044f4cc3f6107fdb275ad01cd0ee2ca80b21849b98569462f564e1adfebfbcc",
    },
    PackFile {
        path: "check_patterns.tsv",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/check_patterns.tsv",
        sha256: "164ba8552b7c48042e3a761961334c59bcdff26f21e8ee93e111a23cda8716a1",
    },
    PackFile {
        path: "kecco/config.json",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/config.json",
        sha256: "16c21280ec02866349fddace0a5d028ff20d11a444739e25c15863e6e974b2fd",
    },
    PackFile {
        path: "kecco/tokenizer.json",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/tokenizer.json",
        sha256: "a7fab15a9d6a8e66c329041195d458b37133695f23a5d010abce4eb95d227b2a",
    },
    PackFile {
        path: "kecco-q8.gguf",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/kecco-q8.gguf",
        sha256: "09afb214494e32ecf11ce921397767aa7e558b827371ffb72f42888d2cc26e2b",
    },
    PackFile {
        path: "LICENSE-neospike",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-neospike",
        sha256: "0e785caa2ea0dfa16f2f07b2c91cdc6a908de3b87ddfbd55c91b404d7a2a12e8",
    },
    PackFile {
        path: "NOTICE-neospike",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/NOTICE-neospike",
        sha256: "e8eeaaea5397847911c22239106ef1c0c8e507719bf7ee32c00dbdd327ada140",
    },
    PackFile {
        path: "LICENSE-kecco",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-kecco",
        sha256: "6829c982c25e7817ad2b5f7b8d7f8b59e1cd2f4ab3524046350d2c0fe16b6cab",
    },
    PackFile {
        path: "LICENSE-pko-t5",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-pko-t5",
        sha256: "b0c06184b913191b0c86464a956963b75891d019e71936ab04a1c7223bb60211",
    },
    PackFile {
        path: "THIRD-PARTY-LICENSES.txt",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.2.0/THIRD-PARTY-LICENSES.txt",
        sha256: "16bb93ed60f4b1859c3bac49fc12c4fe53d2ecaaf9af833f3cf8289947c7db88",
    },
];

#[cfg(windows)]
const ENGINE_FILE: Option<PackFile> = Some(PackFile {
    path: ENGINE,
    url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.2.0/korean-spellcheck-0.2.0-windows-x64.exe",
    sha256: "b735145e9ae54e8043b05e71df43bde50566994a9a2466fc4f4a48770ec131e7",
});

#[cfg(target_os = "macos")]
const ENGINE_FILE: Option<PackFile> = Some(PackFile {
    path: ENGINE,
    url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.2.0/korean-spellcheck-0.2.0-macos-universal",
    sha256: "9f3c6a2b2c9c5c590f7a2ac75bad04500cff32bfe714456e2c82665562bd51f1",
});

#[cfg(not(any(windows, target_os = "macos")))]
const ENGINE_FILE: Option<PackFile> = None;
