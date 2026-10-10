// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 命令の門（段1設計 5）：状態で呼べる命令を絞る（ui.md の「画面の収め方」の表）、ファイルの範囲（第1章 6.2 の scopes）。

use std::path::{Path, PathBuf};

use core_common::error::Event;

use crate::{inp, App, AppState};

/// 命令の群（ページの橋の番号）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    B280Startup,
    B281Identity,
    B282Backup,
    B283Home,
    B284Export,
    B285Works,
    B286Cases,
    B287Guidance,
    B288Grants,
    B289IdentityStatus,
    B290Settings,
    B291Notices,
    B292Editor,
    B293Os,
}

/// 命令の名前から群へ（ページの表）。
pub fn group_of(cmd: &str) -> Option<Group> {
    use Group::*;
    let g = match cmd {
        "get_startup_state" | "set_language" | "get_terms" | "record_consent" => B280Startup,
        "validate_identity_input"
        | "identity_draft_save"
        | "identity_draft_load"
        | "create_identity"
        | "keystore_status"
        | "set_keystore_passphrase"
        | "unlock_keystore"
        | "notice_code"
        | "notice_texts" => B281Identity,
        "backup_destinations"
        | "add_destination"
        | "remove_destination"
        | "check_passphrase"
        | "set_backup_options"
        | "create_backup"
        | "set_backup_schedule"
        | "emergency_kit"
        | "restore_backup"
        | "decode_recovery_qr"
        | "open_as_successor" => B282Backup,
        "home_summary"
        | "recover_after_crash"
        | "pending_timestamps"
        | "session_rename"
        | "session_delete" => B283Home,
        "probe_photos"
        | "create_session"
        | "open_session"
        | "list_presets"
        | "session_grid"
        | "auto_place_all"
        | "bulk_edit"
        | "adopt_template_version"
        | "get_scope_options"
        | "available_countries"
        | "set_scope"
        | "preview_enclosure"
        | "precheck"
        | "start_export"
        | "cancel_export"
        | "export_result"
        | "platform_residual"
        | "open_output_folder" => B284Export,
        "list_works"
        | "work_detail"
        | "regenerate_enclosure"
        | "corrections_pending"
        | "errata"
        | "correct_work"
        | "record_published"
        | "link_original"
        | "search_urls"
        | "inspect_image"
        | "verify_enclosure_folder"
        | "clues"
        | "export_clues" => B285Works,
        "normalize_url" | "match_image" | "import_capture" | "register_case" | "tsa_accounts"
        | "list_cases" | "case_detail" | "check_now" | "record_status" | "export_bundle"
        | "withdraw_case" | "case_deadlines" | "export_ics" => B286Cases,
        "guidance_options" | "guidance_draft" | "record_filing" | "references"
        | "operator_steps" => B287Guidance,
        "list_grants"
        | "create_grant"
        | "create_revoke"
        | "co_rights_draft"
        | "co_rights_countersign"
        | "import_grant"
        | "renewals_due"
        | "send_document"
        | "contact_qr"
        | "contact_passphrase"
        | "add_contact"
        | "safety_number"
        | "confirm_contact"
        | "remove_contact"
        | "send_template"
        | "peers" => B288Grants,
        "identity_status"
        | "update_identity"
        | "rotate_root"
        | "identity_history"
        | "add_past_root_from_image" => B289IdentityStatus,
        "get_settings"
        | "set_setting"
        | "open_log_dir"
        | "device_link_qr"
        | "link_device"
        | "devices"
        | "remove_device"
        | "portable_kit"
        | "import_update_file"
        | "import_reference_file"
        | "set_tsa_account"
        | "remove_tsa_account"
        | "wipe_device"
        | "consent" => B290Settings,
        "notices" | "mark_read" | "help" | "compose_feedback" | "open_mailto" | "crash_reports"
        | "send_crash_report" | "about" | "licenses" | "terms_full" => B291Notices,
        "templates_list"
        | "templates_create"
        | "templates_duplicate"
        | "templates_rename"
        | "templates_delete"
        | "templates_reorder"
        | "templates_export"
        | "templates_import"
        | "open_edit"
        | "preview"
        | "apply_edit"
        | "undo"
        | "redo"
        | "history"
        | "goto"
        | "import_layer_image"
        | "import_font"
        | "missing_glyphs"
        | "set_sample_photo"
        | "save_template" => B292Editor,
        "open_url" | "pick_files" | "pick_folder" => B293Os,
        _ => return None,
    };
    Some(g)
}

/// 読み取り専用の状態（第8章 5.3、第9章 4.4）で断る命令（記録を変える物）。
const READ_ONLY_DENIED: &[&str] = &[
    "session_rename",
    "session_delete",
    "correct_work",
    "record_published",
    "link_original",
    "record_status",
    "withdraw_case",
    "check_now",
    "set_setting",
    "link_device",
    "remove_device",
    "import_reference_file",
    "import_update_file",
    "set_tsa_account",
    "remove_tsa_account",
    "wipe_device",
    "consent",
    "mark_read",
];

