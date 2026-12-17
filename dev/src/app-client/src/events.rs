// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-294：中心から画面への知らせ（第1章 6.2）。型は本ブロックが定め、ui が購読する（依存の逆転）。

use std::path::PathBuf;
use std::sync::Mutex;

use core_common::error::Arg;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AppEvent {
    /// 長い処理の進み（何枚目か、残りの見込み）。
    Progress {
        op: String,
        done: u32,
        total: u32,
        #[cfg_attr(feature = "bindings", specta(type = Option<core_common::specta::Num64>))]
        eta_secs: Option<u64>,
    },
    /// お知らせ・上端の帯（文言の鍵と差し込み。番号は第1章 10.3 の形）。
    Notice {
        key: String,
        number: Option<String>,
        /// 文言の名の差し込み（`{n}`・`{version}` 等）→ 値（段1設計 決め33。知らせの一覧の `detail` と同じく名で渡す）。
        args: std::collections::BTreeMap<String, Arg>,
    },
    /// 自動の保存の成否（第4章 11.3）。`session` は保存した物の id（作業か、テンプレートの下書き）。
    SaveState {
        session: String,
        saved_at: String,
        ok: bool,
        /// 失敗の理由（誤りの番号。画面は番号と文言の「何が起きたか」を示す。段1設計 決め115）。成功は無し。
        error: Option<String>,
    },
    UpdateReady {
        version: String,
    },
    /// 画面の前の確かめの窓（合言葉）。
    StartupPrompt {
        prompt: StartupPromptKind,
    },
    DroppedFiles {
        paths: Vec<PathBuf>,
        screen: Option<String>,
    },
    /// 相手の端末の出来事（core-sync の `Inbound`）。
    PeerEvent {
        peer: PeerEventKind,
        #[cfg_attr(feature = "bindings", specta(type = core_common::specta::Unknown))]
        detail: serde_json::Value,
    },
    /// 利用者の長い処理の途中に窓を閉じようとした（殻は閉じるを止めた）。画面は止めて閉じるかを確かめる（第1章 10.5。
    /// 段1設計 決め173 (D)）。処理の名は画面の `store.busy`。
    CloseBlocked {},
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum StartupPromptKind {
    /// Secret Service のない Linux の合言葉（第10章 3.6）。
    Passphrase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum PeerEventKind {
    InboundDocument,
    InboundTemplate,
    ContactPending,
    /// 確認済みの相手が鍵を作り直し、記録のルートを替えた（core-sync の `Inbound::ContactRotated`）。
    ContactRotated,
    Linked,
    Removed,
    BundleOffered,
    Synced,
}

/// 知らせの名前（殻の `emit` の名前と `bindings.ts` の `EVENT_NAMES`。表は1つ。段1設計 25）。
pub const EVENT_NAMES: &[&str] = &[
    "progress",
    "notice",
    "save_state",
    "update_ready",
    "startup_prompt",
    "dropped_files",
    "peer_event",
    "close_blocked",
];

/// 旧名（呼ぶ側の互換）。
pub type Event = AppEvent;

impl AppEvent {
    pub fn name(&self) -> &'static str {
        match self {
            Event::Progress { .. } => "progress",
            Event::Notice { .. } => "notice",
            Event::SaveState { .. } => "save_state",
            Event::UpdateReady { .. } => "update_ready",
            Event::StartupPrompt { .. } => "startup_prompt",
            Event::DroppedFiles { .. } => "dropped_files",
            Event::PeerEvent { .. } => "peer_event",
            Event::CloseBlocked {} => "close_blocked",
        }
    }
}

/// 画面への送り口（app-tauri が `AppHandle::emit` で実装。試験は記憶）。
pub trait EventSink: Send + Sync {
    fn emit(&self, e: Event);
}

#[derive(Default)]
pub struct MemorySink {
    pub events: Mutex<Vec<Event>>,
}

impl MemorySink {
    pub fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap())
    }
}

impl EventSink for MemorySink {
    fn emit(&self, e: Event) {
        self.events.lock().unwrap().push(e);
    }
}

pub struct Events<'a>(pub &'a dyn EventSink);

impl Events<'_> {
    pub fn emit(&self, e: Event) {
        self.0.emit(e);
    }
    pub fn progress(&self, op: &str, done: u32, total: u32, eta_secs: Option<u64>) {
        self.emit(Event::Progress {
            op: op.into(),
            done,
            total,
            eta_secs,
        });
    }
    /// 帯の知らせ。`args` は（文言の差し込みの名, 値）。
    pub fn notice(&self, key: &str, number: Option<&str>, args: Vec<(&str, Arg)>) {
        self.emit(Event::Notice {
            key: key.into(),
            number: number.map(|s| s.to_string()),
            args: args.into_iter().map(|(k, v)| (k.to_string(), v)).collect(),
        });
    }
    /// 自動の保存の成否と理由（作業とテンプレートの下書きの口は1つ。段1設計 決め115）。
    pub fn save_state(&self, id: &str, r: &Result<(), core_common::error::Event>) {
        self.emit(Event::SaveState {
            session: id.to_string(),
            saved_at: crate::rfc3339(crate::now()),
            ok: r.is_ok(),
            error: r.as_ref().err().map(|e| e.number_text()),
        });
    }
}
