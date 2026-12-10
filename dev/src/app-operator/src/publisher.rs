// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 公開（段1設計 9）：USB の持ち出し（`release/` と `manifest-sha256.txt`。第1章 19）と、電子署名つきのコミット・引き込みの要求（第8章 3.5）。

use std::path::{Path, PathBuf};
use std::process::Command;

use core_common::error::Event;

use crate::workspace::{list_files, Workspace};
use crate::{r#ref, upd};

pub const MANIFEST: &str = "manifest-sha256.txt";
pub const RELEASE_DIR: &str = "release";

#[derive(Clone, Copy, Debug)]
pub struct GitOptions {
    /// `git commit -S`。
    pub sign: bool,
    pub push: bool,
    /// `gh pr create`。
    pub pr: bool,
}

pub struct Publisher;

impl Publisher {
    /// `src` の木を `dest/release/` に写し、`dest/manifest-sha256.txt` に全ファイルの SHA-256（`<hex>  release/<相対パス>`）を書く。
    pub fn export_usb(src: &Path, dest: &Path) -> Result<PathBuf, Event> {
        let rel_root = dest.join(RELEASE_DIR);
        if rel_root.exists() {
            std::fs::remove_dir_all(&rel_root).map_err(|_| upd(7))?;
        }
        let mut lines = Vec::new();
        for rel in list_files(src) {
            let to = rel_root.join(&rel);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|_| upd(7))?;
            }
            std::fs::copy(src.join(&rel), &to).map_err(|_| upd(7))?;
            let h = core_common::hash::sha256_file(&to).map_err(|_| upd(7))?;
            lines.push(format!(
                "{}  {RELEASE_DIR}/{rel}",
                core_common::hash::hex(&h)
            ));
        }
        if lines.is_empty() {
            return Err(upd(7));
        }
        let manifest = dest.join(MANIFEST);
        core_common::atomic::replace_file(&manifest, (lines.join("\n") + "\n").as_bytes())
            .map_err(|_| upd(7))?;
        Ok(manifest)
    }

    /// 公開する PC で全ファイルを照らす。欠け・余り・ハッシュ違いは UPD-007。確かめたパスを返す。
    pub fn verify_usb(dest: &Path) -> Result<Vec<String>, Event> {
        let text = std::fs::read_to_string(dest.join(MANIFEST)).map_err(|_| upd(7))?;
        let mut listed = Vec::new();
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            let (hex, rel) = line.split_once("  ").ok_or_else(|| upd(7))?;
            let h = core_common::hash::sha256_file(&dest.join(rel)).map_err(|_| upd(7))?;
            if core_common::hash::hex(&h) != hex {
                return Err(upd(7));
            }
            listed.push(rel.to_string());
        }
        let mut present: Vec<String> = list_files(&dest.join(RELEASE_DIR))
            .into_iter()
            .map(|r| format!("{RELEASE_DIR}/{r}"))
            .collect();
        present.sort();
        let mut l = listed.clone();
        l.sort();
        if present != l {
            return Err(upd(7));
        }
        Ok(listed)
    }

    /// 往復のたびに消す（第1章 19）。
    pub fn clear_usb(dest: &Path) -> Result<(), Event> {
        let r = dest.join(RELEASE_DIR);
        if r.exists() {
            std::fs::remove_dir_all(&r).map_err(|_| upd(7))?;
        }
        let m = dest.join(MANIFEST);
        if m.exists() {
            std::fs::remove_file(&m).map_err(|_| upd(7))?;
        }
        Ok(())
    }

    /// `reference/`・`site/` を add し、コミット（`-S` は任意）。push と `gh pr create` は任意。戻りはコミットの番号。失敗は REF-016。
    pub fn commit_and_pr(ws: &Workspace, message: &str, opts: GitOptions) -> Result<String, Event> {
        let git = |args: &[&str]| -> Result<String, Event> {
            let out = Command::new("git")
                .args(args)
                .current_dir(ws.root())
                .output()
                .map_err(|_| r#ref(16))?;
            if !out.status.success() {
                tracing::warn!(args = ?args, stderr = %String::from_utf8_lossy(&out.stderr), "git");
                return Err(r#ref(16));
            }
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        };
        git(&["add", "-A", "--", "reference", crate::SITE_DIR])?;
        let mut args = vec!["commit", "-m", message];
        if opts.sign {
            args.insert(1, "-S");
        }
        git(&args)?;
        let hash = git(&["rev-parse", "HEAD"])?;
        if opts.push {
            git(&["push", "-u", "origin", "HEAD"])?;
        }
        if opts.pr {
            let out = Command::new("gh")
                .args(["pr", "create", "--fill"])
                .current_dir(ws.root())
                .output()
                .map_err(|_| r#ref(16))?;
            if !out.status.success() {
                return Err(r#ref(16));
            }
        }
        Ok(hash)
    }
}
