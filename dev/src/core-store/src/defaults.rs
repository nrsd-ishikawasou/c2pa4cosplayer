// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 設定の既定（第10章 10 の表の固定の値。段1設計 10）。鍵は `区分.項目`、端末ごとの項目は `device.` を前に付ける（表の末尾）。
//! 表に「端末ごと」とも「端末に依らない」とも無い項目の置き方は段2設計 settings に1行ずつ。

use serde_json::{json, Value};

/// 動く既定（最後に使ったテンプレート、OS の言語そのもの等）は使う側が持つ。`"system"` は OS に合わせる。
pub fn default_for(key: &str) -> Option<Value> {
    Some(match key {
        // 表示（端末ごと）
        "device.display.language" => json!("system"),
        "device.display.theme" => json!("system"),
        "device.display.font_size" => json!("standard"),
        "device.display.reduce_motion" => json!("system"),
        "device.display.privacy_mask" => json!(false),
        // 知らせの帯（切ると G-21 にだけ置く。保存の失敗と空きの不足は切っても出す。第10章 2.6・10、WCAG 2.2.4。
        // ui の段1設計 決め219）
        "device.display.notice_banners" => json!(true),
        // 書き出し
        "device.export.output_dir" => json!(null),
        "export.default_preset" => json!("x"),
        "export.presets" => json!([]),
        // 既定のテンプレート（null は最後に使った物。第10章 10。段1設計 決め63）
        "export.default_template" => json!(null),
        "export.id_in_filename" => json!(true),
        "export.ai_training" => json!(false),
        // 撮影日時・カメラとレンズの機種名を書き出しに残すか（第3章 8.4、第10章 10。段1設計 決め68）
        "export.keep_capture_date" => json!(true),
        "export.keep_camera_model" => json!(true),
        // 編集
        "edit.undo_steps" => json!(200),
        "edit.show_save_state" => json!(true),
        "edit.recent_colors" => json!([]),
        // 署名の情報
        "identity.notice_posted" => json!(false),
        "device.identity.os_auth" => json!(true),
        // 権利文書
        "rights.countries" => json!([]),
        "rights.default_scope" => json!("P1"),
        // 登録：拡張の保存の場所（null は Downloads の下の `c2pa4cosplayer/`。意味は app-client。段1設計 決め55）
        "device.registration.watch_folder" => json!(null),
        // 更新
        "device.update.skip_on_metered" => json!(true),
        // データ
        "device.backup.destinations" => json!([]),
        "backup.include_originals" => json!(true),
        "backup.recovery_public_key" => json!(null),
        // 参照情報・端末どうし
        "device.sync.use_relay" => json!(true),
        // お知らせ
        "notices.read" => json!([]),
        _ => return None,
    })
}

/// 端末ごとの項目（第10章 10 の末尾）。鍵に `device.` の接頭辞。
pub fn is_device_scoped(key: &str) -> bool {
    key.starts_with("device.")
}

/// 既定を持つ鍵の一覧（試験と画面の一覧に）。
pub const KEYS: &[&str] = &[
    "device.display.language",
    "device.display.theme",
    "device.display.font_size",
    "device.display.reduce_motion",
    "device.display.privacy_mask",
    "device.display.notice_banners",
    "device.export.output_dir",
    "export.default_preset",
    "export.presets",
    "export.default_template",
    "export.id_in_filename",
    "export.ai_training",
    "export.keep_capture_date",
    "export.keep_camera_model",
    "edit.undo_steps",
    "edit.show_save_state",
    "edit.recent_colors",
    "identity.notice_posted",
    "device.identity.os_auth",
    "rights.countries",
    "rights.default_scope",
    "device.registration.watch_folder",
    "device.update.skip_on_metered",
    "device.backup.destinations",
    "backup.include_originals",
    "backup.recovery_public_key",
    "device.sync.use_relay",
    "notices.read",
];
