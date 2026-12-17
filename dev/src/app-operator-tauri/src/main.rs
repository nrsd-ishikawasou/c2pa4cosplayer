// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! app-operator-tauri：運営者ツールの画面の殻（M-01・M-02。第1章 19）。本体は app-operator の `commands`（CLI と同じ関数）で、
//! 殻は1命令1関数の包みだけ。画面は `ui/operator`（app-operator の段1設計 決め15）。
//! 命令は全部 async で、本体は主スレッドの外で走らせる（署名・包みの作成・IANA の取得・git は数秒かかり、tauri の同期の
//! 命令は主スレッドで走って窓が止まる。決め16）。失敗は全体実装設計書 5.3 の `{ number, args }`（`OpError`）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;

use app_operator::commands::{
    self, ArtifactRef, BuildView, ErrataView, IanaView, IssueView, OpError, SourceFile, TableDoc,
    TextDoc,
};
use app_operator::config::OperatorConfig;
use core_common::error::Event;
use core_ref::Text3;

type R<T> = Result<T, OpError>;

async fn off<T: Send + 'static>(f: impl FnOnce() -> Result<T, Event> + Send + 'static) -> R<T> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .unwrap_or_else(|_| Err(Event::new(core_common::error::Category::REF, 0)))
        .map_err(OpError::from)
}

#[tauri::command]
async fn get_config() -> R<OperatorConfig> {
    off(|| Ok(commands::get_config())).await
}

#[tauri::command]
async fn set_config(config: OperatorConfig) -> R<()> {
    off(move || commands::set_config(config)).await
}

#[tauri::command]
async fn keygen(out: PathBuf, password: String, comment: String, force: bool) -> R<String> {
    off(move || commands::keygen(out, password, comment, force)).await
}

#[tauri::command]
async fn validate() -> R<Vec<IssueView>> {
    off(commands::validate).await
}

#[tauri::command]
async fn source_files() -> R<Vec<SourceFile>> {
    off(commands::source_files).await
}

#[tauri::command]
async fn read_table(path: String) -> R<TableDoc> {
    off(move || commands::read_table(path)).await
}

#[tauri::command]
async fn read_text(path: String) -> R<TextDoc> {
    off(move || commands::read_text(path)).await
}

#[tauri::command]
async fn edit_table(
    path: String,
    row: String,
    field: String,
    lang: Option<String>,
    value: String,
) -> R<()> {
    off(move || commands::edit_table(path, row, field, lang, value)).await
}

#[tauri::command]
async fn add_table_row(path: String, row: String) -> R<()> {
    off(move || commands::add_table_row(path, row)).await
}

#[tauri::command]
async fn edit_text(path: String, body: String) -> R<()> {
    off(move || commands::edit_text(path, body)).await
}

/// 前書きの項目を書き直す（M-01。app-operator の段1設計 決め28）。
#[tauri::command]
async fn edit_front(path: String, fields: Vec<(String, String)>) -> R<()> {
    off(move || commands::edit_front(path, fields)).await
}

#[tauri::command]
async fn build(
    secret: String,
    soft_key: Option<PathBuf>,
    issued_at: Option<String>,
) -> R<BuildView> {
    off(move || commands::build(secret, soft_key, issued_at)).await
}

#[tauri::command]
async fn errata(
    secret: String,
    file: String,
    since: u32,
    reason: Text3,
    soft_key: Option<PathBuf>,
) -> R<ErrataView> {
    off(move || commands::errata(secret, file, since, reason, soft_key)).await
}

#[tauri::command]
async fn iana(accept: bool, app_version: Option<String>) -> R<IanaView> {
    off(move || commands::iana(accept, app_version)).await
}

#[tauri::command]
async fn commit(message: String, sign: bool, push: bool, pr: bool) -> R<String> {
    off(move || commands::commit(message, sign, push, pr)).await
}

#[tauri::command]
async fn tuf_init(token_pub: Vec<PathBuf>, password: String) -> R<String> {
    off(move || commands::tuf_init(token_pub, password)).await
}

#[tauri::command]
async fn tuf_rotate(
    token_pub: Vec<PathBuf>,
    password: String,
    cosign: Option<commands::Cosign>,
    new_chain: bool,
) -> R<u32> {
    off(move || commands::tuf_rotate(token_pub, password, cosign, new_chain)).await
}

#[tauri::command]
async fn tuf_targets(token_pub: Vec<PathBuf>, password: String) -> R<u32> {
    off(move || commands::tuf_targets(token_pub, password)).await
}

#[tauri::command]
async fn tuf_release(
    password: String,
    dist: Vec<PathBuf>,
    version: String,
    minimum_version: Option<String>,
) -> R<u32> {
    off(move || commands::tuf_release(password, dist, version, minimum_version)).await
}

#[tauri::command]
async fn verify_hashes(dir: PathBuf, sums: PathBuf) -> R<Vec<String>> {
    off(move || commands::verify_hashes(dir, sums)).await
}

#[tauri::command]
async fn sign_update(password: String, artifact: PathBuf, version: String) -> R<String> {
    off(move || commands::sign_update(password, artifact, version)).await
}

#[tauri::command]
async fn app_tar(app: PathBuf, out: PathBuf) -> R<String> {
    off(move || commands::app_tar(app, out)).await
}

#[tauri::command]
async fn update_json(
    version: String,
    notes: String,
    github_base: String,
    mirror_base: String,
    artifacts: Vec<ArtifactRef>,
    dir: PathBuf,
) -> R<String> {
    off(move || commands::update_json(version, notes, github_base, mirror_base, artifacts, dir))
        .await
}

#[tauri::command]
async fn usb_export(src: PathBuf, dest: PathBuf) -> R<String> {
    off(move || commands::usb_export(src, dest)).await
}

#[tauri::command]
async fn usb_verify(dir: PathBuf) -> R<Vec<String>> {
    off(move || commands::usb_verify(dir)).await
}

#[tauri::command]
async fn usb_clear(dir: PathBuf) -> R<()> {
    off(move || commands::usb_clear(dir)).await
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_config,
            set_config,
            keygen,
            validate,
            source_files,
            read_table,
            read_text,
            edit_table,
            add_table_row,
            edit_text,
            edit_front,
            build,
            errata,
            iana,
            commit,
            tuf_init,
            tuf_rotate,
            tuf_targets,
            tuf_release,
            verify_hashes,
            sign_update,
            app_tar,
            update_json,
            usb_export,
            usb_verify,
            usb_clear
        ])
        .run(tauri::generate_context!())
        .expect("operator ui");
}
