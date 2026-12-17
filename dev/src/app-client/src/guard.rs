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
        // 新しい端末が G-01 から出すリンクの QR と合い言葉（起動の群はどの状態でも通る。身元のある端末は core-sync が
        // SYN-008 で断る。core-sync の段1設計 決め25、(49)）
        "get_startup_state" | "set_language" | "get_terms" | "record_consent" | "webview_info"
        | "verify_only" | "device_link_qr" => B280Startup,
        "validate_identity_input"
        | "identity_draft_save"
        | "identity_draft_load"
        | "create_identity"
        | "keystore_status"
        | "set_keystore_passphrase"
        | "unlock_keystore"
        | "keystore_can_use_file"
        | "use_passphrase_keystore"
        | "notice_code"
        | "notice_texts" => B281Identity,
        "backup_destinations"
        | "add_destination"
        | "remove_destination"
        | "check_passphrase"
        | "backup_originals_estimate"
        | "set_backup_options"
        | "create_backup"
        | "set_backup_schedule"
        | "emergency_kit"
        | "restore_backup"
        | "decode_recovery_qr"
        | "open_as_successor"
        | "unlock_backup_key"
        | "recreate_recovery_key"
        | "open_successor_window"
        | "list_successors"
        | "remove_successor"
        | "cancel_backup" => B282Backup,
        "home_summary"
        | "recover_after_crash"
        | "template_drafts"
        | "pending_timestamps"
        | "session_rename"
        | "session_delete" => B283Home,
        "probe_photos"
        | "create_session"
        | "open_session"
        | "list_presets"
        | "session_grid"
        | "auto_place_all"
        | "place_pending"
        | "cancel_auto_place"
        | "relink_photo"
        | "relink_folder"
        | "remove_photo"
        | "photo_extensions"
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
        | "open_output_folder"
        | "configure_session"
        | "default_template_id"
        | "save_custom_preset" => B284Export,
        "list_works"
        | "work_detail"
        | "check_work_id"
        | "work_thumbnail"
        | "session_of_work"
        | "regenerate_enclosure"
        | "corrections_pending"
        | "original_issues"
        | "find_originals"
        | "cancel_find_originals"
        | "errata"
        | "correct_work"
        | "record_published"
        | "link_original"
        | "search_urls"
        | "inspect_image"
        | "verify_enclosure_folder"
        | "clues"
        | "export_clues" => B285Works,
        "normalize_url" | "match_image" | "import_capture" | "register_case"
        | "cancel_register" | "tsa_accounts" | "list_cases" | "case_detail" | "check_now"
        | "record_status" | "export_bundle" | "withdraw_case" | "case_deadlines" | "export_ics" => {
            B286Cases
        }
        "guidance_options" | "guidance_draft" | "record_filing" | "references"
        | "operator_steps" => B287Guidance,
        "list_grants"
        | "create_grant"
        | "create_revoke"
        | "co_rights_draft"
        | "co_rights_countersign"
        | "import_grant"
        | "renewals_due"
        | "renew_grant"
        | "usable_grants"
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
        | "open_data_dir"
        | "link_device"
        | "devices"
        | "remove_device"
        | "portable_kit"
        | "import_update_file"
        | "import_reference_file"
        | "set_tsa_account"
        | "remove_tsa_account"
        | "wipe_device"
        | "exit_app"
        | "confirm_close"
        | "consent"
        | "retention_notice" => B290Settings,
        "notices" | "mark_read" | "help" | "compose_feedback" | "open_mailto" | "crash_reports"
        | "send_crash_report" | "about" | "licenses" | "terms_full" | "vex_report" => B291Notices,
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
        | "display_changed"
        | "apply_edit"
        | "apply_edits"
        | "grid_thumbnail"
        | "save_from_session"
        | "undo"
        | "redo"
        | "history"
        | "goto"
        | "import_layer_image"
        | "import_font"
        | "missing_glyphs"
        | "set_sample_photo"
        | "save_template"
        | "save_template_as"
        | "edit_document"
        | "fonts_list"
        | "pick_color" => B292Editor,
        // OS の利用者のパスワードでの本人の確かめ（polkit の無い時。第2章 7.4。段1設計 決め35）は、確かめを求める
        // どの画面からも呼ぶ
        "open_url" | "pick_files" | "pick_folder" | "pick_folder_from" | "dropped"
        | "verify_os_password" | "decode_qr_image" => B293Os,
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
    // 記録を変える新しい命令（段2設計 DA8）。格子の縮小の画像は見るためにも使うので断らず、読むだけの状態では書かない
    "relink_photo",
    "relink_folder",
    "remove_photo",
    "apply_edits",
    "save_from_session",
    "renew_grant",
    "errata",
];

/// G-13（確かめる）の命令はすべての状態で使える（記録を残さない）。
pub(crate) const VERIFY_SCREEN: &[&str] = &[
    "inspect_image",
    "match_image",
    "verify_enclosure_folder",
    "clues",
    "export_clues",
];

