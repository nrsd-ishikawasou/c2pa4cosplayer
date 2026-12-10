// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-229・B-310：包みを作る側（app-operator の M-01 が使う。第8章 3.4）。委任 `reference` の署名は `BundleSigner`。

use std::collections::BTreeSet;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use serde_json::Value;
use tough::editor::targets::TargetsEditor;
use tough::key_source::KeySource;
use tough::schema::key::Key;
use tough::schema::{Hashes, Target};
use tough::sign::Sign;
use tough::TargetName;

use crate::bundle::{Correction, FileEntry, Index, RefBundle, FILE_MAX, SCHEMA_INDEX, TOTAL_MAX};
use crate::r#ref;

pub(crate) const ZSTD_LEVEL: i32 = 19;
/// 予算の警告の境（第8章 3.4）。
pub(crate) const BUDGET_WARN: f64 = 0.8;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignerKey {
    /// 生の公開鍵32バイト。
    Ed25519(Vec<u8>),
    /// SPKI の PEM。
    EcdsaP256Pem(String),
}

/// ハードウェアトークンの署名（実装は app-operator。試験はソフトの鍵）。
pub trait BundleSigner: Send + Sync {
    fn public_key(&self) -> SignerKey;
    fn sign(&self, msg: &[u8]) -> Result<Vec<u8>, Event>;
    /// 署名に使ったトークンの attestation の証明書（PEM）。
    fn attestation_pem(&self) -> Option<String>;
}

/// tough の `Sign`・`KeySource` への橋。
#[derive(Clone)]
pub struct SignerAdapter(pub Arc<dyn BundleSigner>);

impl std::fmt::Debug for SignerAdapter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SignerAdapter")
    }
}

#[async_trait::async_trait]
impl Sign for SignerAdapter {
    fn tuf_key(&self) -> Key {
        use tough::schema::key::{EcdsaKey, EcdsaScheme, Ed25519Key, Ed25519Scheme};
        match self.0.public_key() {
            SignerKey::Ed25519(b) => Key::Ed25519 {
                keyval: Ed25519Key {
                    public: b.into(),
                    _extra: Default::default(),
                },
                scheme: Ed25519Scheme::Ed25519,
                _extra: Default::default(),
            },
            SignerKey::EcdsaP256Pem(pem) => Key::Ecdsa {
                keyval: EcdsaKey {
                    public: pem.into_bytes().into(),
                    _extra: Default::default(),
                },
                scheme: EcdsaScheme::EcdsaSha2Nistp256,
                _extra: Default::default(),
            },
        }
    }
    async fn sign(
        &self,
        msg: &[u8],
        _rng: &(dyn aws_lc_rs::rand::SecureRandom + Sync),
    ) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync + 'static>> {
        self.0
            .sign(msg)
            .map_err(|e| Box::new(e) as Box<dyn std::error::Error + Send + Sync>)
    }
}

