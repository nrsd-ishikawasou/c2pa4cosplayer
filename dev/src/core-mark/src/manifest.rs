//! 素材の目録 `assets/manifest.json`（第11章 6）。ビルドの時に実行物へ埋める（段1設計 4）。

use serde::Deserialize;

pub const MANIFEST_JSON: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../assets/manifest.json"
));
pub const SCHEMA: &str = "nrsd.assets_manifest/1";

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub schema: String,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub target: Option<String>,
    /// `assets/` からの相対。
    pub path: String,
    pub source: String,
    pub version: String,
    pub sha256: String,
    #[serde(default)]
    pub size: Option<u64>,
    pub license: String,
}

impl Manifest {
    pub fn embedded() -> Manifest {
        serde_json::from_str(MANIFEST_JSON).expect("assets/manifest.json")
    }
    pub fn model(&self, name: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.kind == "model" && i.name == name)
    }
    pub fn runtime(&self, target: &str) -> Option<&Item> {
        self.items
            .iter()
            .find(|i| i.kind == "runtime" && i.target.as_deref() == Some(target))
    }
}

/// 今の OS と CPU の target triple（第11章 3.1 の4つ）。
pub fn target_triple() -> &'static str {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("windows", "x86_64") => "x86_64-pc-windows-msvc",
        ("windows", "aarch64") => "aarch64-pc-windows-msvc",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        _ => "unsupported",
    }
}
