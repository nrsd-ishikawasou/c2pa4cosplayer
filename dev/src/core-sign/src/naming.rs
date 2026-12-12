// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 出力の名前と構成（第3章 10.1。段1設計 11）。3つの OS の制約に合わせて自動で直す。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::text::Lang;
use core_work::{ExportItem, PresetId, Session};
use unicode_normalization::UnicodeNormalization;

use crate::{inp, sto};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameFix {
    pub from: String,
    pub to: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlannedName {
    /// `items` の添字。
    pub item: usize,
    pub final_path: PathBuf,
    pub temp_path: PathBuf,
    /// 受け渡し用の連番（001〜）。SNS 用は 0。
    pub seq: u32,
    pub fix: Option<NameFix>,
}

pub trait NameSanitizer: Send + Sync {
    /// 構成要素（ファイル名）を直す。
    fn fix(&self, name: &str) -> (String, Option<NameFix>);
}

const RESERVED: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];
/// 構成要素の上限（255バイト。macOS は NFD で数える）。
const COMPONENT_BYTES: usize = 255;
/// Windows の全体の上限。
const WINDOWS_PATH_CHARS: usize = 260;

pub struct OsNameSanitizer;

impl NameSanitizer for OsNameSanitizer {
    fn fix(&self, name: &str) -> (String, Option<NameFix>) {
        let mut reasons = Vec::new();
        let mut s: String = name.nfc().collect();
        // 文字の段は B-011（第1章 8.6。段1設計 決め27）。本ブロックは末尾・予約語・長さを持つ
        let bad = core_common::ids::misc::sanitize_filename(&s);
        if bad != s {
            reasons.push("invalid-char");
            s = bad;
        }
        let trimmed = s.trim_end_matches(['.', ' ']).to_string();
        if trimmed != s {
            reasons.push("trailing-dot-space");
            s = if trimmed.is_empty() {
                "_".to_string()
            } else {
                trimmed
            };
        }
        let (stem, ext) = split_ext(&s);
        if RESERVED.iter().any(|r| r.eq_ignore_ascii_case(&stem)) {
            reasons.push("reserved-name");
            s = format!("{stem}_{ext}");
        }
        let nfd_len = s.nfd().collect::<String>().len();
        if nfd_len > COMPONENT_BYTES {
            reasons.push("too-long");
            let (stem, ext) = split_ext(&s);
            let mut st = stem;
            while format!("{st}{ext}").nfd().collect::<String>().len() > COMPONENT_BYTES
                && !st.is_empty()
            {
                st.pop();
            }
            s = format!("{st}{ext}");
        }
        if s == name {
            (s, None)
        } else {
            let reason = reasons.join(",");
            (
                s.clone(),
                Some(NameFix {
                    from: name.to_string(),
                    to: s,
                    reason,
                }),
            )
        }
    }
}

/// `（stem, .ext）`。
fn split_ext(name: &str) -> (String, String) {
    match name.rfind('.') {
        Some(i) if i > 0 => (name[..i].to_string(), name[i..].to_string()),
        _ => (name.to_string(), String::new()),
    }
}

