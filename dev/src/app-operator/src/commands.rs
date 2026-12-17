// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 画面と CLI の命令の本体（段1設計 決め14・23・24。tauri に依らない）。殻 app-operator-tauri は1命令1関数で包み、CLI（main.rs）も
//! 同じ関数を呼ぶ（同じ操作を2つの道で書かない）。失敗は `Event` で返し、殻が全体実装設計書 5.3 の `{ number, args }`（`OpError`）にする。
//! 合言葉・PIN は受けたらすぐ `Secret` に包み、どこにも残さない（決め18）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::{Arg, Event};
use core_common::secret::Secret;
use core_ref::{BundleSigner, Text3};
use core_store::schema::Schema;
use serde::{Deserialize, Serialize};

use crate::builder::{BundleBuilder, ErrataItem};
use crate::config::OperatorConfig;
use crate::editor::Editor;
use crate::iana::IanaBootstrap;
use crate::keyfile::KeyFile;
use crate::publisher::{GitOptions, Publisher};
use crate::release::ReleaseSigner;
use crate::signer::SoftSigner;
use crate::tuf::{Expiry, ReleaseTarget, RoleKeySet, TufRepo};
use crate::workspace::{classify, list_files, Kind, Workspace};
use crate::{r#ref, upd};

/// 更新の案内の形（dev/schemas の `nrsd.update_manifest.1.json`。`schema` の欄の無い形）。
pub const UPDATE_SCHEMA: &str = "nrsd.update_manifest/1";

/// 殻が画面へ返す失敗の線上の形（全体実装設計書 5.3。app-client の `AppError` と同じ形で、変換は core-common の `Event` だけ）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct OpError {
    /// `REF-013` の形。
    pub number: String,
    pub args: Vec<Arg>,
}

impl From<Event> for OpError {
    fn from(e: Event) -> OpError {
        OpError {
            number: e.number_text(),
            args: e.args,
        }
    }
}

/// 原稿のファイルの種類（workspace の分け方）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Table,
    Markdown,
    Verbatim,
    /// 置き場に合わない（`validate` が示す）。
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct SourceFile {
    /// `reference/src` からの相対パス（`/` で区切る）。
    pub path: String,
    pub kind: SourceKind,
}

/// 表の原稿の値（YAML を JSON の値にした物。画面では `unknown`。specta は 64 ビットの数を出さない）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TableDoc {
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Unknown))]
    pub value: serde_json::Value,
}

/// 長い文の前書き（`---` の間をそのまま）と本文。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct TextDoc {
    pub front: String,
    pub body: String,
    /// 前書きの項目（行の順の「鍵, 値」。M-01 の項目の欄。段1設計 決め28）。
    pub fields: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct IssueView {
    pub file: String,
    pub what: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct BudgetView {
    pub path: String,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Num64))]
    pub used: u64,
    #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Num64))]
    pub budget: u64,
}

/// root の入れ替えで設定のオフラインの鍵と共に署名する鍵（第1章 18.3 の4。オフラインの鍵の事故で残る root の鍵は
/// トークン。段1設計 決め33 の (2)）。選びは包みの署名者と同じ：feature `piv` で `soft_key` が無ければ設定の
/// `token` のトークン（`secret` は PIN）、他は鍵のファイル（`secret` は合言葉。開発・試験の代わり）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Cosign {
    pub soft_key: Option<PathBuf>,
    pub secret: String,
}

