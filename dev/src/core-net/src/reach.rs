// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-044：回線の復帰と従量制（第1章 4.2）。Linux は NetworkManager の D-Bus、Windows は `INetworkListManager` の事象と
//! `GetConnectionCost`、macOS は `NWPathMonitor`（段1設計 14、段2設計 2026-12-09）。監視は app-client が起動の時に
//! `start_watch` で始める（決め18）。回線の有無は監視の結果があればそれを、無ければ OS に聞く（D2）。従量は使う時に
//! OS に聞く（決め19）。OS に聞けなければ通じる・従量でないとみなす（偽の切断で網の処理を止めない。D1・E2）。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use core_common::error::{Category, Event};

type OnlineCallback = Box<dyn Fn() + Send + Sync>;

/// NetworkManager の `State`（NMState）。全接続は 70。
#[cfg(any(target_os = "linux", test))]
const NM_STATE_CONNECTED_GLOBAL: u32 = 70;
/// NetworkManager の `Metered`（NMMetered）：YES=1、GUESS_YES=3。
#[cfg(any(target_os = "linux", test))]
const NM_METERED_YES: u32 = 1;
#[cfg(any(target_os = "linux", test))]
const NM_METERED_GUESS_YES: u32 = 3;

#[cfg(any(target_os = "linux", test))]
pub(crate) fn nm_state_is_online(state: u32) -> bool {
    state >= NM_STATE_CONNECTED_GLOBAL
}
#[cfg(any(target_os = "linux", test))]
pub(crate) fn nm_metered_is_metered(m: u32) -> bool {
    m == NM_METERED_YES || m == NM_METERED_GUESS_YES
}

/// 監視で知った（通じるか、従量か）。
#[derive(Clone, Copy, Debug, Default)]
struct Known {
    online: Option<bool>,
    metered: Option<bool>,
}

pub struct Reachability {
    callbacks: Arc<Mutex<Vec<OnlineCallback>>>,
    known: Arc<Mutex<Known>>,
    /// OS に聞けなかった事を記録したか（NET-010 は1度だけ。段1設計 G3）。
    probe_failure_logged: AtomicBool,
}

fn net(n: u16) -> Event {
    Event::new(Category::NET, n)
}

impl Default for Reachability {
    fn default() -> Self {
        Reachability::new()
    }
}

/// 状態を覚え、切→入の時だけ回線の復帰を知らせる。従量は分かった時だけ覚える（分からないで上書きしない）。
fn apply(
    known: &Mutex<Known>,
    callbacks: &Mutex<Vec<OnlineCallback>>,
    online: bool,
    metered: Option<bool>,
) {
    let was = {
        let mut k = known.lock().unwrap();
        let was = k.online.replace(online);
        if metered.is_some() {
            k.metered = metered;
        }
        was
    };
    if online && was != Some(true) {
        for f in callbacks.lock().unwrap().iter() {
            f();
        }
    }
}

impl Reachability {
    pub fn new() -> Reachability {
        Reachability {
            callbacks: Arc::new(Mutex::new(Vec::new())),
            known: Arc::new(Mutex::new(Known::default())),
            probe_failure_logged: AtomicBool::new(false),
        }
    }

    /// OS に聞いた結果。`Ok(None)` はその OS に同期の口が無い（macOS。異常でない）。聞けなければ1度だけ記録に残す
    /// （台帳 NET-010「回線ありとみなして進む（記録に残す）」）。
    fn asked(&self, r: Result<Option<bool>, Event>) -> Option<bool> {
        r.unwrap_or_else(|e| {
            if !self.probe_failure_logged.swap(true, Ordering::Relaxed) {
                tracing::warn!(
                    error_number = %e.number_text(),
                    "cannot ask the OS for the network state; assume online and not metered"
                );
            }
            None
        })
    }

    /// 回線の復帰（切→入）で呼ぶ。
    pub fn on_online(&self, f: OnlineCallback) {
        self.callbacks.lock().unwrap().push(f);
    }

    /// OS の事象の代わり（試験）。従量は変えない。
    #[cfg(test)]
    pub(crate) fn notify_state(&self, online: bool) {
        apply(&self.known, &self.callbacks, online, None);
    }

    /// OS の事象の代わり（試験）。従量も受ける。
    #[cfg(test)]
    pub(crate) fn notify(&self, online: bool, metered: bool) {
        apply(&self.known, &self.callbacks, online, Some(metered));
    }

    /// 監視で知った状態。無ければ OS に聞く。聞けなければ通じるとみなす（D1・E2）。
    pub fn is_online(&self) -> bool {
        if let Some(o) = self.known.lock().unwrap().online {
            return o;
        }
        self.asked(platform::online()).unwrap_or(true)
    }