#[async_trait::async_trait]
impl KeySource for SignerAdapter {
    async fn as_sign(
        &self,
    ) -> Result<Box<dyn Sign>, Box<dyn std::error::Error + Send + Sync + 'static>> {
        Ok(Box::new(self.clone()))
    }
    async fn write(
        &self,
        _value: &str,
        _key_id_hex: &str,
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync + 'static>> {
        Err("hardware token: cannot write".into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleOut {
    pub dir: PathBuf,
    pub version: u32,
    pub index: Index,
    /// `tuf/<役割の版>.reference.json`。
    pub reference_json: PathBuf,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub path: String,
    pub used: u64,
    pub budget: u64,
}

pub struct Writer;

impl Writer {
    /// `files` は (path, 展開した中身)。`budgets` は path → 予算（無ければ 1MB）。
    #[allow(clippy::too_many_arguments)]
    pub fn write_bundle(
        out_dir: &Path,
        files: &[(String, Vec<u8>)],
        budgets: &[(String, u64)],
        version: u32,
        issued_at: &str,
        expiry_days: i64,
        corrections: Vec<Correction>,
        signer: Arc<dyn BundleSigner>,
        role_version: u64,
    ) -> Result<BundleOut, Event> {
        let dir = out_dir.join("reference").join(version.to_string());
        std::fs::create_dir_all(&dir).map_err(|_| r#ref(10))?;
        let mut entries = Vec::new();
        let mut targets: Vec<(String, Vec<u8>)> = Vec::new();
        for (path, raw) in files {
            if raw.len() as u64 > FILE_MAX {
                return Err(r#ref(2));
            }
            let zst = zstd::bulk::compress(raw, ZSTD_LEVEL).map_err(|_| r#ref(10))?;
            let p = dir.join(format!("{path}.zst"));
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|_| r#ref(10))?;
            }
            std::fs::write(&p, &zst).map_err(|_| r#ref(10))?;
            std::fs::write(dir.join(path), raw).map_err(|_| r#ref(10))?;
            let budget = budgets
                .iter()
                .find(|(b, _)| b == path)
                .map(|(_, v)| *v)
                .unwrap_or(FILE_MAX);
            entries.push(FileEntry {
                path: path.clone(),
                size_raw: raw.len() as u64,
                size_zstd: zst.len() as u64,
                budget,
            });
            targets.push((format!("reference/{version}/{path}.zst"), zst));
        }
        let index = Index {
            schema: SCHEMA_INDEX.to_string(),
            version,
            issued_at: issued_at.to_string(),
            files: entries,
            corrections,
            attestation: signer.attestation_pem(),
        };
        if index.total_raw() > TOTAL_MAX {
            return Err(r#ref(2));
        }
        let index_bytes = serde_json::to_vec_pretty(&index).map_err(|_| r#ref(10))?;
        std::fs::write(dir.join("index.json"), &index_bytes).map_err(|_| r#ref(10))?;
        targets.push((
            format!("reference/{version}/index.json"),
            index_bytes.clone(),
        ));
        let latest = serde_json::json!({ "version": version, "index_sha256": crate::sha256_hex(&index_bytes) });
        std::fs::write(
            out_dir.join("reference").join("latest.json"),
            serde_json::to_vec_pretty(&latest).map_err(|_| r#ref(10))?,
        )
        .map_err(|_| r#ref(10))?;
        // 委任 reference の targets（tough）
        let tuf_dir = out_dir.join("tuf");
        std::fs::create_dir_all(&tuf_dir).map_err(|_| r#ref(10))?;
        let keys: Vec<Box<dyn KeySource>> = vec![Box::new(SignerAdapter(signer))];
        let expires = jiff::Timestamp::now()
            .checked_add(jiff::Span::new().hours(expiry_days * 24))
            .map_err(|_| r#ref(10))?;
        let mut editor = TargetsEditor::new("reference");
        editor
            .version(NonZeroU64::new(role_version.max(1)).unwrap())
            .expires(expires);
        for (name, bytes) in &targets {
            let t = Target {
                length: bytes.len() as u64,
                hashes: Hashes {
                    sha256: sha256_vec(bytes).into(),
                    _extra: Default::default(),
                },
                custom: Default::default(),
                _extra: Default::default(),
            };
            editor
                .add_target(TargetName::new(name.clone()).map_err(|_| r#ref(10))?, t)
                .map_err(|_| r#ref(10))?;
        }
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| r#ref(10))?;
        rt.block_on(async {
            let signed = editor.sign(&keys).await.map_err(|e| {
                tracing::warn!(error = %e, "sign reference role");
                r#ref(10)
            })?;
            signed.write(&tuf_dir, true).await.map_err(|_| r#ref(10))
        })?;
        let reference_json = tuf_dir.join(format!("{}.reference.json", role_version.max(1)));
        Ok(BundleOut {
            dir,
            version,
            index,
            reference_json,
        })
    }

    /// 前の版との違い（M-01）。中身は展開した物の SHA-256 で比べる。
    pub fn diff_bundle(old: &RefBundle, new: &RefBundle) -> Diff {
        let old_paths: BTreeSet<&str> = old.index.files.iter().map(|f| f.path.as_str()).collect();
        let new_paths: BTreeSet<&str> = new.index.files.iter().map(|f| f.path.as_str()).collect();
        let mut d = Diff::default();
        for p in &new_paths {
            if !old_paths.contains(p) {
                d.added.push(p.to_string());
            } else {
                let a = old.read(p).map(|b| crate::sha256_hex(&b));
                let b = new.read(p).map(|b| crate::sha256_hex(&b));
                if a != b {
                    d.changed.push(p.to_string());
                }
            }
        }
        for p in &old_paths {
            if !new_paths.contains(p) {
                d.removed.push(p.to_string());
            }
        }
        d
    }

    /// IANA の bootstrap の差分（services の鍵（TLD・範囲）の集合で比べる。M-01）。
    pub fn iana_bootstrap_diff(fetched: &Value, current: &Value) -> Diff {
        fn keys(v: &Value) -> BTreeSet<String> {
            v["services"]
                .as_array()
                .map(|s| {
                    s.iter()
                        .filter_map(|e| e.get(0))
                        .filter_map(|k| k.as_array())
                        .flatten()
                        .filter_map(|k| k.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        }
        fn urls_of(v: &Value, key: &str) -> Vec<String> {
            v["services"]
                .as_array()
                .map(|s| {
                    s.iter()
                        .filter(|e| {
                            e.get(0)
                                .and_then(|k| k.as_array())
                                .is_some_and(|k| k.iter().any(|x| x.as_str() == Some(key)))
                        })
                        .filter_map(|e| e.get(1).and_then(|u| u.as_array()))
                        .flatten()
                        .filter_map(|u| u.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        }
        let (a, b) = (keys(current), keys(fetched));
        Diff {
            added: b.difference(&a).cloned().collect(),
            removed: a.difference(&b).cloned().collect(),
            changed: a
                .intersection(&b)
                .filter(|k| urls_of(current, k) != urls_of(fetched, k))
                .cloned()
                .collect(),
        }
    }

    /// 各ファイルの予算の80%と合計16MBの80%で警告（第8章 3.4）。
    pub fn budget_check(index: &Index) -> Vec<Warning> {
        let mut w: Vec<Warning> = index
            .files
            .iter()
            .filter(|f| f.size_raw as f64 >= f.budget as f64 * BUDGET_WARN)
            .map(|f| Warning {
                path: f.path.clone(),
                used: f.size_raw,
                budget: f.budget,
            })
            .collect();
        let total = index.total_raw();
        if total as f64 >= TOTAL_MAX as f64 * BUDGET_WARN {
            w.push(Warning {
                path: "(total)".into(),
                used: total,
                budget: TOTAL_MAX,
            });
        }
        w
    }

    /// 訂正の印（第5章 2.4、第8章 3.4）。同じファイルで同じ訂正の版（`fixed`）の印だけを置き換え、同じファイルの別の
    /// 訂正は残す（段1設計 決め20）。
    pub fn mark_errata(mut index: Index, items: Vec<Correction>) -> Index {
        for c in items {
            index
                .corrections
                .retain(|x| !(x.file == c.file && x.fixed == c.fixed));
            index.corrections.push(c);
        }
        index
    }
}

fn sha256_vec(b: &[u8]) -> Vec<u8> {
    core_common::hash::sha256(b).to_vec()
}