/// 包みの作成の結果（第1章 19 の M-01：前の版との違い、予算の80%の警告）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct BuildView {
    pub version: u32,
    pub previous: Option<u32>,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
    pub warnings: Vec<BudgetView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ErrataView {
    pub version: u32,
    /// 目録の訂正の行の数（受け継いだ行を含む）。
    pub corrections: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct IanaDiff {
    pub name: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
    pub changed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct IanaView {
    pub diffs: Vec<IanaDiff>,
    /// 採った時に書いた原稿のファイル。
    pub written: Vec<String>,
}

/// 更新の案内の配布物1つ（`platforms` の名と、`dir` の中のファイルの名。`.sig` は `<file>.sig`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ArtifactRef {
    pub platform: String,
    pub file: String,
}

fn ws() -> Result<Workspace, Event> {
    Workspace::open(&OperatorConfig::load().clone_dir()?)
}

fn soft(path: Option<&PathBuf>, password: &Secret<String>) -> Result<Arc<dyn BundleSigner>, Event> {
    let p = path.ok_or_else(|| upd(6))?;
    Ok(Arc::new(SoftSigner::new(&KeyFile::load(
        p,
        password.expose(),
    )?)))
}

/// 包みの署名者：feature `piv` で `soft_key` が無ければトークン（`secret` は PIN）、他は `soft_key` の鍵のファイル（`secret` は
/// 合言葉。開発・試験の代わり）。委任 `reference` の鍵はトークンなので、設定の他の役割の鍵（オフラインの鍵）では代えない
/// （無ければ UPD-006。CLI の `--soft-key` と同じ）。
fn bundle_signer(
    cfg: &OperatorConfig,
    soft_key: Option<&PathBuf>,
    secret: &Secret<String>,
) -> Result<Arc<dyn BundleSigner>, Event> {
    #[cfg(feature = "piv")]
    if soft_key.is_none() {
        let serial = cfg.token_serial[match cfg.token {
            crate::config::TokenChoice::Primary => 0,
            crate::config::TokenChoice::Backup => 1,
        }];
        return Ok(Arc::new(crate::signer::piv::PivSigner::open(
            serial,
            secret.expose(),
        )?));
    }
    let _ = cfg;
    soft(soft_key, secret)
}

/// トークンの公開鍵のファイル（SPKI の PEM）。ECDSA P-256（PIV の 9c）のほか、Ed25519 の SPKI（RFC 8410）も読む：
/// 鍵のファイルの鍵を開発と試験でトークンの代わりに委任・root に置く（包みの `--soft-key` と同じ考え。決め33）。
fn token_keys(paths: &[PathBuf]) -> Result<Vec<core_ref::SignerKey>, Event> {
    paths
        .iter()
        .map(|p| {
            let pem = std::fs::read_to_string(p).map_err(|_| r#ref(15))?;
            Ok(match crate::signer::ed25519_from_spki_pem(&pem) {
                Some(k) => core_ref::SignerKey::Ed25519(k.to_vec()),
                None => core_ref::SignerKey::EcdsaP256Pem(pem),
            })
        })
        .collect()
}

struct Keys {
    set: RoleKeySet,
    offline: Arc<dyn BundleSigner>,
}

fn role_keys(
    cfg: &OperatorConfig,
    token_pub: &[PathBuf],
    password: &Secret<String>,
) -> Result<Keys, Event> {
    let offline = soft(cfg.offline_key.as_ref(), password)?;
    let online = soft(cfg.online_key.as_ref(), password)?;
    let set = RoleKeySet::standard(
        offline.public_key(),
        token_keys(token_pub)?,
        online.public_key(),
    );
    Ok(Keys { set, offline })
}

// ---- 設定と鍵

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn get_config() -> OperatorConfig {
    OperatorConfig::load()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn set_config(config: OperatorConfig) -> Result<(), Event> {
    config.save()
}

/// 鍵のファイルを作る。既にあれば `force` の時だけ置き換える（STO-011。決め21）。戻りは公開鍵（tauri の形）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn keygen(
    out: PathBuf,
    password: String,
    comment: String,
    force: bool,
) -> Result<String, Event> {
    let password = Secret::new(password);
    let k = KeyFile::generate()?;
    k.save(&out, password.expose(), &comment, force)?;
    Ok(k.public().to_tauri_string())
}

// ---- M-01 参照情報

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn validate() -> Result<Vec<IssueView>, Event> {
    Ok(Editor::validate(&ws()?, &Schema::new())?
        .into_iter()
        .map(|i| IssueView {
            file: i.file,
            what: i.what,
        })
        .collect())
}

/// 原稿のファイルの一覧（決め24）。dot ファイルと README は出さない。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn source_files() -> Result<Vec<SourceFile>, Event> {
    let w = ws()?;
    Ok(list_files(&w.src())
        .into_iter()
        .filter_map(|path| {
            let kind = match classify(&path) {
                Kind::Table(_) => SourceKind::Table,
                Kind::Markdown => SourceKind::Markdown,
                Kind::Raw => SourceKind::Verbatim,
                Kind::Unknown => SourceKind::Unknown,
                Kind::Skip => return None,
            };
            Some(SourceFile { path, kind })
        })
        .collect())
}

/// 表の原稿（YAML）をそのまま値で（`schema` は補わない。決め24）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn read_table(path: String) -> Result<TableDoc, Event> {
    let w = ws()?;
    if !matches!(classify(&path), Kind::Table(_)) {
        return Err(r#ref(13));
    }
    let bytes = std::fs::read(w.src_file(&path)?).map_err(|_| r#ref(13))?;
    let value = serde_yaml::from_slice(&bytes).map_err(|_| r#ref(13))?;
    Ok(TableDoc { value })
}

/// 長い文の前書きと本文（決め24）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn read_text(path: String) -> Result<TextDoc, Event> {
    let w = ws()?;
    if !matches!(classify(&path), Kind::Markdown) {
        return Err(r#ref(13));
    }
    let text = std::fs::read_to_string(w.src_file(&path)?).map_err(|_| r#ref(13))?;
    let body = core_ref::bundle::parse_front_matter(&text).body;
    let front_len = text.len() - body.len();
    Ok(TextDoc {
        front: text[..front_len].to_string(),
        body: body.to_string(),
        fields: crate::editor::front_fields(&text),
    })
}

/// 前書きを項目の並びのとおりに書き直す（本文は今のまま。段1設計 決め28）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn edit_front(path: String, fields: Vec<(String, String)>) -> Result<(), Event> {
    Editor::edit_front(&ws()?, &path, &fields)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn edit_table(
    path: String,
    row: String,
    field: String,
    lang: Option<String>,
    value: String,
) -> Result<(), Event> {
    Editor::edit_table(&ws()?, &path, &row, &field, lang.as_deref(), &value)
}

/// 表に1行を足す（行は YAML の写像。`id`・`L`・`url` のどれかが要る。段1設計 決め34）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn add_table_row(path: String, row: String) -> Result<(), Event> {
    Editor::add_row(&ws()?, &path, &row)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn edit_text(path: String, body: String) -> Result<(), Event> {
    Editor::edit_text(&ws()?, &path, &body)
}

/// 包みを作って委任 `reference` に署名する（`secret` は PIN か合言葉。`soft_key` は鍵のファイルで代える時）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn build(
    secret: String,
    soft_key: Option<PathBuf>,
    issued_at: Option<String>,
) -> Result<BuildView, Event> {
    let secret = Secret::new(secret);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let signer = bundle_signer(&cfg, soft_key.as_ref(), &secret)?;
    let at = issued_at.unwrap_or_else(crate::now_rfc3339);
    let r = BundleBuilder::build(&w, &Schema::new(), signer, &at, Vec::new())?;
    Ok(BuildView {
        version: r.out.version,
        previous: r.previous,
        added: r.diff.added,
        removed: r.diff.removed,
        changed: r.diff.changed,
        warnings: r
            .warnings
            .into_iter()
            .map(|w| BudgetView {
                path: w.path,
                used: w.used,
                budget: w.budget,
            })
            .collect(),
    })
}

/// 訂正の印（第8章 3.4。行の確かめは REF-017）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn errata(
    secret: String,
    file: String,
    since: u32,
    reason: Text3,
    soft_key: Option<PathBuf>,
) -> Result<ErrataView, Event> {
    let secret = Secret::new(secret);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let signer = bundle_signer(&cfg, soft_key.as_ref(), &secret)?;
    let r = BundleBuilder::mark_errata(
        &w,
        signer,
        &crate::now_rfc3339(),
        vec![ErrataItem {
            file,
            since,
            reason,
        }],
    )?;
    Ok(ErrataView {
        version: r.out.version,
        corrections: r.out.index.corrections.len() as u32,
    })
}

/// IANA の RDAP のブートストラップの差分（`accept` なら原稿に置く）。`app_version` は取得の見出しの版で、無ければ本 crate の版。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn iana(accept: bool, app_version: Option<String>) -> Result<IanaView, Event> {
    let w = ws()?;
    let version = app_version.unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
    let http = core_net::http::Http::new(&version)?;
    let fetched = IanaBootstrap::fetch(&http, &version)?;
    let diffs = IanaBootstrap::diff(&w, &fetched)
        .into_iter()
        .map(|(name, d)| IanaDiff {
            name,
            added: d.added,
            removed: d.removed,
            changed: d.changed,
        })
        .collect();
    let written = if accept {
        IanaBootstrap::accept(&w, &fetched)?
    } else {
        Vec::new()
    };
    Ok(IanaView { diffs, written })
}

/// 原稿と `site/` を add してコミット（電子署名は `sign`）。push と引き込みの要求は任意。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn commit(message: String, sign: bool, push: bool, pr: bool) -> Result<String, Event> {
    Publisher::commit_and_pr(&ws()?, &message, GitOptions { sign, push, pr })
}