impl Group {
    pub fn bridge(self) -> &'static str {
        use Group::*;
        match self {
            B280Startup => "B-280",
            B281Identity => "B-281",
            B282Backup => "B-282",
            B283Home => "B-283",
            B284Export => "B-284",
            B285Works => "B-285",
            B286Cases => "B-286",
            B287Guidance => "B-287",
            B288Grants => "B-288",
            B289IdentityStatus => "B-289",
            B290Settings => "B-290",
            B291Notices => "B-291",
            B292Editor => "B-292",
            B293Os => "B-293",
        }
    }
    /// 群の画面（app-client.md の表の「画面」の欄）。
    pub fn screens(self) -> &'static [&'static str] {
        use Group::*;
        match self {
            B280Startup => &["G-01", "G-02"],
            B281Identity => &["G-03", "G-04"],
            B282Backup => &["G-05", "G-06"],
            B283Home => &["G-07"],
            B284Export => &["G-08", "G-09", "G-10", "G-11"],
            B285Works => &["G-12", "G-13", "G-24"],
            B286Cases => &["G-14", "G-15", "G-16"],
            B287Guidance => &["G-17"],
            B288Grants => &["G-18"],
            B289IdentityStatus => &["G-19"],
            B290Settings => &["G-20"],
            B291Notices => &["G-21", "G-22", "G-23"],
            B292Editor => &["G-25"],
            B293Os => &["*"],
        }
    }
}

/// 画面 × 開ける状態（ui.md「画面の収め方」の表と1対1。`screens.json` の正。段1設計 20・22）。
pub const SCREEN_STATES: &[(&str, &[AppState])] = {
    use AppState::*;
    &[
        ("G-01", &[BeforeFirstRun]),
        ("G-02", &[BeforeFirstRun]),
        // 同意しなくても止めるのは参照情報の取得だけ（第12章 DD-12-3）。20年超で止めるのは C2PA署名と書き出しの始まりだけ
        // （第2章 3.4）。段1設計 決め165
        ("G-03", &[BeforeFirstRun, Normal, NoConsent]),
        ("G-04", &[BeforeFirstRun, Normal, NoConsent]),
        (
            "G-05",
            &[
                BeforeFirstRun,
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
            ],
        ),
        (
            "G-06",
            &[
                BeforeFirstRun,
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                Successor,
            ],
        ),
        (
            "G-07",
            &[
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        ("G-08", &[Normal, NoConsent]),
        ("G-09", &[Normal, NoConsent]),
        ("G-10", &[Normal, NoConsent]),
        ("G-11", &[Normal, NoConsent]),
        (
            "G-12",
            &[
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-13",
            &[
                BeforeFirstRun,
                VerifyOnly,
                NoConsent,
                Normal,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        ("G-14", &[Normal, NoConsent]),
        (
            "G-15",
            &[
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-16",
            &[
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        ("G-17", &[Normal, NoConsent]),
        ("G-18", &[Normal, NoConsent]),
        ("G-19", &[Normal, NoConsent, Over20Years]),
        (
            "G-20",
            &[
                Normal,
                NoConsent,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-21",
            &[
                BeforeFirstRun,
                VerifyOnly,
                NoConsent,
                Normal,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-22",
            &[
                BeforeFirstRun,
                VerifyOnly,
                NoConsent,
                Normal,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-23",
            &[
                BeforeFirstRun,
                VerifyOnly,
                NoConsent,
                Normal,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        (
            "G-24",
            &[
                BeforeFirstRun,
                VerifyOnly,
                NoConsent,
                Normal,
                Over20Years,
                BelowMinimumVersion,
                MigrationFailed,
                Successor,
            ],
        ),
        ("G-25", &[Normal, NoConsent]),
    ]
};

pub const ALL_STATES: [AppState; 8] = [
    AppState::BeforeFirstRun,
    AppState::VerifyOnly,
    AppState::NoConsent,
    AppState::Normal,
    AppState::Over20Years,
    AppState::BelowMinimumVersion,
    AppState::MigrationFailed,
    AppState::Successor,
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
            // 20年超は控えを止めない（第2章 3.4 が止めるのは C2PA署名と書き出しの始まり。段1設計 決め165）
            Group::B282Backup => match cmd {
                "restore_backup" | "decode_recovery_qr" | "open_as_successor" => matches!(
                    state,
                    BeforeFirstRun | Normal | NoConsent | Over20Years | Successor
                ),
                "create_backup" | "backup_destinations" | "emergency_kit" => matches!(
                    state,
                    BeforeFirstRun | Normal | NoConsent | Over20Years | BelowMinimumVersion
                ),
                // 作成と取り込み・引き継ぎの開きを止める（core-backup の段2設計 19・監査 BM18）
                "cancel_backup" => matches!(
                    state,
                    BeforeFirstRun
                        | Normal
                        | NoConsent
                        | Over20Years
                        | BelowMinimumVersion
                        | Successor
                ),
                _ => matches!(state, BeforeFirstRun | Normal | NoConsent | Over20Years),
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
                | "check_work_id"
                | "errata"
                | "corrections_pending"
                | "original_issues"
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

    /// 命令を許す状態の一覧（`commands.json` の `states`。表は `check_state` の1つ）。
    pub fn allowed_states(cmd: &str) -> Vec<AppState> {
        ALL_STATES
            .iter()
            .copied()
            .filter(|s| Guard::check_state(cmd, *s).is_ok())
            .collect()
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
