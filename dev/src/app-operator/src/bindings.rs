// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 運営者ツールの画面の型の生成（段1設計 決め14・25。全体実装設計書 5.1 の境界の型の一本化）。feature `bindings` の下だけ。
//! `generate` が `ui/operator/src/lib/bindings.ts` の中身を返し、binary `gen-operator-bindings` と試験 `operator_bindings_up_to_date`
//! が使う。描く部分は core-common の `specta::gen`（app-client の生成と同じ物）。

use core_common::specta::gen;
use specta::{Format, Types};
use specta_serde::PhasesFormat;

/// 書く先（リポジトリの根からの相対）。
pub const OUT: &str = "ui/operator/src/lib/bindings.ts";

/// 全命令（殻 app-operator-tauri の `generate_handler!` と同じ集合。画面に出さない CI の `tuf-online` と開発の `dev-bundle` は持たない）。
fn collect(types: &mut Types) -> Vec<specta::datatype::Function> {
    specta::function::collect_functions![
        crate::commands::get_config,
        crate::commands::set_config,
        crate::commands::keygen,
        crate::commands::validate,
        crate::commands::source_files,
        crate::commands::read_table,
        crate::commands::read_text,
        crate::commands::edit_table,
        crate::commands::add_table_row,
        crate::commands::edit_text,
        crate::commands::edit_front,
        crate::commands::build,
        crate::commands::errata,
        crate::commands::iana,
        crate::commands::commit,
        crate::commands::tuf_init,
        crate::commands::tuf_rotate,
        crate::commands::tuf_targets,
        crate::commands::tuf_release,
        crate::commands::verify_hashes,
        crate::commands::sign_update,
        crate::commands::app_tar,
        crate::commands::update_json,
        crate::commands::usb_export,
        crate::commands::usb_verify,
        crate::commands::usb_clear
    ](types)
}

pub fn generate() -> Result<String, String> {
    let mut types = Types::default();
    let fns = collect(&mut types);
    types.register_mut::<crate::commands::OpError>();
    types.iter_mut(|ndt| {
        if let Some(ty) = ndt.ty.as_mut() {
            gen::floats_to_number(ty);
        }
    });
    let mapped: Types = PhasesFormat
        .map_types(&types)
        .map_err(|e| e.to_string())?
        .into_owned();
    let header = format!(
        "// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)\n//\n// SPDX-License-{}: Apache-2.0\n\n// 生成物。手で直さない（app-operator の gen-operator-bindings。段1設計 決め14）。\nimport {{ getInvoke }} from './runtime';\n",
        "Identifier" // reuse lint が本ファイルを見出しと読まないよう字句を割る（CLAUDE.local.md 8.7）
    );
    let ts = gen::types_ts(&types, header)?;
    let mut lines = String::new();
    for f in gen::functions(&fns, &mapped)? {
        lines.push_str(&gen::command_line(&f));
    }
    Ok(format!("{ts}\n\nexport const commands = {{\n{lines}}};\n"))
}
