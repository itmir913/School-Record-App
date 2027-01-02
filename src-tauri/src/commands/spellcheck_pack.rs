// korean-spellcheck-rs의 Release에 고정한 값. 새 버전을 쓰려면 주소·크기·SHA-256을 함께 바꾼다.

const MODEL_FILES: &[PackFile] = &[
    PackFile {
        path: "neospike.safetensors",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/neospike-ko-gec-f16.safetensors",
        size: 110965600,
        sha256: "d044f4cc3f6107fdb275ad01cd0ee2ca80b21849b98569462f564e1adfebfbcc",
    },
    PackFile {
        path: "check_patterns.tsv",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/check_patterns.tsv",
        size: 182296,
        sha256: "164ba8552b7c48042e3a761961334c59bcdff26f21e8ee93e111a23cda8716a1",
    },
    PackFile {
        path: "kecco/config.json",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/config.json",
        size: 834,
        sha256: "16c21280ec02866349fddace0a5d028ff20d11a444739e25c15863e6e974b2fd",
    },
    PackFile {
        path: "kecco/tokenizer.json",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/tokenizer.json",
        size: 4350995,
        sha256: "a7fab15a9d6a8e66c329041195d458b37133695f23a5d010abce4eb95d227b2a",
    },
    PackFile {
        path: "kecco-q8.gguf",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/kecco-q8.gguf",
        size: 292968800,
        sha256: "09afb214494e32ecf11ce921397767aa7e558b827371ffb72f42888d2cc26e2b",
    },
    PackFile {
        path: "LICENSE-neospike",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-neospike",
        size: 11541,
        sha256: "0e785caa2ea0dfa16f2f07b2c91cdc6a908de3b87ddfbd55c91b404d7a2a12e8",
    },
    PackFile {
        path: "NOTICE-neospike",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/NOTICE-neospike",
        size: 364,
        sha256: "e8eeaaea5397847911c22239106ef1c0c8e507719bf7ee32c00dbdd327ada140",
    },
    PackFile {
        path: "LICENSE-kecco",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-kecco",
        size: 1251,
        sha256: "6829c982c25e7817ad2b5f7b8d7f8b59e1cd2f4ab3524046350d2c0fe16b6cab",
    },
    PackFile {
        path: "LICENSE-pko-t5",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/models-1.0.0/LICENSE-pko-t5",
        size: 1044,
        sha256: "b0c06184b913191b0c86464a956963b75891d019e71936ab04a1c7223bb60211",
    },
    PackFile {
        path: "THIRD-PARTY-LICENSES.txt",
        url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.1.0/THIRD-PARTY-LICENSES.txt",
        size: 1801402,
        sha256: "16bb93ed60f4b1859c3bac49fc12c4fe53d2ecaaf9af833f3cf8289947c7db88",
    },
];

#[cfg(windows)]
const ENGINE_FILE: Option<PackFile> = Some(PackFile {
    path: ENGINE,
    url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.1.0/korean-spellcheck-0.1.0-windows-x64.exe",
    size: 8395264,
    sha256: "c4bbc5ce5f551a63ae8c58d4ca2c929ba6a35c61779496123a0a6fe76dd005f2",
});

#[cfg(target_os = "macos")]
const ENGINE_FILE: Option<PackFile> = Some(PackFile {
    path: ENGINE,
    url: "https://github.com/itmir913/korean-spellcheck-rs/releases/download/engine-0.1.0/korean-spellcheck-0.1.0-macos-universal",
    size: 14847392,
    sha256: "441fd9b5422538e2638c33a14eb42cf9f1b2242e1b248a1e620ff7bb2076dd9c",
});

#[cfg(not(any(windows, target_os = "macos")))]
const ENGINE_FILE: Option<PackFile> = None;
