// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 開発・試験用の同梱の包み（第17稿 7.1 の `assets/reference`・`assets/tuf`）。
//! NRSD のトークンと root（P-8）が無い間、CI の試験（L4・L5 の端から端）が参照情報とテンプレートを持てるように、
//! 固定の種の鍵（秘密ではない。公開の種）で原稿 `reference/src` から包みと TUF の連鎖を作る。
//! 正式版もプレビュー版もこれを使わない（`tools/bundle_assets.py` が公式の元から写す。第9章 5.1。P-9 の段1設計 決め34）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::r#ref;
use core_common::error::Event;
use core_store::schema::Schema;

use crate::builder::BundleBuilder;
use crate::signer::SoftSigner;
use crate::tuf::{Expiry, RoleKeySet, TufRepo};
use crate::workspace::Workspace;

/// 開発用の鍵の種（offline・token・online の順）。公開の値で、秘密を守らない。
pub const DEV_SEEDS: [u8; 3] = [0xD1, 0xD2, 0xD3];

pub struct DevBundle {
    /// `out/reference/<版>/` と `out/tuf/`。
    pub out: PathBuf,
    pub version: u32,
    /// `1.root.json` の中身（殻の `assets/tuf/root.json`）。
    pub trusted_root: Vec<u8>,
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let dest = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            copy_tree(&e.path(), &dest)?;
        } else {
            std::fs::copy(e.path(), &dest)?;
        }
    }
    Ok(())
}

/// `repo_root/reference/src` から、一時の写しで包みと TUF（root・targets・snapshot・timestamp）を作り、`out` に置く。
pub fn write_dev_bundle(repo_root: &Path, out: &Path, issued_at: &str) -> Result<DevBundle, Event> {
    let tmp = std::env::temp_dir().join(format!(
        "nrsd-dev-bundle-{}-{}",
        std::process::id(),
        core_common::clock::now().unix_timestamp_nanos()
    ));
    let ws = Workspace::init(&tmp)?;
    copy_tree(&repo_root.join("reference").join("src"), &ws.src()).map_err(|_| r#ref(14))?;
    let offline: Arc<dyn core_ref::BundleSigner> =
        Arc::new(SoftSigner::from_seed([DEV_SEEDS[0]; 32]));
    let token: Arc<dyn core_ref::BundleSigner> =
        Arc::new(SoftSigner::from_seed([DEV_SEEDS[1]; 32]));
    let online: Arc<dyn core_ref::BundleSigner> =
        Arc::new(SoftSigner::from_seed([DEV_SEEDS[2]; 32]));
    let keys = RoleKeySet::standard(
        offline.public_key(),
        vec![token.public_key()],
        online.public_key(),
    );
    let repo = TufRepo::new(ws.tuf_dir());
    let root = repo.init_root(&keys, std::slice::from_ref(&offline), 365)?;
    let r = BundleBuilder::build(&ws, &Schema::new(), token, issued_at, Vec::new())?;
    repo.sign_targets(&keys, std::slice::from_ref(&offline), 180)?;
    // 委任 release は配布物が無くても要る（snapshot が3つの役割を並べる。無いと検証器が読めない）
    repo.sign_release(std::slice::from_ref(&offline), 180, &[])?;
    repo.sign_online(std::slice::from_ref(&online), Expiry::default())?;
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|_| r#ref(10))?;
    }
    copy_tree(&ws.reference_dir(), &out.join("reference")).map_err(|_| r#ref(10))?;
    copy_tree(&ws.tuf_dir(), &out.join("tuf")).map_err(|_| r#ref(10))?;
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(DevBundle {
        out: out.to_path_buf(),
        version: r.out.version,
        trusted_root: root,
    })
}
