// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 取り外せる媒体の検出の Windows・macOS の口（第8章 5.5「置き場の検出」。段1設計 決め53）。Linux は destinations.rs の
//! UDisks2 と sysfs。crate の他の型に依らない（他の OS の target でこの1ファイルを組んで確かめられるように）。

#[cfg(any(windows, target_os = "macos"))]
use std::path::PathBuf;

/// 載っている取り外せる媒体の（道、名）。Windows は `GetLogicalDrives` の各ドライブのうち `GetDriveTypeW` が
/// `DRIVE_REMOVABLE` で、巻の情報が読める物（媒体の無いカードの読み手を除く）。名は巻の名、無ければ `X:`。
#[cfg(windows)]
pub(crate) fn mounted() -> Result<Vec<(PathBuf, String)>, String> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    };
    use windows::Win32::System::WindowsProgramming::DRIVE_REMOVABLE;
    // SAFETY: 引数の無い問い合わせ
    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err("GetLogicalDrives failed".to_string());
    }
    let mut out = Vec::new();
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{}:\\", char::from(b'A' + i as u8));
        let h = HSTRING::from(root.as_str());
        // SAFETY: h は呼びの間だけ借りる NUL 終わりの字
        if unsafe { GetDriveTypeW(&h) } != DRIVE_REMOVABLE {
            continue;
        }
        let mut name = [0u16; 261];
        // SAFETY: name は呼びの間だけ借りる領域。媒体が無ければ誤りを返す
        if unsafe { GetVolumeInformationW(&h, Some(&mut name), None, None, None, None) }.is_err() {
            continue;
        }
        let len = name.iter().position(|&c| c == 0).unwrap_or(name.len());
        let label = String::from_utf16_lossy(&name[..len]);
        let label = if label.is_empty() {
            root[..2].to_string()
        } else {
            label
        };
        out.push((PathBuf::from(&root), label));
    }
    Ok(out)
}

/// 載っている取り外せる媒体の（道、名）。macOS は `getmntinfo` の載っている物のうち、DiskArbitration の説明の
/// `MediaRemovable` か `MediaEjectable` が真の物（根 `/` は除く）。名は載せた場所の名（Linux と同じ）。
#[cfg(target_os = "macos")]
pub(crate) fn mounted() -> Result<Vec<(PathBuf, String)>, String> {
    use core_foundation_sys::base::{kCFAllocatorDefault, CFAllocatorRef, CFRelease, CFTypeRef};
    use core_foundation_sys::dictionary::{CFDictionaryGetValue, CFDictionaryRef};
    use core_foundation_sys::number::{CFBooleanGetValue, CFBooleanRef};
    use core_foundation_sys::string::CFStringRef;
    use core_foundation_sys::url::{CFURLCreateFromFileSystemRepresentation, CFURLRef};
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStrExt;

    #[repr(C)]
    struct OpaqueSession {
        _private: [u8; 0],
    }
    #[repr(C)]
    struct OpaqueDisk {
        _private: [u8; 0],
    }
    #[link(name = "DiskArbitration", kind = "framework")]
    extern "C" {
        fn DASessionCreate(allocator: CFAllocatorRef) -> *mut OpaqueSession;
        fn DADiskCreateFromVolumePath(
            allocator: CFAllocatorRef,
            session: *mut OpaqueSession,
            path: CFURLRef,
        ) -> *mut OpaqueDisk;
        fn DADiskCopyDescription(disk: *mut OpaqueDisk) -> CFDictionaryRef;
        static kDADiskDescriptionMediaRemovableKey: CFStringRef;
        static kDADiskDescriptionMediaEjectableKey: CFStringRef;
    }

    let mut buf: *mut libc::statfs = std::ptr::null_mut();
    // SAFETY: buf は getmntinfo が置く OS の領域を指す（解放しない。次の呼びまで有効）
    let n = unsafe { libc::getmntinfo(&mut buf, libc::MNT_NOWAIT) };
    if n <= 0 || buf.is_null() {
        return Err("getmntinfo failed".to_string());
    }
    // SAFETY: 既定の割り当て手でセッションを作る。終わりに CFRelease する
    let session = unsafe { DASessionCreate(kCFAllocatorDefault) };
    if session.is_null() {
        return Err("DASessionCreate failed".to_string());
    }
    // SAFETY: desc は DADiskCopyDescription の答えで、鍵の値は CFBoolean か無い
    let flag = |desc: CFDictionaryRef, key: CFStringRef| -> bool {
        let v = unsafe { CFDictionaryGetValue(desc, key.cast()) } as CFBooleanRef;
        !v.is_null() && unsafe { CFBooleanGetValue(v) }
    };
    let mut out = Vec::new();
    for i in 0..n as usize {
        // SAFETY: getmntinfo が n 個の statfs を置いた
        let fs = unsafe { &*buf.add(i) };
        // SAFETY: f_mntonname は NUL 終わりの字
        let mnt = unsafe { CStr::from_ptr(fs.f_mntonname.as_ptr()) };
        let bytes = mnt.to_bytes();
        if bytes == b"/" {
            continue;
        }
        // SAFETY: bytes は呼びの間だけ借りる。答えは終わりに CFRelease する
        let url = unsafe {
            CFURLCreateFromFileSystemRepresentation(
                kCFAllocatorDefault,
                bytes.as_ptr(),
                bytes.len() as isize,
                1,
            )
        };
        if url.is_null() {
            continue;
        }
        // SAFETY: session と url は生きている
        let disk = unsafe { DADiskCreateFromVolumePath(kCFAllocatorDefault, session, url) };
        unsafe { CFRelease(url as CFTypeRef) };
        if disk.is_null() {
            continue;
        }
        // SAFETY: disk は生きている。答えは終わりに CFRelease する
        let desc = unsafe { DADiskCopyDescription(disk) };
        unsafe { CFRelease(disk as CFTypeRef) };
        if desc.is_null() {
            continue;
        }
        // SAFETY: 鍵は DiskArbitration が置く読むだけの値
        let removable = flag(desc, unsafe { kDADiskDescriptionMediaRemovableKey })
            || flag(desc, unsafe { kDADiskDescriptionMediaEjectableKey });
        unsafe { CFRelease(desc as CFTypeRef) };
        if removable {
            let path = PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
            let label = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            out.push((path, label));
        }
    }
    unsafe { CFRelease(session as CFTypeRef) };
    Ok(out)
}
