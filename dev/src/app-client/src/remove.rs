// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 途中の誤りで止まらない消し方（「この端末の記録を消す」。第9章 2.3 の4。段1設計 決め127）。crate の他の物に依らない
//! （他の OS の型と lint を使い捨ての箱で見るため。CLAUDE.local.md 8.7）。

use std::path::{Path, PathBuf};

/// 消せる物を全部消し、消せなかった物（場所と OS の字）を `failed` に足す。フォルダーはまず std の `remove_dir_all` で
/// 消し（全部消せる時は前の作りと同じ。Windows は開いたままの物も名がすぐ消える POSIX の消し方）、それが途中で
/// 止まった時だけ、残った中身を1つずつ消す（`remove_dir_all` は最初の誤りで止まり、他の物も残すため）。記号のリンクは
/// たどらずリンクとして消す。中の物が残って消せないフォルダーは、中の物の行で分かるので重ねて足さない。
pub(crate) fn remove_best_effort(path: &Path, failed: &mut Vec<(PathBuf, String)>) {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => {
            failed.push((path.to_path_buf(), e.to_string()));
            return;
        }
    };
    if !meta.is_dir() {
        if let Err(e) = remove_entry(path, &meta) {
            failed.push((path.to_path_buf(), e.to_string()));
        }
        return;
    }
    if std::fs::remove_dir_all(path).is_ok() {
        return;
    }
    let before = failed.len();
    match std::fs::read_dir(path) {
        Ok(entries) => {
            for entry in entries.flatten() {
                remove_best_effort(&entry.path(), failed);
            }
        }
        Err(e) => {
            failed.push((path.to_path_buf(), e.to_string()));
            return;
        }
    }
    if let Err(e) = std::fs::remove_dir(path) {
        if failed.len() == before {
            failed.push((path.to_path_buf(), e.to_string()));
        }
    }
}

/// ファイルか記号のリンクを消す。Windows のフォルダーへの記号のリンク（ジャンクションを含む）は `remove_file` で消えず
/// `remove_dir` で消える（決め127 の実装の監査 WX15）。読み取り専用の印は std の `remove_file` が外して消す（1.98.1 の
/// sys/fs/windows.rs の `unlink`。WX14）。
fn remove_entry(path: &Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    let r = std::fs::remove_file(path);
    #[cfg(windows)]
    if r.is_err() && meta.file_type().is_symlink() && std::fs::remove_dir(path).is_ok() {
        return Ok(());
    }
    #[cfg(not(windows))]
    let _ = meta;
    r
}