// ---- M-02 リリースの電子署名

/// root の初版（第9章 4.3。オフラインの鍵とトークンの公開鍵）。戻りは書いたファイルの名。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn tuf_init(token_pub: Vec<PathBuf>, password: String) -> Result<String, Event> {
    let password = Secret::new(password);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let k = role_keys(&cfg, &token_pub, &password)?;
    TufRepo::new(w.tuf_dir()).init_root(&k.set, &[k.offline], Expiry::default().root)?;
    Ok("1.root.json".to_string())
}

/// root の入れ替え（前の版の鍵と新しい版の鍵の両方のしきい値で署名。第1章 18.3 の4）。署名者は設定のオフラインの
/// 鍵と、あれば `cosign`。`new_chain` は root の鍵を両方失った時の新しい連なり（新しい鍵だけ。段1設計 決め33）。
/// 戻りは書いた root の版。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn tuf_rotate(
    token_pub: Vec<PathBuf>,
    password: String,
    cosign: Option<Cosign>,
    new_chain: bool,
) -> Result<u32, Event> {
    let password = Secret::new(password);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let k = role_keys(&cfg, &token_pub, &password)?;
    let mut signers = vec![k.offline];
    if let Some(c) = cosign {
        signers.push(bundle_signer(
            &cfg,
            c.soft_key.as_ref(),
            &Secret::new(c.secret),
        )?);
    }
    let repo = TufRepo::new(w.tuf_dir());
    if new_chain {
        repo.new_chain_root(&k.set, &signers, Expiry::default().root)?;
    } else {
        repo.rotate_root(&k.set, &signers, Expiry::default().root)?;
    }
    Ok(role_version(repo.latest("root").unwrap_or(0)))
}

