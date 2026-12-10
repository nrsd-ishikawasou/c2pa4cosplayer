// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! app-operator-tauri：運営者ツールの画面の殻（M-01・M-02）。本体は app-operator の library。命令は薄い包みだけ。
//! この crate は webkit2gtk-4.1・gtk3 のある機械で組む（組めない機械では未確認として残す）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::sync::Arc;

use app_operator::builder::{BundleBuilder, ErrataItem};
use app_operator::config::OperatorConfig;
use app_operator::editor::Editor;
use app_operator::iana::IanaBootstrap;
use app_operator::keyfile::KeyFile;
use app_operator::publisher::{GitOptions, Publisher};
use app_operator::release::ReleaseSigner;
use app_operator::signer::SoftSigner;
use app_operator::tuf::{Expiry, ReleaseTarget, TufRepo};
use app_operator::workspace::Workspace;
use core_common::error::Event;
use core_ref::BundleSigner;
use core_store::schema::Schema;
use serde_json::{json, Value};

type R<T> = Result<T, String>;

fn e(ev: Event) -> String {
    ev.number_text()
}

fn ws() -> R<Workspace> {
    Workspace::open(&OperatorConfig::load().clone_dir().map_err(e)?).map_err(e)
}

/// 包みの署名者：feature piv ならトークン、無ければ鍵のファイル（`offline_key` を代用）。
fn bundle_signer(password: &str) -> R<Arc<dyn BundleSigner>> {
    let cfg = OperatorConfig::load();
    #[cfg(feature = "piv")]
    {
        let serial = cfg.token_serial[match cfg.token {
            app_operator::config::TokenChoice::Primary => 0,
            app_operator::config::TokenChoice::Backup => 1,
        }];
        return Ok(Arc::new(
            app_operator::signer::piv::PivSigner::open(serial, password).map_err(e)?,
        ));
    }
    #[cfg(not(feature = "piv"))]
    {
        let p = cfg.offline_key.ok_or_else(|| "UPD-006".to_string())?;
        Ok(Arc::new(SoftSigner::new(&KeyFile::load(&p, password).map_err(e)?)))
    }
}

#[tauri::command]
fn get_config() -> Value {
    serde_json::to_value(OperatorConfig::load()).unwrap_or_default()
}

#[tauri::command]
fn set_config(config: Value) -> R<()> {
    let c: OperatorConfig = serde_json::from_value(config).map_err(|x| x.to_string())?;
    c.save().map_err(e)
}

#[tauri::command]
fn validate() -> R<Value> {
    let issues = Editor::validate(&ws()?, &Schema::new()).map_err(e)?;
    Ok(json!(issues
        .iter()
        .map(|i| json!({ "file": i.file, "what": i.what }))
        .collect::<Vec<_>>()))
}

#[tauri::command]
fn edit_table(file: String, row: String, field: String, lang: Option<String>, value: String) -> R<()> {
    Editor::edit_table(&ws()?, &file, &row, &field, lang.as_deref(), &value).map_err(e)
}

#[tauri::command]
fn edit_text(file: String, body: String) -> R<()> {
    Editor::edit_text(&ws()?, &file, &body).map_err(e)
}

#[tauri::command]
fn build_bundle(pin: String) -> R<Value> {
    let w = ws()?;
    let r = BundleBuilder::build(&w, &Schema::new(), bundle_signer(&pin)?, &app_operator::now_rfc3339(), Vec::new())
        .map_err(e)?;
    Ok(json!({
        "version": r.out.version,
        "previous": r.previous,
        "added": r.diff.added, "removed": r.diff.removed, "changed": r.diff.changed,
        "warnings": r.warnings.iter().map(|w| json!({"path": w.path, "used": w.used, "budget": w.budget})).collect::<Vec<_>>(),
    }))
}

