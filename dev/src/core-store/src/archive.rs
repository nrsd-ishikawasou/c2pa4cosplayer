// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-027：安全な ZIP の読み書き（第1章 10.2 の末尾、10.6）。個々の上限は呼ぶ側が渡す。

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZipLimits {
    pub max_entries: u32,
    pub max_total_bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// ZIP の中の相対のパス（`/` 区切り）。
    pub path: String,
    pub bytes: Vec<u8>,
}

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 一時の名前で書き、置き換える。
pub fn zip_write(dest: &Path, entries: &[Entry], limits: ZipLimits) -> Result<PathBuf, Event> {
    if entries.len() as u32 > limits.max_entries
        || entries.iter().map(|e| e.bytes.len() as u64).sum::<u64>() > limits.max_total_bytes
    {
        return Err(sto(8));
    }
    let tmp = core_common::atomic::temp_path(dest).map_err(|_| sto(6))?;
    let file = std::fs::File::create(&tmp).map_err(|_| sto(6))?;
    let mut w = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for e in entries {
        if e.path.starts_with('/') || e.path.split('/').any(|s| s == "..") {
            return Err(sto(7));
        }
        w.start_file(&e.path, opts).map_err(|_| sto(6))?;
        w.write_all(&e.bytes).map_err(|_| sto(6))?;
    }
    let file = w.finish().map_err(|_| sto(6))?;
    file.sync_all().map_err(|_| sto(6))?;
    drop(file);
    std::fs::rename(&tmp, dest).map_err(|_| sto(6))?;
    // macOS・Linux はフォルダーも書き切る（第1章 10.2 の4）
    #[cfg(unix)]
    if let Some(dir) = dest.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(dest.to_path_buf())
}

/// ファイルから流し書きする形（証拠一式の 1GB。第6章 3.4）。`sources` は（ZIP の中の名前、元のパス）。
pub fn zip_write_paths(
    dest: &Path,
    sources: &[(String, PathBuf)],
    limits: ZipLimits,
) -> Result<PathBuf, Event> {
    if sources.len() as u32 > limits.max_entries {
        return Err(sto(8));
    }
    let mut total: u64 = 0;
    for (_, p) in sources {
        total += std::fs::metadata(p).map_err(|_| sto(7))?.len();
        if total > limits.max_total_bytes {
            return Err(sto(8));
        }
    }
    let tmp = core_common::atomic::temp_path(dest).map_err(|_| sto(6))?;
    let file = std::fs::File::create(&tmp).map_err(|_| sto(6))?;
    let mut w = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    for (name, p) in sources {
        if name.starts_with('/') || name.split('/').any(|s| s == "..") {
            return Err(sto(7));
        }
        w.start_file(name, opts).map_err(|_| sto(6))?;
        let mut f = std::fs::File::open(p).map_err(|_| sto(7))?;
        std::io::copy(&mut f, &mut w).map_err(|_| sto(6))?;
    }
    let file = w.finish().map_err(|_| sto(6))?;
    file.sync_all().map_err(|_| sto(6))?;
    drop(file);
    std::fs::rename(&tmp, dest).map_err(|_| sto(6))?;
    #[cfg(unix)]
    if let Some(dir) = dest.parent() {
        if let Ok(d) = std::fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    Ok(dest.to_path_buf())
}

/// `..`・絶対のパス・記号のリンクで中止、件数と展開の合計の上限、申告と実測の不一致で中止。
pub fn zip_read(path: &Path, limits: ZipLimits) -> Result<Vec<Entry>, Event> {
    let file = std::fs::File::open(path).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| sto(7))?;
    if archive.len() as u32 > limits.max_entries {
        return Err(sto(8));
    }
    let mut total: u64 = 0;
    let mut out = Vec::new();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|_| sto(7))?;
        // 絶対のパス（`/`・`\`・ドライブ）と `..` は enclosed_name に頼らず自分でも見る
        let name = f.name().to_string();
        let absolute =
            name.starts_with('/') || name.starts_with('\\') || name.chars().nth(1) == Some(':');
        if f.is_symlink()
            || absolute
            || f.enclosed_name().is_none()
            || name.split(['/', '\\']).any(|s| s == "..")
        {
            return Err(sto(7));
        }
        if f.is_dir() {
            continue;
        }
        total += f.size();
        if total > limits.max_total_bytes {
            return Err(sto(8));
        }
        let mut bytes = Vec::new();
        let mut limited = (&mut f).take(limits.max_total_bytes + 1);
        limited.read_to_end(&mut bytes).map_err(|_| sto(7))?;
        if bytes.len() as u64 != f.size() {
            return Err(sto(7));
        }
        out.push(Entry {
            path: f.name().to_string(),
            bytes,
        });
    }
    Ok(out)
}