/// 役割の版を線上の数に（specta は 64 ビットの数を出さない。版は1から上げるだけで 2^32 に届かない）。
fn role_version(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}

/// 最上位の targets（委任し直し）。戻りは版。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn tuf_targets(token_pub: Vec<PathBuf>, password: String) -> Result<u32, Event> {
    let password = Secret::new(password);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let k = role_keys(&cfg, &token_pub, &password)?;
    TufRepo::new(w.tuf_dir())
        .sign_targets(&k.set, &[k.offline], Expiry::default().targets)
        .map(role_version)
}

/// 委任 `release`（配布物のハッシュと大きさ）。戻りは版。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn tuf_release(
    password: String,
    dist: Vec<PathBuf>,
    version: String,
    minimum_version: Option<String>,
) -> Result<u32, Event> {
    let password = Secret::new(password);
    let cfg = OperatorConfig::load();
    let w = ws()?;
    let offline = soft(cfg.offline_key.as_ref(), &password)?;
    let targets: Vec<ReleaseTarget> = dist
        .iter()
        .map(|p| ReleaseTarget::from_file(p, &version, minimum_version.as_deref()))
        .collect::<Result<_, _>>()?;
    TufRepo::new(w.tuf_dir())
        .sign_release(&[offline], Expiry::default().release, &targets)
        .map(role_version)
}

