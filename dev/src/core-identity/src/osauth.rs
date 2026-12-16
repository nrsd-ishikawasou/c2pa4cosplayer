// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-092：OS の本人の確かめ（第2章 7.4。段1設計 決め6・29）。Linux は polkit、置けなければ PAM（Flatpak の砂箱は
//! 対応しない）。macOS は LocalAuthentication、Windows は Windows Hello（UserConsentVerifier）。OS の呼び出しの誤りは
//! 「対応しない」（断られたにすると、確かめを切る設定も通らず閉じ込めになる。決め29）。

use core_common::error::Event;

/// polkit の action（`/usr/share/polkit-1/actions` に置く）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const POLKIT_ACTION: &str = "jp.nrsd.c2pa4cosplayer.verify";
/// PAM のサービス名（第2章 7.4）。
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const PAM_SERVICE: &str = "login";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthOutcome {
    /// 確かめに通った。
    Verified,
    /// 利用者が断った、または合わなかった（AUT-003）。
    Denied,
    /// OS が対応しない（求めない。第2章 7.4）。
    NotSupported,
    /// polkit が使えず、合言葉での確かめ（PAM）が要る。
    NeedsPassword,
}

pub struct OsAuth;

impl OsAuth {
    /// OS の確かめ（対話あり）。`enabled` は設定 G-20。`reason` は窓に示す利用者の言語の文（macOS・Windows。呼ぶ側が
    /// 文言から作る）。空白だけなら呼ばずに断られた（macOS は空の理由で例外になる）。自動の処理は呼ばない。
    pub fn os_user_verify(enabled: bool, reason: &str) -> Result<AuthOutcome, Event> {
        if !enabled {
            return Ok(AuthOutcome::Verified);
        }
        if reason.trim().is_empty() {
            return Ok(AuthOutcome::Denied);
        }
        Ok(platform::verify(reason))
    }

    /// 合言葉での確かめ（PAM。polkit が使えない Linux）。`password` は画面が集める。ほかの OS は対応しない。
    pub fn verify_with_password(password: &str) -> Result<AuthOutcome, Event> {
        Ok(platform::verify_password(password))
    }

    /// 窓を出さずに、この OS で確かめが使えるか（試験）。
    #[cfg(test)]
    pub(crate) fn probe() -> bool {
        platform::probe()
    }

    /// PAM に渡す利用者の名（試験。段1設計 決め49）。
    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn pam_user() -> Option<String> {
        platform::pam_user()
    }
}

/// 答えの判定（OS を問わない。段2設計の決め29 の 2）。
pub(crate) mod judge {
    use super::AuthOutcome::{self, *};
    use std::path::Path;

    /// polkit の `CheckAuthorization` の答え。agent が居なければ challenge の結果がそのまま返り、利用者が窓を閉じた時は
    /// 詳細に `polkit.dismissed`（polkit の polkitbackendinteractiveauthority.c）。
    #[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
    pub fn polkit(authorized: bool, challenge: bool, dismissed: bool) -> AuthOutcome {
        if authorized {
            Verified
        } else if dismissed {
            Denied
        } else if challenge {
            NeedsPassword
        } else {
            Denied
        }
    }

    /// `pam_authenticate` の戻り（Linux-PAM の _pam_types.h）。断られたのは `PAM_PERM_DENIED`(6)・`PAM_AUTH_ERR`(7)・
    /// `PAM_MAXTRIES`(11)。ほか（資料に届かない・仕組みの誤り）は対応しない。
    #[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
    pub fn pam(rc: i32) -> AuthOutcome {
        match rc {
            0 => Verified,
            6 | 7 | 11 => Denied,
            _ => NotSupported,
        }
    }

    /// macOS の `evaluatePolicy` の返り（`None` は成功、`Some` は LAError の番号）。`PasscodeNotSet`(-5)・
    /// `NotInteractive`(-1004) は対応しない、ほかは断られた。
    #[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
    pub fn macos(code: Option<isize>) -> AuthOutcome {
        match code {
            None => Verified,
            Some(-5) | Some(-1004) => NotSupported,
            Some(_) => Denied,
        }
    }

    /// Windows の `UserConsentVerifierAvailability`。`None` は確かめを試す（`Available`(0)・`DeviceBusy`(4)）。
    #[cfg_attr(not(any(test, windows)), allow(dead_code))]
    pub fn windows_availability(v: i32) -> Option<AuthOutcome> {
        match v {
            0 | 4 => None,
            _ => Some(NotSupported),
        }
    }