/// G-13（確かめる）の命令はすべての状態で使える（記録を残さない）。
const VERIFY_SCREEN: &[&str] = &[
    "inspect_image",
    "match_image",
    "verify_enclosure_folder",
    "clues",
    "export_clues",
];

pub struct Guard;

impl Guard {
    /// 状態で呼べる命令か（INP-019）。
    pub fn check_state(cmd: &str, state: AppState) -> Result<(), Event> {
        use AppState::*;
        let Some(g) = group_of(cmd) else {
            return Err(inp(19));
        };
        if VERIFY_SCREEN.contains(&cmd) {
            return Ok(());
        }
        let read_only = matches!(state, MigrationFailed | Successor);
        if read_only && READ_ONLY_DENIED.contains(&cmd) {
            return Err(inp(19));
        }
        let ok = match g {
            Group::B280Startup | Group::B291Notices | Group::B293Os => true,
            Group::B281Identity => matches!(state, BeforeFirstRun | Normal | NoConsent),
            Group::B282Backup => match cmd {
                "restore_backup" | "decode_recovery_qr" | "open_as_successor" => {
                    matches!(state, BeforeFirstRun | Normal | NoConsent | Successor)
                }
                "create_backup" | "backup_destinations" | "emergency_kit" => matches!(
                    state,
                    BeforeFirstRun | Normal | NoConsent | BelowMinimumVersion
                ),
                _ => matches!(state, BeforeFirstRun | Normal | NoConsent),
            },
            Group::B283Home => matches!(
                state,
                Normal
                    | NoConsent
                    | Over20Years
                    | BelowMinimumVersion
                    | MigrationFailed
                    | Successor
            ),
            Group::B284Export | Group::B292Editor | Group::B287Guidance | Group::B288Grants => {
                matches!(state, Normal | NoConsent)
            }
            Group::B285Works => match cmd {
                "regenerate_enclosure"
                | "list_works"
                | "work_detail"
                | "errata"
                | "corrections_pending"
                | "search_urls" => matches!(
                    state,
                    Normal
                        | NoConsent
                        | Over20Years
                        | BelowMinimumVersion
                        | MigrationFailed
                        | Successor
                ),
                _ => matches!(
                    state,
                    Normal | NoConsent | Over20Years | BelowMinimumVersion
                ),
            },
            Group::B286Cases => match cmd {
                "normalize_url" | "import_capture" | "register_case" | "tsa_accounts" => {
                    matches!(state, Normal | NoConsent)
                }
                "list_cases" | "case_detail" | "export_bundle" | "case_deadlines"
                | "export_ics" => matches!(
                    state,
                    Normal
                        | NoConsent
                        | Over20Years
                        | BelowMinimumVersion
                        | MigrationFailed
                        | Successor
                ),
                _ => matches!(
                    state,
                    Normal | NoConsent | Over20Years | BelowMinimumVersion
                ),
            },
            Group::B289IdentityStatus => matches!(state, Normal | NoConsent | Over20Years),
            Group::B290Settings => match cmd {
                "portable_kit" | "import_update_file" => matches!(
                    state,
                    Normal | NoConsent | Over20Years | BelowMinimumVersion
                ),
                _ => matches!(
                    state,
                    Normal
                        | NoConsent
                        | Over20Years
                        | BelowMinimumVersion
                        | MigrationFailed
                        | Successor
                ),
            },
        };
        if ok {
            Ok(())
        } else {
            Err(inp(19))
        }
    }

    /// ファイルの範囲：アプリの場所の下か、利用者が選んだ・落としたパスの下だけ（INP-020）。
    pub fn scope(app: &App, path: &Path) -> Result<PathBuf, Event> {
        let p = std::path::absolute(path).map_err(|_| inp(20))?;
        if p.components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        {
            return Err(inp(20));
        }
        let roots = [
            app.paths.data_dir().to_path_buf(),
            app.paths.cache_dir().to_path_buf(),
            app.paths.log_dir().to_path_buf(),
        ];
        if roots.iter().any(|r| p.starts_with(r)) {
            return Ok(p);
        }
        if app.picked.lock().unwrap().iter().any(|r| p.starts_with(r)) {
            return Ok(p);
        }
        Err(inp(20))
    }

    /// 利用者が選んだ・落としたパスを範囲に足す。
    pub fn allow(app: &App, paths: &[PathBuf]) {
        let mut v = app.picked.lock().unwrap();
        for p in paths {
            if let Ok(a) = std::path::absolute(p) {
                if !v.contains(&a) {
                    v.push(a);
                }
            }
        }
    }
}
