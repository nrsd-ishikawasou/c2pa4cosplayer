// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-044：回線の復帰と従量制（第1章 4.2）。Linux は NetworkManager の D-Bus。Windows・macOS は未実装（段1設計 8。失敗する試験）。

use std::sync::{Arc, Mutex};

use core_common::error::{Category, Event};

pub type OnlineCallback = Box<dyn Fn() + Send + Sync>;

/// NetworkManager の `State`（NMState）。全接続は 70。
pub const NM_STATE_CONNECTED_GLOBAL: u32 = 70;
/// NetworkManager の `Metered`（NMMetered）：YES=1、GUESS_YES=3。
pub const NM_METERED_YES: u32 = 1;
pub const NM_METERED_GUESS_YES: u32 = 3;

pub fn nm_state_is_online(state: u32) -> bool {
    state >= NM_STATE_CONNECTED_GLOBAL
}
pub fn nm_metered_is_metered(m: u32) -> bool {
    m == NM_METERED_YES || m == NM_METERED_GUESS_YES
}

pub struct Reachability {
    callbacks: Arc<Mutex<Vec<OnlineCallback>>>,
    online: Arc<Mutex<Option<bool>>>,
}

fn net(n: u16) -> Event {
    Event::new(Category::NET, n)
}

impl Default for Reachability {
    fn default() -> Self {
        Reachability::new()
    }
}

impl Reachability {
    pub fn new() -> Reachability {
        Reachability {
            callbacks: Arc::new(Mutex::new(Vec::new())),
            online: Arc::new(Mutex::new(None)),
        }
    }

    /// 回線の復帰（切→入）で呼ぶ。
    pub fn on_online(&self, f: OnlineCallback) {
        self.callbacks.lock().unwrap().push(f);
    }

    /// OS の事象を受けたときに呼ぶ（試験と OS ごとの監視が使う）。
    pub fn notify_state(&self, online: bool) {
        let was = self.online.lock().unwrap().replace(online);
        if online && was != Some(true) {
            for f in self.callbacks.lock().unwrap().iter() {
                f();
            }
        }
    }

    /// 最後に知った状態。OS に聞けていなければ `probe` の結果。
    pub fn is_online(&self) -> bool {
        if let Some(o) = *self.online.lock().unwrap() {
            return o;
        }
        match platform::probe() {
            Ok((online, _)) => {
                *self.online.lock().unwrap() = Some(online);
                online
            }
            Err(_) => true,
        }
    }

    pub fn is_metered(&self) -> bool {
        platform::probe().map(|(_, m)| m).unwrap_or(false)
    }

    /// OS の監視を始める（Linux：`StateChanged` を待つスレッド）。読めなければ NET-010。
    pub fn start_watch(&self) -> Result<(), Event> {
        let cbs = self.callbacks.clone();
        let online = self.online.clone();
        platform::watch(move |state_online| {
            let was = online.lock().unwrap().replace(state_online);
            if state_online && was != Some(true) {
                for f in cbs.lock().unwrap().iter() {
                    f();
                }
            }
        })
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;

    fn proxy(conn: &zbus::blocking::Connection) -> Result<zbus::blocking::Proxy<'static>, Event> {
        zbus::blocking::Proxy::new(
            conn,
            "org.freedesktop.NetworkManager",
            "/org/freedesktop/NetworkManager",
            "org.freedesktop.NetworkManager",
        )
        .map_err(|_| net(10))
    }

    /// （回線あり, 従量制）。
    pub fn probe() -> Result<(bool, bool), Event> {
        let conn = zbus::blocking::Connection::system().map_err(|_| net(10))?;
        let p = proxy(&conn)?;
        let state: u32 = p.get_property("State").map_err(|_| net(10))?;
        let metered: u32 = p.get_property("Metered").map_err(|_| net(10))?;
        Ok((nm_state_is_online(state), nm_metered_is_metered(metered)))
    }

    pub fn watch(f: impl Fn(bool) + Send + 'static) -> Result<(), Event> {
        let conn = zbus::blocking::Connection::system().map_err(|_| net(10))?;
        let p = proxy(&conn)?;
        let signals = p.receive_signal("StateChanged").map_err(|_| net(10))?;
        std::thread::Builder::new()
            .name("net-reach".into())
            .spawn(move || {
                for msg in signals {
                    if let Ok(state) = msg.body().deserialize::<u32>() {
                        f(nm_state_is_online(state));
                    }
                }
            })
            .map_err(|_| net(10))?;
        Ok(())
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;

    /// 未実装（段1設計 8）：Windows は INetworkListManager・GetConnectionCost、macOS は NWPathMonitor。
    pub fn probe() -> Result<(bool, bool), Event> {
        Err(net(10))
    }
    pub fn watch(_f: impl Fn(bool) + Send + 'static) -> Result<(), Event> {
        Err(net(10))
    }
}
