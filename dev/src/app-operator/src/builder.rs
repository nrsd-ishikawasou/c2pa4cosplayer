// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! M-01 の包みの作成（段1設計 4）：原稿 → core-ref の `Writer::write_bundle` → 前の版との違い → 予算の警告。訂正の印は `mark_errata`。

use std::path::PathBuf;
use std::sync::Arc;

use core_common::error::Event;
use core_ref::writer::{Diff, Warning};
use core_ref::{BundleOut, BundleSigner, Correction, RefBundle, Writer};
use core_store::schema::Schema;

use crate::editor::{Editor, Issue};
use crate::r#ref;
use crate::workspace::Workspace;

/// 委任 `reference` の期限（第9章 4.3：120日）。
pub const REFERENCE_DAYS: i64 = 120;

#[derive(Debug)]
pub struct BuildReport {
    pub out: BundleOut,
    pub previous: Option<u32>,
    pub diff: Diff,
    pub warnings: Vec<Warning>,
}

pub struct BundleBuilder;

/// 訂正の印の1行（訂正した版 `fixed` は印を付ける版。運営の命令に引数を足さない。段1設計 決め10）。
#[derive(Clone, Debug)]
pub struct ErrataItem {
    pub file: String,
    /// 誤りを含む最初の版（印を付ける版より前）。
    pub since: u32,
    pub reason: core_ref::Text3,
}

impl BundleBuilder {
    /// `site/reference/latest.json` の版。
    pub fn latest_version(ws: &Workspace) -> Option<u32> {
        let v: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(ws.reference_dir().join("latest.json")).ok()?,
        )
        .ok()?;
        v.get("version").and_then(|x| x.as_u64()).map(|x| x as u32)
    }

    /// `site/tuf/N.reference.json` の最大の N。
    pub fn latest_role_version(ws: &Workspace) -> u64 {
        crate::tuf::TufRepo::new(ws.tuf_dir())
            .latest("reference")
            .unwrap_or(0)
    }

    /// 原稿の確かめが通らなければ REF-013（場所は `issues`）。
    pub fn build(
        ws: &Workspace,
        schema: &Schema,
        signer: Arc<dyn BundleSigner>,
        issued_at: &str,
        corrections: Vec<Correction>,
    ) -> Result<BuildReport, Event> {
        let issues = Editor::validate(ws, schema)?;
        if !issues.is_empty() {
            for i in &issues {
                tracing::warn!(file = %i.file, what = %i.what, "source");
            }
            return Err(r#ref(13));
        }
        let sources = ws.sources()?;
        let previous = Self::latest_version(ws);
        let version = previous.unwrap_or(0) + 1;
        // 前の版の訂正の行を受け継ぐ（第8章 3.4。版を飛ばして更新したアプリにも届く。段1設計 決め10）。前の版の目録が
        // 開けなければ止める（受け継ぎを落として配らない。段1設計 OP1）。足す行の訂正した版は新しい版
        let added: Vec<Correction> = corrections
            .into_iter()
            .map(|c| Correction {
                fixed: version,
                ..c
            })
            .collect();
        let corrections = match previous {
            Some(v) => {
                let prev = RefBundle::open(&ws.reference_dir().join(v.to_string()))?;
                Writer::mark_errata(prev.index, added).corrections
            }
            None => added,
        };
        Self::write(
            ws,
            &sources.files,
            version,
            issued_at,
            corrections,
            signer,
            previous,
        )
    }

    /// 公開済みの版に訂正の印を足し、同じ版の目録を書き直して委任 `reference` を署名し直す。
    pub fn mark_errata(
        ws: &Workspace,
        signer: Arc<dyn BundleSigner>,
        issued_at: &str,
        items: Vec<ErrataItem>,
    ) -> Result<BuildReport, Event> {
        let version = Self::latest_version(ws).ok_or_else(|| r#ref(13))?;
        let current = RefBundle::open(&ws.reference_dir().join(version.to_string()))?;
        // 行の確かめ（段2設計 項1）：誤りを含む最初の版は1以上で印を付ける版より前、ファイルは目録にある（REF-017）
        let mut rows = Vec::new();
        for it in items {
            let known = current.index.files.iter().any(|f| f.path == it.file);
            if it.since == 0 || it.since >= version || !known {
                return Err(r#ref(17));
            }
            rows.push(Correction {
                file: it.file,
                since: it.since,
                fixed: version,
                reason: it.reason,
            });
        }
        let merged = Writer::mark_errata(current.index.clone(), rows).corrections;
        let files: Vec<(String, Vec<u8>)> = current
            .index
            .files
            .iter()
            .map(|f| {
                current
                    .read(&f.path)
                    .map(|b| (f.path.clone(), b))
                    .ok_or_else(|| r#ref(10))
            })
            .collect::<Result<_, _>>()?;
        Self::write(
            ws,
            &files,
            version,
            issued_at,
            merged,
            signer,
            Some(version),
        )
    }

    fn write(
        ws: &Workspace,
        files: &[(String, Vec<u8>)],
        version: u32,
        issued_at: &str,
        corrections: Vec<Correction>,
        signer: Arc<dyn BundleSigner>,
        previous: Option<u32>,
    ) -> Result<BuildReport, Event> {
        let role_version = Self::latest_role_version(ws) + 1;
        let out = Writer::write_bundle(
            &ws.site(),
            files,
            &[],
            version,
            issued_at,
            REFERENCE_DAYS,
            corrections,
            signer,
            role_version,
        )?;
        let new = RefBundle::open(&out.dir)?;
        let diff = match previous.filter(|p| *p != version) {
            Some(p) => match RefBundle::open(&ws.reference_dir().join(p.to_string())) {
                Ok(old) => Writer::diff_bundle(&old, &new),
                Err(_) => Diff {
                    added: new.index.files.iter().map(|f| f.path.clone()).collect(),
                    ..Default::default()
                },
            },
            None => Diff {
                added: new.index.files.iter().map(|f| f.path.clone()).collect(),
                ..Default::default()
            },
        };
        let warnings = Writer::budget_check(&out.index);
        Ok(BuildReport {
            out,
            previous,
            diff,
            warnings,
        })
    }

    /// 包みの場所（`site/reference/<版>/`）。
    pub fn bundle_dir(ws: &Workspace, version: u32) -> PathBuf {
        ws.reference_dir().join(version.to_string())
    }

    pub fn issues_text(issues: &[Issue]) -> String {
        issues
            .iter()
            .map(|i| format!("{}: {}", i.file, i.what))
            .collect::<Vec<_>>()
            .join("\n")
    }
}