    /// 従量は使う時に OS に聞く（Linux・Windows は同期の口。従量の変化は網の事象を伴わない事がある。決め19）。
    /// 聞けなければ監視の最後の値（macOS は監視だけ）、それも無ければ従量でない。
    pub fn is_metered(&self) -> bool {
        if let Some(m) = self.asked(platform::metered()) {
            return m;
        }
        self.known.lock().unwrap().metered.unwrap_or(false)
    }

    /// 監視の最後の従量（試験。`is_metered` は機械の OS に聞くので試験では見ない）。
    #[cfg(test)]
    pub(crate) fn known_metered(&self) -> Option<bool> {
        self.known.lock().unwrap().metered
    }

    /// OS の監視を始める（app-client が起動の時に呼ぶ。決め18）。読めなければ NET-010（1時間ごとの刻みで続ける）。
    pub fn start_watch(&self) -> Result<(), Event> {
        let cbs = self.callbacks.clone();
        let known = self.known.clone();
        platform::watch(move |online, metered| apply(&known, &cbs, online, metered))
    }
}

/// OS に聞く口の答えそのまま（試験。Windows・macOS の口を CI のその OS で見る。段1設計 決め22）。Linux の試験は呼ばない。
#[cfg(test)]
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub(crate) fn ask_os() -> (Result<Option<bool>, Event>, Result<Option<bool>, Event>) {
    (platform::online(), platform::metered())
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

    fn property(name: &str) -> Result<u32, Event> {
        let conn = zbus::blocking::Connection::system().map_err(|_| net(10))?;
        proxy(&conn)?.get_property(name).map_err(|_| net(10))
    }

    /// Flatpak の砂箱の中か（system bus の NetworkManager に届かないので portal に聞く。段1設計 決め23）。
    fn sandboxed() -> bool {
        core_common::sandbox::in_flatpak(std::path::Path::new("/"))
    }

    fn session() -> Result<zbus::blocking::Connection, Event> {
        zbus::blocking::Connection::session().map_err(|_| net(10))
    }

    /// 回線あり（`State` が全接続。砂箱は portal の接続の段）。
    pub fn online() -> Result<Option<bool>, Event> {
        if sandboxed() {
            return super::portal::online(&session()?);
        }
        Ok(Some(nm_state_is_online(property("State")?)))
    }

    /// 従量制（`Metered` が YES・GUESS_YES。第1章 4.2 の `connection.metered` を NetworkManager がまとめた値。砂箱は
    /// portal の `GetMetered`）。
    pub fn metered() -> Result<Option<bool>, Event> {
        if sandboxed() {
            return super::portal::metered(&session()?);
        }
        Ok(Some(nm_metered_is_metered(property("Metered")?)))
    }

    /// `StateChanged` を待つスレッド。事象のたびに `Metered` も読み直して覚える（OS に聞けない時の `is_metered`
    /// の値。決め19）。砂箱は portal の `changed`。
    pub fn watch(f: impl Fn(bool, Option<bool>) + Send + Sync + 'static) -> Result<(), Event> {
        if sandboxed() {
            return super::portal::watch(session()?, f);
        }
        let conn = zbus::blocking::Connection::system().map_err(|_| net(10))?;
        let p = proxy(&conn)?;
        let signals = p.receive_signal("StateChanged").map_err(|_| net(10))?;
        std::thread::Builder::new()
            .name("net-reach".into())
            .spawn(move || {
                for msg in signals {
                    if let Ok(state) = msg.body().deserialize::<u32>() {
                        let metered = p
                            .get_property::<u32>("Metered")
                            .ok()
                            .map(nm_metered_is_metered);
                        f(nm_state_is_online(state), metered);
                    }
                }
            })
            .map_err(|_| net(10))?;
        Ok(())
    }
}

/// Flatpak の版の網の口：xdg-desktop-portal の NetworkMonitor（版2からの口。段1設計 決め23）。呼びの誤りは全部
/// NET-010（portal が無い・版1 の時も。今の NetworkManager の誤りと同じ扱い）。
#[cfg(target_os = "linux")]
pub(crate) mod portal {
    use super::*;

    const DEST: &str = "org.freedesktop.portal.Desktop";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const IFACE: &str = "org.freedesktop.portal.NetworkMonitor";
    /// 接続の段の「full network」（インターネットの全体に届く。NetworkManager の全接続に当たる）。
    const FULL_NETWORK: u32 = 4;

    fn call(conn: &zbus::blocking::Connection, method: &str) -> Result<zbus::Message, Event> {
        conn.call_method(Some(DEST), PATH, Some(IFACE), method, &())
            .map_err(|_| net(10))
    }

    /// 回線あり：接続の段が4。
    pub fn online(conn: &zbus::blocking::Connection) -> Result<Option<bool>, Event> {
        let level: u32 = call(conn, "GetConnectivity")?
            .body()
            .deserialize()
            .map_err(|_| net(10))?;
        Ok(Some(level == FULL_NETWORK))
    }