#[tauri::command]
fn mark_errata(pin: String, file: String, since: u32, ja: String, zh: String, en: String) -> R<u32> {
    let w = ws()?;
    let r = BundleBuilder::mark_errata(
        &w,
        bundle_signer(&pin)?,
        &app_operator::now_rfc3339(),
        vec![ErrataItem {
            file,
            since,
            reason: core_ref::Text3 { ja, zh, en },
        }],
    )
    .map_err(e)?;
    Ok(r.out.version)
}

#[tauri::command]
fn iana_fetch(accept: bool) -> R<Value> {
    let w = ws()?;
    let http = core_net::http::Http::new(env!("CARGO_PKG_VERSION")).map_err(e)?;
    let fetched = IanaBootstrap::fetch(&http, env!("CARGO_PKG_VERSION")).map_err(e)?;
    let diff = IanaBootstrap::diff(&w, &fetched);
    let written = if accept {
        IanaBootstrap::accept(&w, &fetched).map_err(e)?
    } else {
        Vec::new()
    };
    Ok(json!({
        "diff": diff.iter().map(|(n, d)| json!({"name": n, "added": d.added, "removed": d.removed, "changed": d.changed})).collect::<Vec<_>>(),
        "written": written,
    }))
}

#[tauri::command]
fn tuf_release(password: String, dist: Vec<PathBuf>, version: String, minimum_version: Option<String>) -> R<u64> {
    let w = ws()?;
    let cfg = OperatorConfig::load();
    let key = KeyFile::load(&cfg.offline_key.ok_or_else(|| "UPD-006".to_string())?, &password).map_err(e)?;
    let signer: Arc<dyn BundleSigner> = Arc::new(SoftSigner::new(&key));
    let targets: Vec<ReleaseTarget> = dist
        .iter()
        .map(|p| ReleaseTarget::from_file(p, &version, minimum_version.as_deref()))
        .collect::<Result<_, _>>()
        .map_err(e)?;
    TufRepo::new(w.tuf_dir())
        .sign_release(&[signer], Expiry::default().release, &targets)
        .map_err(e)
}

#[tauri::command]
fn verify_hashes(dir: PathBuf, sums: String) -> R<Vec<String>> {
    ReleaseSigner::verify_hashes(&dir, &sums).map_err(e)
}

#[tauri::command]
fn sign_update(password: String, artifact: PathBuf, version: String) -> R<String> {
    let cfg = OperatorConfig::load();
    let key = KeyFile::load(&cfg.update_key.ok_or_else(|| "UPD-006".to_string())?, &password).map_err(e)?;
    let unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    ReleaseSigner::sign_update(&key, &artifact, &version, unix).map_err(e)
}

#[tauri::command]
fn app_tar(app: PathBuf, out: PathBuf) -> R<String> {
    ReleaseSigner::make_app_tar_gz(&app, &out)
        .map(|p| p.display().to_string())
        .map_err(e)
}

#[tauri::command]
fn usb_export(src: PathBuf, dest: PathBuf) -> R<String> {
    Publisher::export_usb(&src, &dest)
        .map(|p| p.display().to_string())
        .map_err(e)
}

#[tauri::command]
fn usb_verify(dir: PathBuf) -> R<Vec<String>> {
    Publisher::verify_usb(&dir).map_err(e)
}

#[tauri::command]
fn usb_clear(dir: PathBuf) -> R<()> {
    Publisher::clear_usb(&dir).map_err(e)
}

#[tauri::command]
fn commit(message: String, push: bool, pr: bool) -> R<String> {
    Publisher::commit_and_pr(&ws()?, &message, GitOptions { sign: true, push, pr }).map_err(e)
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            validate,
            edit_table,
            edit_text,
            build_bundle,
            mark_errata,
            iana_fetch,
            tuf_release,
            verify_hashes,
            sign_update,
            app_tar,
            usb_export,
            usb_verify,
            usb_clear,
            commit
        ])
        .run(tauri::generate_context!())
        .expect("operator ui");
}
