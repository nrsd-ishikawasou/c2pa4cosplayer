// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 持ち出しキット（第9章 5。段1設計 10）：`c2pa4cosplayer-kit/README.txt`、`dist/<版>/<OS>/`、`reference/`、`SHA256SUMS`。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_store::archive::{zip_read, ZipLimits};
use serde::{Deserialize, Serialize};

use crate::updater::Updater;
use crate::{sto, upd, App};

pub const KIT_DIR: &str = "c2pa4cosplayer-kit";
/// 更新で取得して検証した配布物の写し（キャッシュ。1版）。
pub const KITS_CACHE: &str = "kits";
/// `kits/<版>/` とキットの `dist/` に置く案内と組の名（第9章 5。段1設計 決め139）。
const MANIFEST_FILE: &str = "latest.json";
const TUF_DIR: &str = "tuf";

/// 写しに添える物（第9章 5。決め139）：配布物の元の名（案内の URL の最後の区切り）、確かめた時の案内のバイト、
/// 配布物を確かめた TUF の組。
pub struct KitMeta<'a> {
    pub file_name: &'a str,
    pub manifest: &'a [u8],
    pub tuf: &'a core_ref::TufSet,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct KitReport {
    pub root: PathBuf,
    pub dist_files: Vec<PathBuf>,
    pub reference_files: u32,
    pub sums: PathBuf,
}

const README: &str = "\
c2pa4cosplayer 持ち出しキット / 便携套件 / Portable kit

[日本語]
1. dist/<版>/<OS>/ の配布物を導入するか、アプリの「設定」の「ファイルから更新」に渡してください。
2. reference/ の包みは「設定」の「参照情報をファイルから取り込む」に渡してください。
3. SHA256SUMS で各ファイルの SHA-256 を確かめられます。公式版の見分け方は README（公開リポジトリ）にあります。

[中文]
1. 安装 dist/<版本>/<OS>/ 中的分发包，或在应用的“设置”中选择“从文件更新”。
2. 把 reference/ 中的包交给“设置”中的“从文件导入参考信息”。
3. 可用 SHA256SUMS 核对各文件的 SHA-256。官方版的辨别方法见 README（公开仓库）。

[English]
1. Install the distributable under dist/<version>/<OS>/, or hand it to \"Update from file\" in Settings.
2. Hand the bundle under reference/ to \"Import reference information from file\" in Settings.
3. SHA256SUMS lets you check the SHA-256 of each file. How to tell the official build is in the README (public repository).
";

pub struct PortableKit;

impl PortableKit {
    pub fn cache_dir(app: &App) -> PathBuf {
        app.paths.cache_dir().join(KITS_CACHE)
    }

    /// 更新で検証した配布物をキャッシュに1版だけ残す（古い版は消す）。`meta` は確かめた時の案内のバイトと、配布物を
    /// 確かめた TUF の組で、`kits/<版>/latest.json`・`kits/<版>/tuf/` に置く（キットの `dist/latest.json`・`dist/tuf/`。
    /// 第9章 5。段1設計 決め139）。
    pub fn keep_distributable(
        app: &App,
        version: &str,
        artifact: &Path,
        signature: &str,
        meta: Option<KitMeta<'_>>,
    ) -> Result<PathBuf, Event> {
        let root = Self::cache_dir(app);
        if root.exists() {
            std::fs::remove_dir_all(&root).map_err(|_| sto(6))?;
        }
        let dir = root.join(version).join(&app.platform);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        // 配布物の元の名（取得の置き場の名は `<版>-<名>`）
        let name = match &meta {
            Some(m) => m.file_name.to_string(),
            None => crate::file_name(artifact),
        };
        let dest = dir.join(name);
        std::fs::copy(artifact, &dest).map_err(|_| sto(6))?;
        std::fs::write(format!("{}.sig", dest.display()), signature).map_err(|_| sto(6))?;
        if let Some(m) = meta {
            let v = root.join(version);
            std::fs::write(v.join(MANIFEST_FILE), m.manifest).map_err(|_| sto(6))?;
            let t = v.join(TUF_DIR);
            std::fs::create_dir_all(&t).map_err(|_| sto(6))?;
            for (name, bytes) in m.tuf {
                // 名は TUF の役割のファイルの名（`N.root.json` 等）だけ。区切りを含む名は書かない
                if name.contains(['/', '\\']) || name.starts_with('.') {
                    continue;
                }
                std::fs::write(t.join(name), bytes).map_err(|_| sto(6))?;
            }
        }
        Ok(dest)
    }

