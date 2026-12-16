// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 空いている記憶（一括の書き出しの並びの上限。段1設計 14・64）。OS ごとの読み方だけを持つ（他の OS の target で
//! この1ファイルを組んで確かめられるように、core-work の他の型に依らない）。

/// 空いている記憶のバイト数。Linux は `/proc/meminfo` の `MemAvailable`、Windows は `GlobalMemoryStatusEx` の
/// `ullAvailPhys`、macOS は `host_statistics64(HOST_VM_INFO64)` の空き（free）と使っていない（inactive）のページの和
/// （purgeable・speculative は数えない。並びの上限を決めるだけなので少なめに見る）。読めなければ `None`。
pub(crate) fn available_memory() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemAvailable:") {
                let kb: u64 = rest.trim().trim_end_matches("kB").trim().parse().ok()?;
                return Some(kb * 1024);
            }
        }
        None
    }
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut st = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: st は dwLength を置いた MEMORYSTATUSEX で、呼びの間だけ借りる
        unsafe { GlobalMemoryStatusEx(&mut st) }.ok()?;
        Some(st.ullAvailPhys)
    }
    #[cfg(target_os = "macos")]
    {
        // SAFETY: 全部が整数の欄の C の構造体なので 0 で埋めてよい
        let mut stats: libc::vm_statistics64 = unsafe { std::mem::zeroed() };
        let mut count = libc::HOST_VM_INFO64_COUNT;
        // SAFETY: stats は HOST_VM_INFO64 の大きさ（count）の領域で、呼びの間だけ借りる
        let kr = unsafe {
            libc::host_statistics64(
                mach2::mach_init::mach_host_self(),
                libc::HOST_VM_INFO64,
                (&mut stats as *mut libc::vm_statistics64).cast(),
                &mut count,
            )
        };
        if kr != libc::KERN_SUCCESS {
            return None;
        }
        // SAFETY: vm_page_size は libSystem が起動の時に置く読むだけの値
        let page = unsafe { libc::vm_page_size } as u64;
        Some((u64::from(stats.free_count) + u64::from(stats.inactive_count)) * page)
    }
    #[cfg(not(any(target_os = "linux", windows, target_os = "macos")))]
    {
        None
    }
}