    /// 従量制：既定の接続が従量。
    pub fn metered(conn: &zbus::blocking::Connection) -> Result<Option<bool>, Event> {
        let m: bool = call(conn, "GetMetered")?
            .body()
            .deserialize()
            .map_err(|_| net(10))?;
        Ok(Some(m))
    }

    /// `changed`（引数なし）を待つスレッド。知らせのたびに段と従量を聞き直す。
    pub fn watch(
        conn: zbus::blocking::Connection,
        f: impl Fn(bool, Option<bool>) + Send + Sync + 'static,
    ) -> Result<(), Event> {
        let p = zbus::blocking::Proxy::new(&conn, DEST, PATH, IFACE).map_err(|_| net(10))?;
        let signals = p.receive_signal("changed").map_err(|_| net(10))?;
        std::thread::Builder::new()
            .name("net-reach".into())
            .spawn(move || {
                for _ in signals {
                    if let Ok(Some(on)) = online(&conn) {
                        f(on, metered(&conn).ok().flatten());
                    }
                }
            })
            .map_err(|_| net(10))?;
        Ok(())
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::core::{implement, Interface, HRESULT};
    use windows::Networking::Connectivity::{
        ConnectionProfile, NetworkConnectivityLevel, NetworkCostType, NetworkInformation,
    };
    use windows::Win32::Networking::NetworkListManager::{
        INetworkListManager, INetworkListManagerEvents, INetworkListManagerEvents_Impl,
        NetworkListManager, NLM_CONNECTIVITY, NLM_CONNECTIVITY_IPV4_INTERNET,
        NLM_CONNECTIVITY_IPV6_INTERNET,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, IConnectionPointContainer, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    /// 優先の接続の構成。`GetInternetConnectionProfile` は適した接続の構成が無ければ null を返し（Microsoft の文書）、
    /// windows-rs はそれを符号 0 の誤り（`Error::empty`）にする。null は回線なし（`None`）、他の誤りは分からない
    /// （NET-010。段2設計 E2）。
    fn profile() -> Result<Option<ConnectionProfile>, Event> {
        match NetworkInformation::GetInternetConnectionProfile() {
            Ok(p) => Ok(Some(p)),
            Err(e) if e.code() == HRESULT(0) => Ok(None),
            Err(_) => Err(net(10)),
        }
    }

    /// 回線あり：優先の接続がインターネットに届く（`InternetAccess`）。接続の構成が無ければ回線なし。
    pub fn online() -> Result<Option<bool>, Event> {
        let Some(profile) = profile()? else {
            return Ok(Some(false));
        };
        let level = profile.GetNetworkConnectivityLevel().map_err(|_| net(10))?;
        Ok(Some(level == NetworkConnectivityLevel::InternetAccess))
    }

    /// 第1章 4.2 の `GetConnectionCost`：費用の種類が Fixed・Variable、または Roaming・OverDataLimit なら従量。
    /// 接続の構成が無ければ従量でない（取得もしない）。
    pub fn metered() -> Result<Option<bool>, Event> {
        let Some(profile) = profile()? else {
            return Ok(Some(false));
        };
        let cost = profile.GetConnectionCost().map_err(|_| net(10))?;
        let t = cost.NetworkCostType().map_err(|_| net(10))?;
        Ok(Some(
            t == NetworkCostType::Fixed
                || t == NetworkCostType::Variable
                || cost.Roaming().map_err(|_| net(10))?
                || cost.OverDataLimit().map_err(|_| net(10))?,
        ))
    }

    /// `INetworkListManagerEvents` の受け手。IPv4・IPv6 の INTERNET の印で通じるかを決め、その時の費用も覚える。
    #[implement(INetworkListManagerEvents)]
    struct Sink {
        f: Box<dyn Fn(bool, Option<bool>) + Send + Sync>,
    }

    impl INetworkListManagerEvents_Impl for Sink_Impl {
        fn ConnectivityChanged(&self, c: NLM_CONNECTIVITY) -> windows::core::Result<()> {
            let internet = NLM_CONNECTIVITY_IPV4_INTERNET.0 | NLM_CONNECTIVITY_IPV6_INTERNET.0;
            (self.f)((c.0 & internet) != 0, metered().ok().flatten());
            Ok(())
        }
    }

    /// 専用のスレッドで MTA に入り、`NetworkListManager` の接続点に受け手を `Advise` して、受け手と接続点を持ったまま待つ
    /// （MTA の事象は COM のスレッドから来る）。
    pub fn watch(f: impl Fn(bool, Option<bool>) + Send + Sync + 'static) -> Result<(), Event> {
        let (tx, rx) = std::sync::mpsc::channel::<Result<(), Event>>();
        let f: Box<dyn Fn(bool, Option<bool>) + Send + Sync> = Box::new(f);
        std::thread::Builder::new()
            .name("net-reach".into())
            .spawn(move || {
                let advised = (|| {
                    // SAFETY: このスレッドで1回だけ MTA に入る。
                    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }
                        .ok()
                        .map_err(|_| net(10))?;
                    // SAFETY: CLSID と IID は windows の定数。
                    let nlm: INetworkListManager = unsafe {
                        CoCreateInstance(
                            &NetworkListManager,
                            None::<&windows::core::IUnknown>,
                            CLSCTX_ALL,
                        )
                    }
                    .map_err(|_| net(10))?;
                    let cpc: IConnectionPointContainer = nlm.cast().map_err(|_| net(10))?;
                    // SAFETY: IID は windows の定数。
                    let cp = unsafe { cpc.FindConnectionPoint(&INetworkListManagerEvents::IID) }
                        .map_err(|_| net(10))?;
                    let sink: INetworkListManagerEvents = Sink { f }.into();
                    // SAFETY: 受け手と接続点はこのスレッドが持ち続ける。
                    let cookie = unsafe { cp.Advise(&sink) }.map_err(|_| net(10))?;
                    Ok::<_, Event>((nlm, cp, sink, cookie))
                })();
                match advised {
                    Ok(keep) => {
                        let _ = tx.send(Ok(()));
                        let _keep = keep;
                        loop {
                            std::thread::park();
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                }
            })
            .map_err(|_| net(10))?;
        rx.recv().unwrap_or(Err(net(10)))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::c_void;

    use block2::RcBlock;
    use dispatch2::{DispatchQueue, DispatchRetained};

    // Network の枠組みの C の関数（束ねの crate は無い。数値と形は段2設計の3つの束ねで一致を確かめた）。
    #[link(name = "Network", kind = "framework")]
    unsafe extern "C" {
        fn nw_path_monitor_create() -> *mut c_void;
        fn nw_path_monitor_set_queue(monitor: *mut c_void, queue: *mut c_void);
        fn nw_path_monitor_set_update_handler(monitor: *mut c_void, handler: *mut c_void);
        fn nw_path_monitor_start(monitor: *mut c_void);
        fn nw_path_get_status(path: *mut c_void) -> u32;
        fn nw_path_is_expensive(path: *mut c_void) -> bool;
        fn nw_path_is_constrained(path: *mut c_void) -> bool;
    }
    /// `nw_path_status_satisfied`。
    const NW_PATH_STATUS_SATISFIED: u32 = 1;

    /// 同期の口は無い（`NWPathMonitor` の知らせだけ。異常でない）。
    pub fn online() -> Result<Option<bool>, Event> {
        Ok(None)
    }

    /// 同期の口は無い（監視の最後の値を使う）。
    pub fn metered() -> Result<Option<bool>, Event> {
        Ok(None)
    }

    /// `NWPathMonitor` を直列のキューで始める。経路のどの変化（費用の印を含む）でも知らせが来る。監視はアプリの間
    /// ずっと持つ（取り消さない）。
    pub fn watch(f: impl Fn(bool, Option<bool>) + Send + Sync + 'static) -> Result<(), Event> {
        let queue = DispatchQueue::new("jp.nrsd.c2pa4cosplayer.net-reach", None);
        let block = RcBlock::new(move |path: *mut c_void| {
            if path.is_null() {
                return;
            }
            // SAFETY: path は更新の受け手の中でだけ使い、手放さない。
            let online = unsafe { nw_path_get_status(path) } == NW_PATH_STATUS_SATISFIED;
            let metered = unsafe { nw_path_is_expensive(path) || nw_path_is_constrained(path) };
            f(online, Some(metered));
        });
        // SAFETY: monitor は作った物、queue と block は下で手放さずに持ち続ける。
        unsafe {
            let monitor = nw_path_monitor_create();
            if monitor.is_null() {
                return Err(net(10));
            }
            nw_path_monitor_set_queue(
                monitor,
                DispatchRetained::as_ptr(&queue).as_ptr().cast::<c_void>(),
            );
            nw_path_monitor_set_update_handler(monitor, RcBlock::as_ptr(&block).cast::<c_void>());
            nw_path_monitor_start(monitor);
        }
        std::mem::forget(block);
        std::mem::forget(queue);
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::*;

    pub fn online() -> Result<Option<bool>, Event> {
        Err(net(10))
    }
    pub fn metered() -> Result<Option<bool>, Event> {
        Err(net(10))
    }
    pub fn watch(_f: impl Fn(bool, Option<bool>) + Send + Sync + 'static) -> Result<(), Event> {
        Err(net(10))
    }
}