    fn cached(app: &App) -> Option<(String, Vec<PathBuf>)> {
        let root = Self::cache_dir(app);
        let version = std::fs::read_dir(&root)
            .ok()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .max()?;
        let mut files = Vec::new();
        let mut stack = vec![root.join(&version)];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).ok()?.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    files.push(p);
                }
            }
        }
        (!files.is_empty()).then_some((version, files))
    }

    /// B-290 `portable_kit(dest)`。配布物が無ければ更新の手順で取得して検証してから。
    pub fn portable_kit(app: &Arc<App>, dest: &Path) -> Result<KitReport, Event> {
        let (version, files) = match Self::cached(app) {
            Some(c) => c,
            None => {
                let u = Updater::new(app);
                let av = u.check()?.ok_or_else(|| upd(1))?;
                let staged = u.verify(&u.download(&av)?)?;
                let name = av.file_name();
                Self::keep_distributable(
                    app,
                    &staged.version,
                    &staged.path,
                    &staged.signature,
                    Some(KitMeta {
                        file_name: &name,
                        manifest: &av.manifest,
                        tuf: &av.tuf,
                    }),
                )?;
                Self::cached(app).ok_or_else(|| upd(1))?
            }
        };
        let root = dest.join(KIT_DIR);
        std::fs::create_dir_all(&root).map_err(|_| sto(6))?;
        core_common::atomic::replace_file(&root.join("README.txt"), README.as_bytes())
            .map_err(|_| sto(6))?;
        let mut sums: Vec<(String, String)> = Vec::new();
        let mut dist_files = Vec::new();
        let cache_root = Self::cache_dir(app).join(&version);
        for f in &files {
            let rel = f.strip_prefix(&cache_root).map_err(|_| sto(6))?;
            let rel_s = rel.to_string_lossy().replace('\\', "/");
            // 案内と組は dist/ の直下へ、配布物は dist/<版>/ の下へ（第9章 5。決め139）
            let (to, name, is_dist) = if rel_s == MANIFEST_FILE {
                (
                    root.join("dist").join(MANIFEST_FILE),
                    format!("dist/{MANIFEST_FILE}"),
                    false,
                )
            } else if let Some(t) = rel_s.strip_prefix(&format!("{TUF_DIR}/")) {
                (
                    root.join("dist").join(TUF_DIR).join(t),
                    format!("dist/{TUF_DIR}/{t}"),
                    false,
                )
            } else {
                (
                    root.join("dist").join(&version).join(rel),
                    format!("dist/{version}/{rel_s}"),
                    true,
                )
            };
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p).map_err(|_| sto(6))?;
            }
            std::fs::copy(f, &to).map_err(|_| sto(6))?;
            sums.push((
                name,
                core_common::hash::hex(&core_common::hash::sha256_file(&to).map_err(|_| sto(6))?),
            ));
            if is_dist {
                dist_files.push(to);
            }
        }
        // 参照情報の包み（TUF のメタデータを含む ZIP）を reference/ に展開
        let bundle = app.fetcher.read().unwrap().export_bundle()?;
        let zip_tmp = root.join("reference.zip");
        std::fs::write(&zip_tmp, &bundle).map_err(|_| sto(6))?;
        let entries = zip_read(
            &zip_tmp,
            ZipLimits {
                max_entries: 4096,
                max_total_bytes: 64 * 1024 * 1024,
            },
        )?;
        let _ = std::fs::remove_file(&zip_tmp);
        let mut n = 0u32;
        for e in entries {
            let p = root.join("reference").join(&e.path);
            if let Some(pp) = p.parent() {
                std::fs::create_dir_all(pp).map_err(|_| sto(6))?;
            }
            std::fs::write(&p, &e.bytes).map_err(|_| sto(6))?;
            sums.push((
                format!("reference/{}", e.path),
                core_common::hash::hex(&core_common::hash::sha256(&e.bytes)),
            ));
            n += 1;
        }
        sums.push((
            "README.txt".into(),
            core_common::hash::hex(&core_common::hash::sha256(README.as_bytes())),
        ));
        let mut text = String::new();
        for (name, h) in &sums {
            text.push_str(&format!("{h}  {name}\n"));
        }
        let sums_path = root.join("SHA256SUMS");
        core_common::atomic::replace_file(&sums_path, text.as_bytes()).map_err(|_| sto(6))?;
        Ok(KitReport {
            root,
            dist_files,
            reference_files: n,
            sums: sums_path,
        })
    }
}
