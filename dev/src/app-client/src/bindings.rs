// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 境界の型の生成（全体実装設計書 第17稿 5.1。段1設計 20）。feature `bindings` の下だけ。
//! `generate` が `bindings.ts`・`commands.json`・`screens.json` の中身を返し、binary `gen-bindings` と試験 `bindings_up_to_date` が使う。

use std::borrow::Cow;

use specta::datatype::{DataType, Fields};
use specta::{Format, Types};
use specta_serde::{Phase, PhasesFormat};
use specta_typescript::Typescript;

use crate::guard::{group_of, Guard, SCREEN_STATES};

pub struct Generated {
    pub bindings_ts: String,
    pub commands_json: String,
    pub screens_json: String,
}

/// 全命令（app-tauri の `generate_handler!` と同じ集合。殻の包みとの一致は `tools/tests/test_bridges.py`）。
fn collect(types: &mut Types) -> Vec<specta::datatype::Function> {
    specta::function::collect_functions![
        crate::commands::backup::backup_destinations,
        crate::commands::backup::add_destination,
        crate::commands::backup::remove_destination,
        crate::commands::backup::check_passphrase,
        crate::commands::backup::set_backup_options,
        crate::commands::backup::create_backup,
        crate::commands::backup::set_backup_schedule,
        crate::commands::backup::emergency_kit,
        crate::commands::backup::restore_backup,
        crate::commands::backup::decode_recovery_qr,
        crate::commands::backup::open_as_successor,
        crate::commands::backup::open_successor_window,
        crate::commands::backup::list_successors,
        crate::commands::backup::remove_successor,
        crate::commands::backup::unlock_backup_key,
        crate::commands::backup::recreate_recovery_key,
        crate::commands::backup::cancel_backup,
        crate::commands::cases::normalize_url,
        crate::commands::cases::match_image,
        crate::commands::cases::import_capture,
        crate::commands::cases::register_case,
        crate::commands::cases::cancel_register,
        crate::commands::cases::tsa_accounts,
        crate::commands::cases::list_cases,
        crate::commands::cases::case_detail,
        crate::commands::cases::check_now,
        crate::commands::cases::record_status,
        crate::commands::cases::export_bundle,
        crate::commands::cases::withdraw_case,
        crate::commands::cases::case_deadlines,
        crate::commands::cases::export_ics,
        crate::commands::editor::templates_list,
        crate::commands::editor::templates_create,
        crate::commands::editor::templates_duplicate,
        crate::commands::editor::templates_rename,
        crate::commands::editor::templates_delete,
        crate::commands::editor::templates_reorder,
        crate::commands::editor::templates_export,
        crate::commands::editor::templates_import,
        crate::commands::editor::open_edit,
        crate::commands::editor::preview,
        crate::commands::editor::apply_edit,
        crate::commands::editor::apply_edits,
        crate::commands::editor::grid_thumbnail,
        crate::commands::editor::save_from_session,
        crate::commands::editor::undo,
        crate::commands::editor::redo,
        crate::commands::editor::history,
        crate::commands::editor::goto,
        crate::commands::editor::import_layer_image,
        crate::commands::editor::import_font,
        crate::commands::editor::missing_glyphs,
        crate::commands::editor::set_sample_photo,
        crate::commands::editor::save_template,
        crate::commands::exporting::probe_photos,
        crate::commands::exporting::list_presets,
        crate::commands::exporting::create_session,
        crate::commands::exporting::open_session,
        crate::commands::exporting::session_grid,
        crate::commands::exporting::auto_place_all,
        crate::commands::exporting::cancel_auto_place,
        crate::commands::exporting::relink_photo,
        crate::commands::exporting::relink_folder,
        crate::commands::exporting::remove_photo,
        crate::commands::exporting::photo_extensions,
        crate::commands::exporting::bulk_edit,
        crate::commands::exporting::adopt_template_version,
        crate::commands::exporting::get_scope_options,
        crate::commands::exporting::available_countries,
        crate::commands::exporting::set_scope,
        crate::commands::exporting::preview_enclosure,
        crate::commands::exporting::precheck,
        crate::commands::exporting::start_export,
        crate::commands::exporting::cancel_export,
        crate::commands::exporting::export_result,
        crate::commands::exporting::platform_residual,
        crate::commands::exporting::open_output_folder,
        crate::commands::grants::list_grants,
        crate::commands::grants::create_grant,
        crate::commands::grants::create_revoke,
        crate::commands::grants::co_rights_draft,
        crate::commands::grants::co_rights_countersign,
        crate::commands::grants::import_grant,
        crate::commands::grants::renewals_due,
        crate::commands::grants::renew_grant,
        crate::commands::grants::usable_grants,
        crate::commands::grants::send_document,
        crate::commands::grants::contact_qr,
        crate::commands::grants::contact_passphrase,
        crate::commands::grants::add_contact,
        crate::commands::grants::safety_number,
        crate::commands::grants::confirm_contact,
        crate::commands::grants::peers,
        crate::commands::grants::remove_contact,
        crate::commands::grants::send_template,
        crate::commands::guidance::guidance_options,
        crate::commands::guidance::guidance_draft,
        crate::commands::guidance::record_filing,
        crate::commands::guidance::references,
        crate::commands::guidance::operator_steps,
        crate::commands::home::home_summary,
        crate::commands::home::recover_after_crash,
        crate::commands::home::pending_timestamps,
        crate::commands::home::session_rename,
        crate::commands::home::session_delete,
        crate::commands::identity::validate_identity_input,
        crate::commands::identity::identity_draft_save,
        crate::commands::identity::identity_draft_load,
        crate::commands::identity::create_identity,
        crate::commands::identity::keystore_status,
        crate::commands::identity::set_keystore_passphrase,
        crate::commands::identity::unlock_keystore,
        crate::commands::identity::notice_code,
        crate::commands::identity::notice_texts,
        crate::commands::identity_status::identity_status,
        crate::commands::identity_status::update_identity,
        crate::commands::identity_status::rotate_root,
        crate::commands::identity_status::identity_history,
        crate::commands::identity_status::add_past_root_from_image,
        crate::commands::notices::notices,
        crate::commands::notices::mark_read,
        crate::commands::notices::help,
        crate::commands::notices::compose_feedback,
        crate::commands::notices::open_mailto,
        crate::commands::notices::crash_reports,
        crate::commands::notices::send_crash_report,
        crate::commands::notices::about,
        crate::commands::notices::licenses,
        crate::commands::notices::terms_full,
        crate::commands::os::open_url,
        crate::commands::os::pick_files,
        crate::commands::os::pick_folder,
        crate::commands::os::pick_folder_from,
        crate::commands::os::dropped,
        crate::commands::settings::get_settings,
        crate::commands::settings::set_setting,
        crate::commands::settings::open_log_dir,
        crate::commands::settings::device_link_qr,
        crate::commands::settings::link_device,
        crate::commands::settings::devices,
        crate::commands::settings::remove_device,
        crate::commands::settings::portable_kit,
        crate::commands::settings::import_update_file,
        crate::commands::settings::import_reference_file,
        crate::commands::settings::set_tsa_account,
        crate::commands::settings::remove_tsa_account,
        crate::commands::settings::retention_notice,
        crate::commands::settings::wipe_device,
        crate::commands::settings::consent,
        crate::commands::settings::verify_os_password,
        crate::commands::startup::webview_info,
        crate::commands::startup::get_startup_state,
        crate::commands::startup::set_language,
        crate::commands::startup::get_terms,
        crate::commands::startup::record_consent,
        crate::commands::startup::verify_only,
        crate::commands::works::list_works,
        crate::commands::works::work_detail,
        crate::commands::works::regenerate_enclosure,
        crate::commands::works::corrections_pending,
        crate::commands::works::errata,
        crate::commands::works::correct_work,
        crate::commands::works::record_published,
        crate::commands::works::link_original,
        crate::commands::works::search_urls,
        crate::commands::works::inspect_image,
        crate::commands::works::verify_enclosure_folder,
        crate::commands::works::clues,
        crate::commands::works::export_clues
    ](types)
}

fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '_' {
            up = true;
        } else if up {
            out.extend(c.to_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// `Result<T, E>` は specta が名前のある `std::result::Result<T, E>` への参照（generics 付き）か `{ok, err}` の構造に出す。`T` を戻りに、無ければそのまま。
fn unwrap_result(dt: &DataType, types: &Types) -> DataType {
    if let DataType::Reference(specta::datatype::Reference::Named(nr)) = dt {
        if let Some(ndt) = types.get(nr) {
            if ndt.name == "Result" {
                if let specta::datatype::NamedReferenceType::Reference { generics, .. } = &nr.inner
                {
                    if let Some((_, t)) = generics.first() {
                        return t.clone();
                    }
                }
            }
        }
    }
    if let DataType::Struct(s) = dt {
        if let Fields::Named(n) = &s.fields {
            let names: Vec<&str> = n.fields.iter().map(|(k, _)| k.as_ref()).collect();
            if names == ["ok", "err"] {
                if let Some(t) = &n.fields[0].1.ty {
                    return t.clone();
                }
            }
        }
    }
    dt.clone()
}

/// 名前のある型は参照（`$s$.crate.module.Name`）、他は中身を書く。
/// 浮動小数を `number` に寄せる。specta-typescript 0.0.12 は f32/f64 を `number | null`（NaN の置き場）に描くが、
/// 線上は serde_json で NaN を拒むので null は来ない（第1章 6.2）。`Option<f32>` は Nullable が包むので `number | null` のまま。
fn floats_to_number(dt: &mut DataType) {
    use specta::datatype::Primitive;
    match dt {
        DataType::Primitive(p @ (Primitive::f32 | Primitive::f64)) => *p = Primitive::i32,
        DataType::Primitive(_) | DataType::Generic(_) | DataType::Reference(_) => {}
        DataType::List(l) => floats_to_number(&mut l.ty),
        DataType::Map(m) => {
            floats_to_number(m.key_ty_mut());
            floats_to_number(m.value_ty_mut());
        }
        DataType::Struct(st) => fields_to_number(&mut st.fields),
        DataType::Enum(e) => e
            .variants
            .iter_mut()
            .for_each(|(_, v)| fields_to_number(&mut v.fields)),
        DataType::Tuple(t) => t.elements.iter_mut().for_each(floats_to_number),
        DataType::Nullable(inner) => floats_to_number(inner),
        DataType::Intersection(v) => v.iter_mut().for_each(floats_to_number),
    }
}

fn fields_to_number(f: &mut Fields) {
    match f {
        Fields::Unit => {}
        Fields::Unnamed(u) => u
            .fields
            .iter_mut()
            .filter_map(|x| x.ty.as_mut())
            .for_each(floats_to_number),
        Fields::Named(n) => n
            .fields
            .iter_mut()
            .filter_map(|(_, x)| x.ty.as_mut())
            .for_each(floats_to_number),
    }
}

fn render(exp: &Typescript, types: &Types, dt: &DataType) -> Result<String, String> {
    match dt {
        DataType::Reference(r) => {
            specta_typescript::primitives::reference(exp, types, r).map_err(|e| e.to_string())
        }
        DataType::Nullable(inner) => Ok(format!("{} | null", render(exp, types, inner)?)),
        DataType::List(l) => Ok(format!("{}[]", render(exp, types, &l.ty)?)),
        _ => specta_typescript::primitives::inline(exp, types, dt).map_err(|e| e.to_string()),
    }
}

pub fn generate() -> Result<Generated, String> {
    let mut types = Types::default();
    let fns = collect(&mut types);
    types.register_mut::<crate::events::Event>();
    types.register_mut::<crate::commands::AppError>();
    types.register_mut::<crate::AppState>();
    types.iter_mut(|ndt| {
        if let Some(ty) = ndt.ty.as_mut() {
            floats_to_number(ty);
        }
    });
    let fmt = PhasesFormat;
    let mapped: Types = fmt
        .map_types(&types)
        .map_err(|e| e.to_string())?
        .into_owned();
    let header = format!(
            "// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)\n//\n// SPDX-License-{}: Apache-2.0\n\n// 生成物。手で直さない（app-client の gen-bindings。全体実装設計書 第17稿 5.1）。\nimport {{ getInvoke }} from './runtime';\n",
            "Identifier" // reuse lint が本ファイルを見出しと読まないよう字句を割る（8.7）
        );
    let ts = Typescript::default()
        .layout(specta_typescript::Layout::Namespaces)
        .header(header)
        .export(&types, PhasesFormat)
        .map_err(|e| e.to_string())?;
    let exp = Typescript::default().layout(specta_typescript::Layout::Namespaces);
    let mut fn_lines = String::new();
    let mut cmds = Vec::new();
    for f in &fns {
        let mut args_ts = Vec::new();
        let mut args_json = Vec::new();
        let mut keys = Vec::new();
        for (name, dt) in f.args() {
            let dt = fmt
                .map_type(&mapped, dt)
                .map_err(|e| e.to_string())?
                .into_owned();
            let mut dt = specta_serde::select_phase_datatype(&dt, &mapped, Phase::Deserialize);
            floats_to_number(&mut dt);
            // 名前のある参照は相を選んでも `_Serialize` の側に描かれる（specta-typescript 0.0.12）。引数は入力の形なので字句で `_Deserialize` に寄せる
            let s = render(&exp, &mapped, &dt)?.replace("_Serialize", "_Deserialize");
            let key = camel(name);
            args_ts.push(format!("{key}: {s}"));
            keys.push(key.clone());
            args_json.push(serde_json::json!({"name": name.to_string(), "key": key, "ts": s}));
        }
        let ret = match f.result() {
            Some(dt) => {
                let dt = fmt
                    .map_type(&mapped, dt)
                    .map_err(|e| e.to_string())?
                    .into_owned();
                let dt = unwrap_result(&dt, &mapped);
                let mut dt = specta_serde::select_phase_datatype(&dt, &mapped, Phase::Deserialize);
                floats_to_number(&mut dt);
                render(&exp, &mapped, &dt)?
            }
            None => "void".to_string(),
        };
        let name = f.name().to_string();
        let obj = if keys.is_empty() {
            "{}".to_string()
        } else {
            format!("{{ {} }}", keys.join(", "))
        };
        fn_lines.push_str(&format!(
            "  {name}({}): Promise<{ret}> {{\n    return getInvoke()<{ret}>('{name}', {obj});\n  }},\n",
            args_ts.join(", ")
        ));
        let group = group_of(&name)
            .ok_or_else(|| format!("群の無い命令 {name}（guard.rs の group_of）"))?;
        let bridge = if name == "webview_info" {
            "B-295"
        } else {
            group.bridge()
        };
        let screens: Vec<&str> = group.screens().to_vec();
        let states: Vec<String> = Guard::allowed_states(&name)
            .iter()
            .map(|s| {
                serde_json::to_value(s)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_string()
            })
            .collect();
        cmds.push(serde_json::json!({
            "name": name, "args": args_json, "ret": ret, "bridge": bridge, "group": format!("{:?}", group), "states": states, "screens": screens,
        }));
    }
    // 根の名前空間を `T` として export する（`export import` の別名は verbatimModuleSyntax で使えない。2026-10-11 に ui の check で露見）。
    let ts = ts
        .replace("namespace $s$ {", "export namespace T {")
        .replace("$s$.", "T.")
        .lines()
        .filter(|l| !l.starts_with("export import "))
        .collect::<Vec<_>>()
        .join("\n");
    let fn_lines = fn_lines.replace("$s$.", "T.");
    let cmds: Vec<serde_json::Value> = cmds
        .into_iter()
        .map(|c| serde_json::from_str(&c.to_string().replace("$s$.", "T.")).unwrap())
        .collect();
    let events: Vec<&str> = crate::events::EVENT_NAMES.to_vec();
    let bindings_ts = format!(
        "{ts}\nexport const EVENT_NAMES = {} as const;\nexport type EventName = (typeof EVENT_NAMES)[number];\n\nexport const commands = {{\n{fn_lines}}};\n",
        serde_json::to_string(&events).unwrap()
    );
    let commands_json = serde_json::to_string_pretty(&serde_json::json!({
        "schema": "nrsd.generated.commands/2",
        "from": "app-client の命令の署名（specta）。gen-bindings が書く。手で直さない",
        "commands": cmds,
        "events": events,
        "startup": "webview_info",
    }))
    .unwrap()
        + "\n";
    let screens: Vec<serde_json::Value> = SCREEN_STATES
        .iter()
        .map(|(g, states)| {
            let st: Vec<String> = states
                .iter()
                .map(|s| {
                    serde_json::to_value(s)
                        .unwrap()
                        .as_str()
                        .unwrap()
                        .to_string()
                })
                .collect();
            serde_json::json!({"screen": g, "states": st})
        })
        .collect();
    let screens_json = serde_json::to_string_pretty(&serde_json::json!({
        "schema": "nrsd.generated.screens/1",
        "from": "app-client guard.rs の SCREEN_STATES（ui.md「画面の収め方」と1対1）。gen-bindings が書く",
        "screens": screens,
    }))
    .unwrap() + "\n";
    let _ = Cow::<str>::Borrowed("");
    Ok(Generated {
        bindings_ts,
        commands_json,
        screens_json,
    })
}
