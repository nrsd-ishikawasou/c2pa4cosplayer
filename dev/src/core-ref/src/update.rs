// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-222：更新の案内の検証（第9章 4.3、DD-9-2）。配布物の取得と入れ替えは app-client。

use core_common::error::Event;
use core_store::schema::Schema;
use url::Url;

use crate::r#ref;
use crate::tuf::Loaded;

pub const SCHEMA: &str = "nrsd.update_manifest/1";

/// 公式の更新の案内の置き場（公開ページ・ミラーの根からの道。第9章 4.3）。
pub const MANIFEST_PATH: &str = "update/latest.json";
/// プレビュー版の更新の案内の置き場（第9章 5.1）。
pub const PREVIEW_MANIFEST_PATH: &str = "update/preview/latest.json";

/// プレビュー版か（先行の版の印が `preview` で始まる。第9章 5.1）。アプリが引く道、運営者ツールが書く道、
/// 委任 `release` の流れの見分けは、この1つで決める（段1設計 決め24）。
pub fn is_preview(v: &semver::Version) -> bool {
    v.pre.as_str().starts_with("preview")
}

/// 版の流れの案内の置き場。
pub fn manifest_path(v: &semver::Version) -> &'static str {
    if is_preview(v) {
        PREVIEW_MANIFEST_PATH
    } else {
        MANIFEST_PATH
    }
}
/// 案内の上限（第1章 4.2）。
pub(crate) const MANIFEST_MAX: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verified {
    pub url: Url,
    pub signature: String,
    pub version: semver::Version,
    /// 配布物の SHA-256（TUF の target。取得の後に app-client が照らす）。
    pub sha256: String,
    pub length: u64,
    pub minimum_version: Option<semver::Version>,
    pub notes: String,
}

/// 案内の JSON を形と TUF の委任 `release` の target で確かめる。
pub fn verify_manifest(
    schema: &Schema,
    loaded: &Loaded,
    bytes: &[u8],
    platform: &str,
) -> Result<Verified, Event> {
    // 網から取った更新の確かめでは、切れた委任 release の target を使わない（timestamp の切れと同じ REF-009。
    // キット・ファイルからは受け入れる。第9章 4.3。段1設計 決め25）
    if loaded.release_expired && loaded.enforced {
        return Err(r#ref(9));
    }
    if bytes.len() > MANIFEST_MAX {
        return Err(r#ref(8));
    }
    let v: serde_json::Value = serde_json::from_slice(bytes).map_err(|_| r#ref(8))?;
    schema.validate(SCHEMA, &v).map_err(|_| r#ref(8))?;
    let version =
        semver::Version::parse(v["version"].as_str().unwrap_or("")).map_err(|_| r#ref(8))?;
    let p = v["platforms"].get(platform).ok_or_else(|| r#ref(8))?;
    let url = Url::parse(p["url"].as_str().unwrap_or("")).map_err(|_| r#ref(8))?;
    let signature = p["signature"].as_str().unwrap_or("").to_string();
    let file = url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| r#ref(8))?
        .to_string();
    let target = loaded
        .target(&format!("dist/{file}"))
        .ok_or_else(|| r#ref(8))?;
    let tv = target
        .custom
        .get("version")
        .and_then(|x| x.as_str())
        .unwrap_or("");
    if semver::Version::parse(tv).ok() != Some(version.clone()) {
        return Err(r#ref(8));
    }
    let minimum_version = target
        .custom
        .get("minimum_version")
        .and_then(|x| x.as_str())
        .and_then(|s| semver::Version::parse(s).ok());
    Ok(Verified {
        url,
        signature,
        version,
        sha256: core_common::hash::hex(target.hashes.sha256.as_ref()),
        length: target.length,
        minimum_version,
        notes: v["notes"].as_str().unwrap_or("").to_string(),
    })
}

/// 版の比較（第9章 4.2）：プレビュー版は先行の版の印を除いた本体で比べる。
pub(crate) fn base_version(v: &semver::Version) -> semver::Version {
    semver::Version::new(v.major, v.minor, v.patch)
}

/// 最低限の版を下回るか（第9章 4.2：プレビュー版は先行の版の印を除いた本体の版で比べる）。起動の門が使う。
pub fn below_minimum(app: &semver::Version, minimum: &semver::Version) -> bool {
    base_version(app) < base_version(minimum)
}
