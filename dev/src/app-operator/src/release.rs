// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! M-02 リリースの電子署名（B-311。段1設計 8。第9章 4.3・6.1）：配布物のハッシュの確かめ、更新の電子署名（minisign。
//! trusted comment は tauri-cli 2.12 と同じ `timestamp:<秒>\tfile:<名前>\tversion:<版>`）、`.app.tar.gz`、更新の案内（GitHub 用・ミラー用）。

use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_ref::update::SCHEMA as UPDATE_SCHEMA;
use core_store::schema::Schema;
use serde_json::{json, Value};
use url::Url;

use crate::keyfile::KeyFile;
use crate::{r#ref, upd};

pub struct ReleaseSigner;

impl ReleaseSigner {
    /// `SHA256SUMS`（`<hex>  <名前>` の行）と `dir` のファイルを照らす。合わない・無い物があれば UPD-008。確かめた名前を返す。
    pub fn verify_hashes(dir: &Path, sums: &str) -> Result<Vec<String>, Event> {
        let mut names = Vec::new();
        for line in sums
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            let (hex, name) = line.split_once(char::is_whitespace).ok_or_else(|| upd(8))?;
            let name = name.trim().trim_start_matches('*');
            let actual = core_common::hash::sha256_file(&dir.join(name)).map_err(|_| upd(8))?;
            if core_common::hash::hex(&actual) != hex.to_ascii_lowercase() {
                return Err(upd(8));
            }
            names.push(name.to_string());
        }
        if names.is_empty() {
            return Err(upd(8));
        }
        Ok(names)
    }

    /// tab・改行を含む名前・版は注記に入れられない（UPD-009）。
    pub fn trusted_comment(file_name: &str, version: &str, unix: i64) -> Result<String, Event> {
        if [file_name, version]
            .iter()
            .any(|s| s.contains(['\t', '\n', '\r']) || s.is_empty())
        {
            return Err(upd(9));
        }
        Ok(format!(
            "timestamp:{unix}\tfile:{file_name}\tversion:{version}"
        ))
    }

    /// 配布物に更新の電子署名を付け、`<配布物>.sig` に書く。戻りは `.sig` の中身（案内の `signature` に入れる値）。
    pub fn sign_update(
        key: &KeyFile,
        artifact: &Path,
        version: &str,
        unix: i64,
    ) -> Result<String, Event> {
        let name = artifact
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| upd(9))?;
        let comment = Self::trusted_comment(name, version, unix)?;
        let bytes = std::fs::read(artifact).map_err(|_| upd(8))?;
        let sig = core_store::minisign::sign(&key.signing, key.key_id, &bytes, &comment);
        let sig_path = PathBuf::from(format!("{}.sig", artifact.display()));
        core_common::atomic::replace_file(&sig_path, sig.as_bytes()).map_err(|_| upd(8))?;
        Ok(sig)
    }

    /// `<名前>.app/` を根のフォルダーごと tar にして gzip（tauri-bundler の updater_bundle と同じ形）。記憶の上で作り終えてから
    /// 置き換えで書く（第1章 10.2。途中の失敗で書き先に半端な物を残さない。段1設計 決め20）。
    pub fn make_app_tar_gz(app_dir: &Path, dest: &Path) -> Result<PathBuf, Event> {
        let name = app_dir
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|n| n.ends_with(".app"))
            .ok_or_else(|| upd(8))?;
        let gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut tar = tar::Builder::new(gz);
        tar.follow_symlinks(false);
        tar.append_dir_all(name, app_dir).map_err(|_| upd(8))?;
        let gz = tar.into_inner().map_err(|_| upd(8))?;
        let bytes = gz.finish().map_err(|_| upd(8))?;
        core_common::atomic::replace_file(dest, &bytes).map_err(|_| upd(8))?;
        Ok(dest.to_path_buf())
    }

    /// 更新の案内（第9章 4.3 の表）。`platforms` は (platform, 配布物の URL, `.sig` の中身)。形は `nrsd.update_manifest/1` で確かめる（REF-008）。
    pub fn make_update_json(
        schema: &Schema,
        version: &str,
        notes: &str,
        pub_date: &str,
        platforms: &[(String, Url, String)],
    ) -> Result<Value, Event> {
        let mut p = serde_json::Map::new();
        for (name, url, sig) in platforms {
            p.insert(
                name.clone(),
                json!({ "signature": sig, "url": url.as_str() }),
            );
        }
        let v = json!({
            "version": version,
            "notes": notes,
            "pub_date": pub_date,
            "platforms": Value::Object(p),
        });
        semver::Version::parse(version).map_err(|_| r#ref(8))?;
        schema.validate(UPDATE_SCHEMA, &v).map_err(|_| r#ref(8))?;
        Ok(v)
    }

    /// GitHub 用とミラー用（URL の土台だけ違う。版と署名は同じ）。
    pub fn make_update_json_pair(
        schema: &Schema,
        version: &str,
        notes: &str,
        pub_date: &str,
        github_base: &Url,
        mirror_base: &Url,
        artifacts: &[(String, String, String)],
    ) -> Result<(Value, Value), Event> {
        let build = |base: &Url| -> Result<Value, Event> {
            let base = as_dir(base);
            let ps: Vec<(String, Url, String)> = artifacts
                .iter()
                .map(|(platform, file, sig)| {
                    base.join(file)
                        .map(|u| (platform.clone(), u, sig.clone()))
                        .map_err(|_| r#ref(8))
                })
                .collect::<Result<_, _>>()?;
            Self::make_update_json(schema, version, notes, pub_date, &ps)
        };
        Ok((build(github_base)?, build(mirror_base)?))
    }
}

/// 配布物を並べる区切りの形の基（段1設計 決め31）：URL の join は `/` で終わらない基の最後の区切りを捨てるので
/// （WHATWG URL Standard の相対参照の解決）、道が `/` で終わらなければ `/` を足す。問い合わせ・断片は動かさない。
fn as_dir(base: &Url) -> Url {
    let mut b = base.clone();
    if !b.path().ends_with('/') {
        let p = format!("{}/", b.path());
        b.set_path(&p);
    }
    b
}
