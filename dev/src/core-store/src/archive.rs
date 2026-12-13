// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-027：安全な ZIP の読み書き（第1章 10.2 の末尾、10.6）。個々の上限は呼ぶ側が渡す。

use std::io::{Read, Seek, Write};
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

/// 項の圧縮の方式：既に圧縮した形のファイルは重ねて圧縮しない（STORE）。WACZ 1.1.1 の「Zip Compression」は WARC 等を
/// 重ねて圧縮することを禁じる。他は deflate（段1設計 決め67）。
fn method_for(name: &str) -> zip::CompressionMethod {
    const STORED: [&str; 7] = [".gz", ".zip", ".wacz", ".png", ".jpg", ".jpeg", ".webp"];
    let lower = name.to_ascii_lowercase();
    if STORED.iter().any(|ext| lower.ends_with(ext)) {
        zip::CompressionMethod::Stored
    } else {
        zip::CompressionMethod::Deflated
    }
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
    for e in entries {
        if e.path.starts_with('/') || e.path.split('/').any(|s| s == "..") {
            return Err(sto(7));
        }
        let opts = zip::write::SimpleFileOptions::default().compression_method(method_for(&e.path));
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
    for (name, p) in sources {
        if name.starts_with('/') || name.split('/').any(|s| s == "..") {
            return Err(sto(7));
        }
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(method_for(name))
            .large_file(true);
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
    let mut out = Vec::new();
    zip_entries(&mut archive, limits, &mut |name, r| {
        let mut bytes = Vec::new();
        r.read_to_end(&mut bytes).map_err(|_| sto(7))?;
        out.push(Entry {
            path: name.to_string(),
            bytes,
        });
        Ok(())
    })?;
    Ok(out)
}

/// 項目の名の確かめ：絶対のパス（`/`・`\`・ドライブ）と `..` は enclosed_name に頼らず自分でも見る。
fn check_name<R: Read>(f: &zip::read::ZipFile<'_, R>) -> Result<(), Event> {
    // zip 9 は名が UTF-8 でも CP437 でも読めない時に誤りを返す。壊れた包みとして扱う（段1設計 決め70 の ZS5）
    let name = f.name().map_err(|_| sto(7))?;
    let absolute =
        name.starts_with('/') || name.starts_with('\\') || name.chars().nth(1) == Some(':');
    if f.is_symlink()
        || absolute
        || f.enclosed_name().is_none()
        || name.split(['/', '\\']).any(|s| s == "..")
    {
        return Err(sto(7));
    }
    Ok(())
}

/// 読んだ量を数える読み手（申告と実測の照らし）。
struct Counting<R> {
    inner: R,
    n: u64,
}

impl<R: Read> Read for Counting<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.n += k as u64;
        Ok(k)
    }
}

/// B-027 の流しの口（段1設計 決め49）：Seek できる読み手の ZIP から項目を1つずつ `f` に渡す（記憶に載せない）。
/// 先に全部の名と申告の大きさを見て、件数・名・合計の上限を確かめる。各項目は申告＋1 で切って渡し、
/// `f` が読み残した分も読み切ってから、読んだ量が申告と違えば STO-007（CRC の不一致も STO-007）。フォルダーは渡さない。
pub fn zip_entries<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    limits: ZipLimits,
    f: &mut dyn FnMut(&str, &mut dyn Read) -> Result<(), Event>,
) -> Result<(), Event> {
    if archive.len() as u32 > limits.max_entries {
        return Err(sto(8));
    }
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let e = archive.by_index_raw(i).map_err(|_| sto(7))?;
        check_name(&e)?;
        if e.is_dir() {
            continue;
        }
        total = total.saturating_add(e.size());
        if total > limits.max_total_bytes {
            return Err(sto(8));
        }
    }
    for i in 0..archive.len() {
        let mut e = archive.by_index(i).map_err(|_| sto(7))?;
        if e.is_dir() {
            continue;
        }
        let name = e.name().map_err(|_| sto(7))?.to_string();
        let declared = e.size();
        let mut r = Counting {
            inner: (&mut e).take(declared.saturating_add(1)),
            n: 0,
        };
        f(&name, &mut r)?;
        std::io::copy(&mut r, &mut std::io::sink()).map_err(|_| sto(7))?;
        if r.n != declared {
            return Err(sto(7));
        }
    }
    Ok(())
}
