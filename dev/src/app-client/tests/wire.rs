// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! T-L2-02（失敗の形。全体実装設計書 5.3、第1章 10.3）：失敗は線上で `{number, args}` の形。

use app_client::commands::AppError;
use core_common::error::{Arg, Category, Event};

#[test]
fn failures_cross_the_wire_as_number_and_args() {
    let mut ev = Event::new(Category::INP, 22);
    ev.args = vec![Arg::Text("x".into())];
    let e = AppError::from(ev);
    let v = serde_json::to_value(&e).unwrap();
    assert_eq!(v["number"], "INP-022");
    assert!(v["args"].is_array());
    assert_eq!(v.as_object().unwrap().len(), 2, "number と args だけ");
}

/// T-L2-03（知らせ。app-client.md の B-294、全体実装設計書 5「`kind` で分ける serde の形」。段1設計 決め160）：殻は知らせを
/// `name()` の名で送り、画面はその名で受けて中身の `kind` で分けるので、8種のどれも `kind` が名と同じで、名の並びは
/// `EVENT_NAMES` と同じ。
#[test]
fn events_cross_the_wire_with_kind_equal_to_the_name() {
    use app_client::events::{AppEvent, PeerEventKind, StartupPromptKind, EVENT_NAMES};
    let all = vec![
        AppEvent::Progress {
            op: "export".into(),
            done: 1,
            total: 2,
            eta_secs: None,
        },
        AppEvent::Notice {
            key: "notice.reference_updated".into(),
            number: None,
            args: Default::default(),
        },
        AppEvent::SaveState {
            session: "s".into(),
            saved_at: "2026-12-17T00:00:00Z".into(),
            ok: true,
            error: None,
        },
        AppEvent::UpdateReady {
            version: "0.2.0".into(),
        },
        AppEvent::StartupPrompt {
            prompt: StartupPromptKind::Passphrase,
        },
        AppEvent::DroppedFiles {
            paths: vec![],
            screen: None,
        },
        AppEvent::PeerEvent {
            peer: PeerEventKind::Linked,
            detail: serde_json::json!({}),
        },
        AppEvent::CloseBlocked {},
    ];
    let mut names = Vec::new();
    for e in &all {
        let v = serde_json::to_value(e).unwrap();
        assert_eq!(v["kind"], e.name(), "{v}");
        names.push(e.name());
    }
    assert_eq!(names, EVENT_NAMES);
}