/// `SHA256SUMS` と配布物のフォルダーを照らす（UPD-008）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn verify_hashes(dir: PathBuf, sums: PathBuf) -> Result<Vec<String>, Event> {
    let text = std::fs::read_to_string(&sums).map_err(|_| upd(8))?;
    ReleaseSigner::verify_hashes(&dir, &text)
}

/// 更新の電子署名（`<配布物>.sig` を書き、中身を返す）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn sign_update(password: String, artifact: PathBuf, version: String) -> Result<String, Event> {
    let password = Secret::new(password);
    let cfg = OperatorConfig::load();
    let key = KeyFile::load(
        cfg.update_key.as_ref().ok_or_else(|| upd(6))?,
        password.expose(),
    )?;
    let unix = time::OffsetDateTime::now_utc().unix_timestamp();
    ReleaseSigner::sign_update(&key, &artifact, &version, unix)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn app_tar(app: PathBuf, out: PathBuf) -> Result<String, Event> {
    ReleaseSigner::make_app_tar_gz(&app, &out).map(|p| p.display().to_string())
}

/// 更新の案内の対を書く（決め20・23・29）：GitHub 用は `site/` の下の `core_ref::update::manifest_path`（版の流れの道。
/// プレビュー版を公式の案内に載せない。第9章 5.1）、ミラー用は `site/update/mirror/` の下の同じ道（写しの道具
/// `update site/update/mirror` がミラーの `update/` へ写す）。`.sig` は `dir` の `<file>.sig`。戻りは GitHub 用のフォルダー。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn update_json(
    version: String,
    notes: String,
    github_base: String,
    mirror_base: String,
    artifacts: Vec<ArtifactRef>,
    dir: PathBuf,
) -> Result<String, Event> {
    let w = ws()?;
    let schema = Schema::new();
    let gh = url::Url::parse(&github_base).map_err(|_| r#ref(8))?;
    let mirror = url::Url::parse(&mirror_base).map_err(|_| r#ref(8))?;
    let mut arts = Vec::new();
    for a in artifacts {
        let sig =
            std::fs::read_to_string(dir.join(format!("{}.sig", a.file))).map_err(|_| r#ref(8))?;
        arts.push((a.platform, a.file, sig.trim().to_string()));
    }
    let (gh_json, mirror_json) = ReleaseSigner::make_update_json_pair(
        &schema,
        &version,
        notes.trim(),
        &crate::now_rfc3339(),
        &gh,
        &mirror,
        &arts,
    )?;
    let v = semver::Version::parse(&version).map_err(|_| r#ref(8))?;
    let rel = Path::new(core_ref::update::manifest_path(&v));
    let gh_file = w.site().join(rel);
    let mirror_file = w
        .update_dir()
        .join("mirror")
        .join(rel.strip_prefix("update").map_err(|_| r#ref(14))?);
    for f in [&gh_file, &mirror_file] {
        std::fs::create_dir_all(f.parent().ok_or_else(|| r#ref(14))?).map_err(|_| r#ref(14))?;
    }
    schema.write_record(&gh_file, UPDATE_SCHEMA, &gh_json)?;
    schema.write_record(&mirror_file, UPDATE_SCHEMA, &mirror_json)?;
    Ok(gh_file
        .parent()
        .ok_or_else(|| r#ref(14))?
        .display()
        .to_string())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn usb_export(src: PathBuf, dest: PathBuf) -> Result<String, Event> {
    Publisher::export_usb(&src, &dest).map(|p| p.display().to_string())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn usb_verify(dir: PathBuf) -> Result<Vec<String>, Event> {
    Publisher::verify_usb(&dir)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn usb_clear(dir: PathBuf) -> Result<(), Event> {
    Publisher::clear_usb(&dir)
}
