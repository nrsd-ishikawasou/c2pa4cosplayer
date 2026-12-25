// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-341：OS のコード署名の確かめ（全体実装設計書 9、第9章 3.2・4.5。段1設計 決め124、段2設計 (56l)）。
//! 自身の署名者（G-23 の「コード署名の発行元」）と、持ち出しキットの手の更新の配布物の署名者が自身と同じかを見る。
//! OS ごとの呼び出しは windows.rs・macos.rs に分け（依存は std と windows だけ。他の OS のターゲットの型の確かめのため）、
//! ここは OS に依らない部分（振り分け、`.app.tar.gz` の展開、codesign の出力の読み）を持つ。Linux は OS のコード署名が
//! 無いので、自身も配布物も無し。自身に署名が無い時（Linux・署名の無い版）の手の更新は、TUF の案内と更新の電子署名だけで
//! 確かめる（第9章 4.5。段1設計 決め178）。

use std::path::{Component, Path, PathBuf};

use core_common::error::Event;

use crate::updater::CodeSignVerifier;

// module の名は windows の crate と重ねない（他の OS のターゲットの型の確かめの箱と同じ名。段2設計 (56l) 9）
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod mac;
#[cfg(windows)]
#[path = "windows.rs"]
mod win;

/// 自身のコード署名の署名者（Windows は証明書の表示の名、macOS は Authority の名とチームの識別子）。署名が無い・通らない・
/// OS のコード署名の無い環境は無し。
pub fn self_signature_info() -> Option<String> {
    #[cfg(windows)]
    {
        let exe = std::env::current_exe().ok()?;
        win::signer_of(&exe)
    }
    #[cfg(target_os = "macos")]
    {
        let app = mac::own_app()?;
        signer_of_app(&app)
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        None
    }
}

/// 手の更新の配布物の確かめ（第9章 4.5）：コード署名が通り、署名者が自身と同じ。`work` は macOS で `.app.tar.gz` を開く
/// 場所（アプリのキャッシュの下。段2設計 CS10）。
pub struct OsCodeSignVerifier {
    pub work: PathBuf,
}

impl CodeSignVerifier for OsCodeSignVerifier {
    fn verify(&self, artifact: &Path) -> Result<(), Event> {
        verify_signer(self_signature_info(), || self.signer_of_artifact(artifact))
    }
}

/// 自身の署名者 `own` と配布物の署名者（`theirs` が読む）を照らす（OS に依らない部分。段1設計 決め178）。自身が
/// 署名されていない（署名の無い版・開発の組み立て・OS のコード署名の無い環境）時は配布物の署名を読まずに通し、確かめは
/// TUF の案内と更新の電子署名に任せる（第9章 4.5）。
pub(crate) fn verify_signer(
    own: Option<String>,
    theirs: impl FnOnce() -> Result<String, Event>,
) -> Result<(), Event> {
    let Some(own) = own else {
        tracing::info!("this app has no code signature; the update is checked by TUF and the update signature only");
        return Ok(());
    };
    if theirs()? == own {
        Ok(())
    } else {
        tracing::warn!("update artifact signer differs from this app");
        Err(crate::upd(10))
    }
}

impl OsCodeSignVerifier {
    #[allow(unused_variables)]
    fn signer_of_artifact(&self, artifact: &Path) -> Result<String, Event> {
        #[cfg(windows)]
        {
            win::signer_of(artifact).ok_or_else(|| crate::upd(10))
        }
        #[cfg(target_os = "macos")]
        {
            let dir = self.work.join(uuid::Uuid::now_v7().to_string());
            let r = unpack_app_tar_gz(artifact, &dir)
                .and_then(|app| signer_of_app(&app).ok_or_else(|| crate::upd(10)));
            let _ = std::fs::remove_dir_all(&dir);
            r
        }
        // OS のコード署名の無い環境（自身も無しなので verify_signer からは届かない）
        #[cfg(not(any(windows, target_os = "macos")))]
        {
            Err(crate::upd(10))
        }
    }
}

#[cfg(target_os = "macos")]
fn signer_of_app(app: &Path) -> Option<String> {
    if !mac::verify(app) {
        return None;
    }
    parse_codesign_display(&mac::display(app)?)
}

/// `codesign -dv --verbose=2` の出力（stderr）から署名者の名：最初の `Authority=`（葉の証明書。Developer ID の名は
/// チームの識別子を括弧で含む）。`TeamIdentifier=` が無い・`not set`（チームの無い署名）の時は無し。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn parse_codesign_display(stderr: &str) -> Option<String> {
    let value = |key: &str| {
        stderr
            .lines()
            .find_map(|l| l.trim().strip_prefix(key).map(|v| v.trim().to_string()))
    };
    let authority = value("Authority=")?;
    let team = value("TeamIdentifier=")?;
    if authority.is_empty() || team.is_empty() || team == "not set" {
        return None;
    }
    Some(authority)
}

/// `.app.tar.gz` を `into` に開き、根の直下の `*.app` のフォルダーを返す。項目の道に `..`・絶対の道・接頭があれば開かずに
/// UPD-010（tar の crate の `unpack_in` も外を断るが、先に道を見て理由を1つにする）。
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn unpack_app_tar_gz(archive: &Path, into: &Path) -> Result<PathBuf, Event> {
    let bad = || crate::upd(10);
    std::fs::create_dir_all(into).map_err(|_| crate::sto(6))?;
    let file = std::fs::File::open(archive).map_err(|_| bad())?;
    let mut tar = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut app: Option<PathBuf> = None;
    for entry in tar.entries().map_err(|_| bad())? {
        let mut entry = entry.map_err(|_| bad())?;
        let path = entry.path().map_err(|_| bad())?.into_owned();
        if path
            .components()
            .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            return Err(bad());
        }
        let first = path.components().find_map(|c| match c {
            Component::Normal(n) => Some(n.to_os_string()),
            _ => None,
        });
        if let Some(first) = first {
            let top = into.join(&first);
            if top.extension().is_some_and(|e| e == "app") && app.is_none() {
                app = Some(top);
            }
        }
        if !entry.unpack_in(into).map_err(|_| bad())? {
            return Err(bad());
        }
    }
    app.filter(|p| p.is_dir()).ok_or_else(bad)
}

// 試験は crate の tests.rs の `mod codesign`（誤りの台帳 dev/errors.yaml は試験を `<crate>::tests::…` で引く）。
