// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! Flatpak の版の鍵の秘密（xdg-desktop-portal の `org.freedesktop.portal.Secret`。段1設計 決め43）。砂箱から
//! Secret Service に届かないので、portal の `RetrieveSecret(h fd, a{sv}) → o` でアプリごとの秘密（ホストの利用者の
//! 鍵束が持つ）を fd に書いてもらい、Request の `Response(u, a{sv})`（0 が成功）を待つ。

use std::collections::HashMap;
use std::io::Read;
use std::time::Duration;

use core_common::error::Event;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};
use zeroize::Zeroizing;

use crate::aut;

const DEST: &str = "org.freedesktop.portal.Desktop";
const PATH: &str = "/org/freedesktop/portal/desktop";
const IFACE: &str = "org.freedesktop.portal.Secret";
const REQUEST: &str = "org.freedesktop.portal.Request";

/// 秘密と、portal が `results` に返した `token`（次の呼びに渡す）。portal が無い・断った・時間切れ・空の秘密は
/// AUT-002（鍵保管が読めない）。
pub fn retrieve(
    conn: &zbus::blocking::Connection,
    token: Option<&str>,
    timeout: Duration,
) -> Result<(Zeroizing<Vec<u8>>, Option<String>), Event> {
    let fail = |_| aut(2);
    // 呼ぶ前に Response の受けを始める（portal の文書が勧める順。道は呼んだ後に返る handle で選ぶ。決め43 SP3）
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(REQUEST)
        .map_err(|_| aut(2))?
        .member("Response")
        .map_err(|_| aut(2))?
        .build();
    let signals =
        zbus::blocking::MessageIterator::for_match_rule(rule, conn, Some(16)).map_err(fail)?;
    let (reader, writer) = std::io::pipe().map_err(|_| aut(2))?;
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| aut(2))?;
    let handle_token = format!("c2pa4cosplayer{}", core_common::hash::hex(&nonce));
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(handle_token.as_str()));
    if let Some(t) = token {
        options.insert("token", Value::from(t));
    }
    let reply = conn
        .call_method(
            Some(DEST),
            PATH,
            Some(IFACE),
            "RetrieveSecret",
            &(zbus::zvariant::Fd::from(&writer), options),
        )
        .map_err(fail)?;
    // こちらの書き口を閉じる（portal の側が書いて閉じれば読み口が終わる。SP4）
    drop(writer);
    let handle: OwnedObjectPath = reply.body().deserialize().map_err(fail)?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("portal-secret".into())
        .spawn(move || {
            let mut reader = reader;
            for msg in signals {
                let Ok(msg) = msg else { continue };
                if msg.header().path().map(|p| p.as_str()) != Some(handle.as_str()) {
                    continue;
                }
                let got = msg
                    .body()
                    .deserialize::<(u32, HashMap<String, OwnedValue>)>()
                    .ok()
                    .filter(|(code, _)| *code == 0)
                    .and_then(|(_, results)| {
                        let token = results
                            .get("token")
                            .and_then(|v| String::try_from(v.clone()).ok());
                        let mut secret = Zeroizing::new(Vec::new());
                        let read = reader.read_to_end(&mut secret).is_ok() && !secret.is_empty();
                        read.then_some((secret, token))
                    });
                let _ = tx.send(got);
                return;
            }
        })
        .map_err(|_| aut(2))?;
    rx.recv_timeout(timeout)
        .ok()
        .flatten()
        .ok_or_else(|| aut(2))
}
