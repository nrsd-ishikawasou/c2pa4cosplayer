// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-092：OS の本人の確かめ（第2章 7.4）。Linux は polkit、置けなければ PAM。Windows・macOS は未実装（穴）。

use core_common::error::Event;

/// polkit の action（`/usr/share/polkit-1/actions` に置く）。
pub(crate) const POLKIT_ACTION: &str = "jp.nrsd.c2pa4cosplayer.verify";
/// PAM のサービス名（第2章 7.4）。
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
    /// OS の確かめ（対話あり）。`enabled` は設定 G-20。自動の処理は呼ばない。
    pub fn os_user_verify(enabled: bool, reason: &str) -> Result<AuthOutcome, Event> {
        if !enabled {
            return Ok(AuthOutcome::Verified);
        }
        platform::verify(reason)
    }

    /// 合言葉での確かめ（PAM。polkit が使えない時）。`password` は画面が集める。
    pub fn verify_with_password(password: &str) -> Result<AuthOutcome, Event> {
        platform::verify_password(password)
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::collections::HashMap;
    use zbus::zvariant::Value;

    /// `/proc/self/stat` の22番目（起動の時刻。clock ticks）。
    fn start_time() -> Option<u64> {
        let s = std::fs::read_to_string("/proc/self/stat").ok()?;
        let after = s.rsplit(')').next()?;
        after.split_whitespace().nth(19)?.parse().ok()
    }

    pub fn verify(_reason: &str) -> Result<AuthOutcome, Event> {
        let Ok(conn) = zbus::blocking::Connection::system() else {
            return Ok(AuthOutcome::NeedsPassword);
        };
        let Ok(proxy) = zbus::blocking::Proxy::new(
            &conn,
            "org.freedesktop.PolicyKit1",
            "/org/freedesktop/PolicyKit1/Authority",
            "org.freedesktop.PolicyKit1.Authority",
        ) else {
            return Ok(AuthOutcome::NeedsPassword);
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
            Ok((authorized, _challenge, _)) => Ok(if authorized {
                AuthOutcome::Verified
            } else {
                AuthOutcome::Denied
            }),
            Err(e) => {
                tracing::info!(error = %e, "polkit");
                Ok(AuthOutcome::NeedsPassword)
            }
        }
    }

    /// libpam.so.0 を実行時に読む（見出しもリンクも要らない）。
    pub fn verify_password(password: &str) -> Result<AuthOutcome, Event> {
        pam::authenticate(PAM_SERVICE, password)
    }

    mod pam {
        use super::*;
        use crate::aut;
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

        fn user_name() -> Option<String> {
            std::env::var("USER").ok().or_else(|| {
                let uid = unsafe { libc::getuid() };
                let pw = unsafe { libc::getpwuid(uid) };
                if pw.is_null() {
                    None
                } else {
                    Some(
                        unsafe { CStr::from_ptr((*pw).pw_name) }
                            .to_string_lossy()
                            .into_owned(),
                    )
                }
            })
        }

        pub fn authenticate(service: &str, password: &str) -> Result<AuthOutcome, Event> {
            let Ok(lib) = (unsafe { libloading::Library::new("libpam.so.0") }) else {
                return Ok(AuthOutcome::NotSupported);
            };
            let (start, auth, end) = unsafe {
                let s: libloading::Symbol<PamStart> =
                    lib.get(b"pam_start\0").map_err(|_| aut(3))?;
                let a: libloading::Symbol<PamAuth> =
                    lib.get(b"pam_authenticate\0").map_err(|_| aut(3))?;
                let e: libloading::Symbol<PamEnd> = lib.get(b"pam_end\0").map_err(|_| aut(3))?;
                (*s, *a, *e)
            };
            let Some(user) = user_name() else {
                return Ok(AuthOutcome::NotSupported);
            };
            let c_service = CString::new(service).map_err(|_| aut(3))?;
            let c_user = CString::new(user).map_err(|_| aut(3))?;
            let c_pass = CString::new(password).map_err(|_| aut(3))?;
            let pam_conv = PamConv {
                conv: Some(conv),
                appdata_ptr: &c_pass as *const CString as *mut c_void,
            };
            let mut handle: *mut c_void = std::ptr::null_mut();
            let rc = unsafe { start(c_service.as_ptr(), c_user.as_ptr(), &pam_conv, &mut handle) };
            if rc != PAM_SUCCESS || handle.is_null() {
                return Ok(AuthOutcome::NotSupported);
            }
            let rc = unsafe { auth(handle, 0) };
            unsafe { end(handle, rc) };
            Ok(if rc == PAM_SUCCESS {
                AuthOutcome::Verified
            } else {
                AuthOutcome::Denied
            })
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use super::*;
    use crate::aut;
    /// 未実装（段1設計 6）：Windows は IUserConsentVerifierInterop、macOS は LAContext。
    pub fn verify(_reason: &str) -> Result<AuthOutcome, Event> {
        Err(aut(3))
    }
    pub fn verify_password(_password: &str) -> Result<AuthOutcome, Event> {
        Err(aut(3))
    }
}