    /// Windows の `UserConsentVerificationResult`。`DeviceBusy`(4)・`RetriesExhausted`(5)・`Canceled`(6) は断られた。
    #[cfg_attr(not(any(test, windows)), allow(dead_code))]
    pub fn windows_result(v: i32) -> AuthOutcome {
        match v {
            0 => Verified,
            4..=6 => Denied,
            _ => NotSupported,
        }
    }

    /// Flatpak の砂箱の中か（規則は core-common の `sandbox::in_flatpak`。ごみ箱へ移す道と同じ。core-case の段1設計
    /// 決め59）。
    #[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
    pub fn in_flatpak(root: &Path) -> bool {
        core_common::sandbox::in_flatpak(root)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::collections::HashMap;
    use std::path::Path;
    use zbus::zvariant::Value;

    /// `/proc/self/stat` の22番目（起動の時刻。clock ticks）。
    fn start_time() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/stat").ok()?;
        let after = s.rsplit(')').next()?;
        after.split_whitespace().nth(19)?.parse().ok()
    }

    /// Flatpak の砂箱は system bus の polkit にも PAM の setuid の補助にも届かない（段1設計 決め29）。
    fn sandboxed() -> bool {
        judge::in_flatpak(Path::new("/"))
    }

    pub fn verify(_reason: &str) -> AuthOutcome {
        if sandboxed() {
            return AuthOutcome::NotSupported;
        }
        let Ok(conn) = zbus::blocking::Connection::system() else {
            return AuthOutcome::NeedsPassword;
        };
        let Ok(proxy) = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.PolicyKit1",
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
        ) else {
            return AuthOutcome::NeedsPassword;
        };
        let mut details: HashMap<&str, Value<'_>> = HashMap::new();
        details.insert("pid", Value::U32(std::process::id()));
        details.insert("start-time", Value::U64(start_time().unwrap_or(0)));
        let subject = ("unix-process", details);
        let no_details: HashMap<&str, &str> = HashMap::new();
        let flags: u32 = 1; // AllowUserInteraction
        let r: Result<(bool, bool, HashMap<String, String>), _> = proxy.call(
            "CheckAuthorization",
            &(subject, POLKIT_ACTION, no_details, flags, ""),
        );
        match r {
            Ok((authorized, challenge, d)) => judge::polkit(
                authorized,
                challenge,
                d.get("polkit.dismissed").is_some_and(|v| v == "true"),
            ),
            Err(e) => {
                tracing::info!(error = %e, "polkit");
                AuthOutcome::NeedsPassword
            }
        }
    }

    /// libpam.so.0 を実行時に読む（見出しもリンクも要らない）。
    pub fn verify_password(password: &str) -> AuthOutcome {
        if sandboxed() {
            return AuthOutcome::NotSupported;
        }
        pam::authenticate(PAM_SERVICE, password)
    }

    #[cfg(test)]
    pub fn probe() -> bool {
        !sandboxed()
    }

    #[cfg(test)]
    pub fn pam_user() -> Option<String> {
        pam::user_name().and_then(|c| c.into_string().ok())
    }

    mod pam {
        use super::*;
        use libc::{c_char, c_int, c_void};
        use std::ffi::{CStr, CString};

        #[repr(C)]
        struct PamMessage {
            msg_style: c_int,
            msg: *const c_char,
        }
        #[repr(C)]
        struct PamResponse {
            resp: *mut c_char,
            resp_retcode: c_int,
        }
        #[repr(C)]
        struct PamConv {
            conv: Option<
                unsafe extern "C" fn(
                    c_int,
                    *mut *const PamMessage,
                    *mut *mut PamResponse,
                    *mut c_void,
                ) -> c_int,
            >,
            appdata_ptr: *mut c_void,
        }
        const PAM_SUCCESS: c_int = 0;
        const PAM_PROMPT_ECHO_OFF: c_int = 1;
        const PAM_CONV_ERR: c_int = 19;

        unsafe extern "C" fn conv(
            n: c_int,
            msgs: *mut *const PamMessage,
            out: *mut *mut PamResponse,
            data: *mut c_void,
        ) -> c_int {
            if n <= 0 || msgs.is_null() || out.is_null() || data.is_null() {
                return PAM_CONV_ERR;
            }
            let password = &*(data as *const CString);
            let resp =
                libc::calloc(n as usize, std::mem::size_of::<PamResponse>()) as *mut PamResponse;
            if resp.is_null() {
                return PAM_CONV_ERR;
            }
            for i in 0..n as usize {
                let m = *msgs.add(i);
                if (*m).msg_style == PAM_PROMPT_ECHO_OFF {
                    (*resp.add(i)).resp = libc::strdup(password.as_ptr());
                }
            }
            *out = resp;
            PAM_SUCCESS
        }

        type PamStart = unsafe extern "C" fn(
            *const c_char,
            *const c_char,
            *const PamConv,
            *mut *mut c_void,
        ) -> c_int;
        type PamAuth = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
        type PamEnd = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;

        /// 工程の実の uid の passwd の名（段1設計 決め49）。環境変数（USER 等）は起こし方で何でも入るので読まない。
        /// getpwuid は糸に安全でなくてよい（POSIX）ので getpwuid_r。名は C の字のまま返す（UTF-8 に直して写さない）。
        pub(super) fn user_name() -> Option<CString> {
            // SAFETY: getuid は失敗しない
            let uid = unsafe { libc::getuid() };
            let mut len = 1024usize;
            loop {
                let mut buf = vec![0 as libc::c_char; len];
                // SAFETY: passwd の欄は字の指しと数だけで、零で初めてよい
                let mut pwd: libc::passwd = unsafe { std::mem::zeroed() };
                let mut found: *mut libc::passwd = std::ptr::null_mut();
                // SAFETY: buf と pwd はこの呼びの間生き、成功なら found は pwd を指し、名は buf の中の NUL で終わる字
                let rc = unsafe {
                    libc::getpwuid_r(uid, &mut pwd, buf.as_mut_ptr(), buf.len(), &mut found)
                };
                if rc == libc::ERANGE && len < 1 << 20 {
                    len *= 2;
                    continue;
                }
                if rc != 0 || found.is_null() || pwd.pw_name.is_null() {
                    return None;
                }
                // SAFETY: 上のとおり pw_name は buf の中の NUL で終わる字で、buf はここで生きている
                return Some(unsafe { CStr::from_ptr(pwd.pw_name) }.to_owned());
            }
        }

        /// 読めない・記号が無い・始められない時は対応しない（段1設計 決め29）。戻りは `judge::pam`。
        pub fn authenticate(service: &str, password: &str) -> AuthOutcome {
            let Ok(lib) = (unsafe { libloading::Library::new("libpam.so.0") }) else {
                return AuthOutcome::NotSupported;
            };
            let syms = unsafe {
                (|| -> Result<(PamStart, PamAuth, PamEnd), libloading::Error> {
                    let s: libloading::Symbol<PamStart> = lib.get(b"pam_start\0")?;
                    let a: libloading::Symbol<PamAuth> = lib.get(b"pam_authenticate\0")?;
                    let e: libloading::Symbol<PamEnd> = lib.get(b"pam_end\0")?;
                    Ok((*s, *a, *e))
                })()
            };
            let Ok((start, auth, end)) = syms else {
                return AuthOutcome::NotSupported;
            };
            let Some(c_user) = user_name() else {
                return AuthOutcome::NotSupported;
            };
            let Ok(c_service) = CString::new(service) else {
                return AuthOutcome::NotSupported;
            };
            // 合言葉に NUL を含めば、どの利用者の合言葉にも合わない
            let Ok(c_pass) = CString::new(password) else {
                return AuthOutcome::Denied;
            };
            let pam_conv = PamConv {
                conv: Some(conv),
                appdata_ptr: &c_pass as *const CString as *mut c_void,
            };
            let mut handle: *mut c_void = std::ptr::null_mut();
            let rc = unsafe { start(c_service.as_ptr(), c_user.as_ptr(), &pam_conv, &mut handle) };
            if rc != PAM_SUCCESS || handle.is_null() {
                return AuthOutcome::NotSupported;
            }
            let rc = unsafe { auth(handle, 0) };
            unsafe { end(handle, rc) };
            judge::pam(rc)
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use block2::RcBlock;
    use objc2::runtime::Bool;
    use objc2_foundation::{NSError, NSString};
    use objc2_local_authentication::{LAContext, LAPolicy};

    /// LocalAuthentication の `deviceOwnerAuthentication`（Touch ID、無ければログインのパスワード。第2章 7.4）。
    pub fn verify(reason: &str) -> AuthOutcome {
        // SAFETY: LAContext は作った糸に縛られず、問いと確かめはどの糸からも呼べる。返りの block は別の列で呼ばれる。
        let ctx = unsafe { LAContext::new() };
        if let Err(e) = unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication) }
        {
            tracing::info!(code = e.code(), "LocalAuthentication unavailable");
            return AuthOutcome::NotSupported;
        }
        let (tx, rx) = std::sync::mpsc::channel::<Option<isize>>();
        let reply = RcBlock::new(move |ok: Bool, err: *mut NSError| {
            let code = if ok.as_bool() {
                None
            } else if err.is_null() {
                Some(0)
            } else {
                // SAFETY: 返りの間だけ有効な誤り。番号だけを写す。
                Some(unsafe { (*err).code() })
            };
            let _ = tx.send(code);
        });
        let text = NSString::from_str(reason);
        // SAFETY: 理由は空でない（`os_user_verify` が確かめた）。返りの block は送るだけ。
        unsafe {
            ctx.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication,
                &text,
                &reply,
            )
        };
        match rx.recv() {
            Ok(code) => judge::macos(code),
            Err(_) => AuthOutcome::NotSupported,
        }
    }

    pub fn verify_password(_password: &str) -> AuthOutcome {
        AuthOutcome::NotSupported
    }

    #[cfg(test)]
    pub fn probe() -> bool {
        let ctx = unsafe { LAContext::new() };
        unsafe { ctx.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication) }.is_ok()
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::core::{factory, BOOL, HSTRING};
    use windows::Security::Credentials::UI::{UserConsentVerificationResult, UserConsentVerifier};
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::WinRT::IUserConsentVerifierInterop;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, IsWindowVisible,
        GW_OWNER,
    };
    use windows_future::IAsyncOperation;

    fn window_pid(h: HWND) -> u32 {
        let mut pid = 0u32;
        // SAFETY: 窓の持ち主の process の番号を読むだけ。
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        pid
    }

    struct Find {
        pid: u32,
        found: Option<HWND>,
    }

    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `own_window` が渡した `Find` を指す（EnumWindows の間だけ）。
        let f = unsafe { &mut *(l.0 as *mut Find) };
        let visible = unsafe { IsWindowVisible(h) }.as_bool();
        let owned = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| !o.is_invalid());
        if visible && !owned && window_pid(h) == f.pid {
            f.found = Some(h);
            return BOOL(0);
        }
        BOOL(1)
    }

    /// 確かめの窓の親：前面の窓が自分の process の物ならそれ、違えば自分の見える最上位の窓（段1設計 決め29 の IA2）。
    fn own_window() -> Option<HWND> {
        let pid = std::process::id();
        let fg = unsafe { GetForegroundWindow() };
        if !fg.is_invalid() && window_pid(fg) == pid {
            return Some(fg);
        }
        let mut f = Find { pid, found: None };
        // 見つけて止めた時も誤りを返すので、戻りは見ない
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize)) };
        f.found
    }

    fn request(reason: &str) -> windows::core::Result<UserConsentVerificationResult> {
        let msg = HSTRING::from(reason);
        match own_window() {
            Some(hwnd) => {
                let interop = factory::<UserConsentVerifier, IUserConsentVerifierInterop>()?;
                // SAFETY: 自分の process の窓を親に渡す。
                let op: IAsyncOperation<UserConsentVerificationResult> =
                    unsafe { interop.RequestVerificationForWindowAsync(hwnd, &msg)? };
                op.join()
            }
            None => UserConsentVerifier::RequestVerificationAsync(&msg)?.join(),
        }
    }

    /// Windows Hello（PIN・顔・指紋。第2章 7.4）。
    pub fn verify(reason: &str) -> AuthOutcome {
        let avail = match UserConsentVerifier::CheckAvailabilityAsync().and_then(|op| op.join()) {
            Ok(a) => a,
            Err(e) => {
                tracing::info!(error = %e, "Windows Hello unavailable");
                return AuthOutcome::NotSupported;
            }
        };
        if let Some(o) = judge::windows_availability(avail.0) {
            return o;
        }
        match request(reason) {
            Ok(r) => judge::windows_result(r.0),
            Err(e) => {
                tracing::info!(error = %e, "Windows Hello");
                AuthOutcome::NotSupported
            }
        }
    }

    pub fn verify_password(_password: &str) -> AuthOutcome {
        AuthOutcome::NotSupported
    }

    #[cfg(test)]
    pub fn probe() -> bool {
        UserConsentVerifier::CheckAvailabilityAsync()
            .and_then(|op| op.join())
            .is_ok()
    }
}

/// 対象の3つの OS（第9章 2.1）のほかは対応しない。
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod platform {
    use super::*;
    pub fn verify(_reason: &str) -> AuthOutcome {
        AuthOutcome::NotSupported
    }
    pub fn verify_password(_password: &str) -> AuthOutcome {
        AuthOutcome::NotSupported
    }
    #[cfg(test)]
    pub fn probe() -> bool {
        false
    }
}
