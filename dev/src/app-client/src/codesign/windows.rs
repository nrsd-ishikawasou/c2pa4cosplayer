// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-341 の Windows：Authenticode の確かめ（WinVerifyTrust と WINTRUST_ACTION_GENERIC_VERIFY_V2）と、葉の証明書の表示の名
//! （CertGetNameStringW の CERT_NAME_SIMPLE_DISPLAY_TYPE）。失効の確かめは行わない（網の無い所で使う持ち出しキット。段1設計
//! 決め124 の CS2）。依存は std と windows だけ（他の OS のターゲットの型の確かめ。段2設計 (56l) 9）。

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::core::PCWSTR;
use windows::Win32::Foundation::HWND;
use windows::Win32::Security::Cryptography::{CertGetNameStringW, CERT_NAME_SIMPLE_DISPLAY_TYPE};
use windows::Win32::Security::WinTrust::{
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
};

/// `path` の Authenticode の署名が通れば、葉の証明書の表示の名。署名が無い・通らない・名を取れない時は無し。
pub fn signer_of(path: &Path) -> Option<String> {
    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY：`data`・`file`・`wide` はこの関数の間だけ生き、WinVerifyTrust は呼びの間だけ読む。状態の手は下で閉じる。
    let status = unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        )
    };
    let name = if status == 0 { leaf_name(&data) } else { None };
    // 成否に依らず状態の手を閉じる（段2設計 CS7）
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY：同じ `data` で閉じるだけ。
    unsafe {
        WinVerifyTrust(
            HWND::default(),
            &mut action,
            &mut data as *mut WINTRUST_DATA as *mut core::ffi::c_void,
        );
    }
    name
}

/// 検証が通った時の状態から葉の証明書の表示の名。署名者の鎖の先頭の証明書を読み、null は辿らない（段2設計 CS8）。
/// SAFETY（中の区画の全部）：`data` は `WTD_STATEACTION_VERIFY` で 0 を返した WinVerifyTrust の状態で、閉じる前に呼ぶ。
fn leaf_name(data: &WINTRUST_DATA) -> Option<String> {
    let prov = unsafe { WTHelperProvDataFromStateData(data.hWVTStateData) };
    if prov.is_null() {
        return None;
    }
    let signer = unsafe { WTHelperGetProvSignerFromChain(prov, 0, false, 0) };
    if signer.is_null() {
        return None;
    }
    let chain = unsafe { (*signer).pasCertChain };
    if chain.is_null() || unsafe { (*signer).csCertChain } == 0 {
        return None;
    }
    let cert = unsafe { (*chain).pCert };
    if cert.is_null() {
        return None;
    }
    let len = unsafe { CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, None) };
    if len <= 1 {
        return None;
    }
    let mut buf = vec![0u16; len as usize];
    let n = unsafe {
        CertGetNameStringW(
            cert,
            CERT_NAME_SIMPLE_DISPLAY_TYPE,
            0,
            None,
            Some(buf.as_mut_slice()),
        )
    };
    let text = String::from_utf16_lossy(&buf[..(n as usize).saturating_sub(1)]);
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}