/// 撮影名の ASCII（英数と `-_` だけ）。
pub fn shoot_ascii(shoot: &str) -> String {
    shoot
        .nfc()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

/// 衝突しないフォルダー名（`_2`、`_3`…）。
pub fn unique_folder(root: &Path, base: &str) -> PathBuf {
    let mut p = root.join(base);
    let mut n = 2;
    while p.exists() {
        p = root.join(format!("{base}_{n}"));
        n += 1;
    }
    p
}

pub struct Naming;

impl Naming {
    pub fn delivery_folder(date_yyyymmdd: &str, shoot: Option<&str>) -> String {
        match shoot.map(shoot_ascii).filter(|s| !s.is_empty()) {
            Some(s) => format!("{date_yyyymmdd}_{s}_delivery"),
            None => format!("{date_yyyymmdd}_delivery"),
        }
    }
    pub fn sns_folder(date_yyyymmdd: &str, shoot: Option<&str>) -> String {
        match shoot.filter(|s| !s.trim().is_empty()) {
            Some(s) => format!("{date_yyyymmdd}_{}_sns", OsNameSanitizer.fix(s.trim()).0),
            None => format!("{date_yyyymmdd}_sns"),
        }
    }

    /// 一時の名前（第1章 10.2）。
    pub fn temp_of(final_path: &Path) -> PathBuf {
        let name = final_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("out");
        final_path.with_file_name(format!("~${name}.tmp"))
    }

    /// 全出力の名前を机上で作る（第3章 10.1）。フォルダーは1回の書き出しで1つ（受け渡し用・SNS 用それぞれ）。
    pub fn plan_names(
        out_root: &Path,
        session: &Session,
        items: &[ExportItem],
        date_yyyymmdd: &str,
        sanitizer: &dyn NameSanitizer,
    ) -> Result<Vec<PlannedName>, Event> {
        let shoot = session.inserts.shoot.as_deref();
        let has_delivery = items.iter().any(|i| i.preset.is_delivery());
        let has_sns = items.iter().any(|i| !i.preset.is_delivery());
        let delivery_dir = has_delivery
            .then(|| unique_folder(out_root, &Self::delivery_folder(date_yyyymmdd, shoot)));
        let sns_dir =
            has_sns.then(|| unique_folder(out_root, &Self::sns_folder(date_yyyymmdd, shoot)));
        let ascii_shoot = shoot.map(shoot_ascii).filter(|s| !s.is_empty());
        let mut out = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        let mut seq = 0u32;
        for (i, item) in items.iter().enumerate() {
            let photo = session
                .photos
                .iter()
                .find(|p| p.index == item.photo)
                .ok_or_else(|| inp(17))?;
            let ext = Path::new(&photo.path)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .unwrap_or_else(|| "jpg".into());
            let (dir, name, this_seq) = if item.preset.is_delivery() {
                seq += 1;
                let id = item.work_id.display_compact();
                let name = match &ascii_shoot {
                    Some(s) => format!("{s}-{seq:03}-{id}.{ext}"),
                    None => format!("{seq:03}-{id}.{ext}"),
                };
                (delivery_dir.clone().unwrap(), name, seq)
            } else {
                let ext = if matches!(item.preset, PresetId::Delivery) {
                    ext
                } else {
                    "jpg".to_string()
                };
                (
                    sns_dir.clone().unwrap().join(item.preset.folder_name()),
                    format!("{}.{ext}", item.out_stem),
                    0,
                )
            };
            let (mut fixed, mut fix) = sanitizer.fix(&name);
            // 大文字小文字だけの違い・NFC/NFD の衝突は連番で直す。
            let key = |s: &str| s.nfd().collect::<String>().to_lowercase();
            let dir_key = dir.to_string_lossy().to_string();
            let mut n = 2;
            while seen.contains(&format!("{dir_key}/{}", key(&fixed))) {
                let (stem, ext) = split_ext(&fixed);
                let stem = stem
                    .trim_end_matches(|c: char| c.is_ascii_digit() || c == '_')
                    .to_string();
                let cand = format!("{stem}_{n}{ext}");
                fix = Some(NameFix {
                    from: name.clone(),
                    to: cand.clone(),
                    reason: "collision".into(),
                });
                fixed = cand;
                n += 1;
            }
            seen.insert(format!("{dir_key}/{}", key(&fixed)));
            let final_path = dir.join(&fixed);
            let chars = final_path.to_string_lossy().chars().count();
            if chars > WINDOWS_PATH_CHARS {
                // 写真の場所の全体は書かない（ファイル名と字数だけ。第1章 10.4。段1設計 決め59）
                tracing::info!(
                    error_number = "INP-017",
                    file = %core_common::logging::path_for_log(&final_path),
                    chars,
                    "path longer than 260"
                );
            }
            if fix.is_some() {
                tracing::info!(error_number = "INP-017", from = %name, to = %fixed, "name fixed");
            }
            out.push(PlannedName {
                item: i,
                temp_path: Self::temp_of(&final_path),
                final_path,
                seq: this_seq,
                fix,
            });
        }
        Ok(out)
    }

    /// `00_INDEX.txt`（3言語の見出し。連番・識別番号・元のファイル名・撮影名）。
    pub fn write_index(
        folder: &Path,
        rows: &[(u32, String, String, Option<String>)],
    ) -> Result<PathBuf, Event> {
        // 見出しは文言ファイルの鍵から3言語で（第11章 DD-11-8。段1設計 決め28）
        let mut text = String::new();
        for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
            text.push_str(&core_common::text::text(
                "core.sign.index.header",
                &Default::default(),
                lang,
            ));
            text.push_str("\r\n");
        }
        for (seq, id, orig, shoot) in rows {
            text.push_str(&format!(
                "{seq:03}\t{id}\t{orig}\t{}\r\n",
                shoot.clone().unwrap_or_default()
            ));
        }
        let p = folder.join("00_INDEX.txt");
        std::fs::create_dir_all(folder).map_err(|_| sto(6))?;
        // 記録でないファイルは B-017（core-store の決め17）
        core_common::atomic::replace_file(&p, text.as_bytes()).map_err(|_| sto(6))?;
        Ok(p)
    }
}
