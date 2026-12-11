// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-035：控えの時点を揃える写し（段1設計 決め47。core-backup の段1設計 決め20、段2設計 3）。
//!
//! 先端の一覧 `chain-heads.json` を最初に、連鎖の組（`.jsonl`・`.sig`）を次に stream の鍵の下で、
//! ほかのファイルを最後に写す（先端の一覧が指す行はその一覧より先に、行が指すファイルは行より先に書かれる）。
//! 写し方は固い結び（hard link）。本ブロックの書き手は書き切って置き換えるので、結んだ物は後の書き込みで変わらない。
//! 結べなければ写しで代える。追記で書く記録（呼ぶ側が判定を渡す）は、その時点の最後の改行までの写しにする。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use core_common::error::{Category, Event};

use crate::chain::{all_streams, Chain};

/// 先端の一覧（core-sign が先端を集めて時刻証明を束ねる対象。第3章 4）。
pub const CHAIN_HEADS: &str = "chain-heads.json";

fn sto(n: u16) -> Event {
    Event::new(Category::STO, n)
}

/// 写した1つ。`size`・`mtime_ns` は写す直前の元の値（結んだ物は元と同じ）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapFile {
    /// データの置き場からの相対の道（`/` 区切り）。
    pub rel: String,
    /// 写しの道。
    pub path: PathBuf,
    pub size: u64,
    pub mtime_ns: i128,
    /// 固い結びなら真、写しなら偽。
    pub linked: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub root: PathBuf,
    /// 相対の道の順。
    pub files: Vec<SnapFile>,
}

/// 元の更新の日時（UNIX の起点からのナノ秒。起点より前は負）。
pub fn mtime_ns(meta: &std::fs::Metadata) -> i128 {
    match meta.modified() {
        Ok(t) => match t.duration_since(std::time::UNIX_EPOCH) {
            Ok(d) => d.as_nanos() as i128,
            Err(e) => -(e.duration().as_nanos() as i128),
        },
        Err(_) => 0,
    }
}

/// 1つを `into/<rel>` へ写す。`append_only` は最後の改行までの写し。
pub(crate) fn link_or_copy(
    src: &Path,
    into: &Path,
    rel: &str,
    append_only: bool,
) -> Result<SnapFile, Event> {
    let meta = std::fs::metadata(src).map_err(|_| sto(7))?;
    let dest = into.join(rel);
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    let linked = !append_only && std::fs::hard_link(src, &dest).is_ok();
    if !linked {
        if append_only {
            let bytes = std::fs::read(src).map_err(|_| sto(7))?;
            let cut = bytes
                .iter()
                .rposition(|b| *b == b'\n')
                .map(|i| i + 1)
                .unwrap_or(0);
            core_common::atomic::replace_file(&dest, &bytes[..cut]).map_err(|_| sto(6))?;
        } else {
            std::fs::copy(src, &dest).map_err(|_| sto(6))?;
        }
    }
    Ok(SnapFile {
        rel: rel.to_string(),
        path: dest,
        size: meta.len(),
        mtime_ns: mtime_ns(&meta),
        linked,
    })
}

/// 控えの時点の写しを `into`（呼ぶ側がデータの置き場の `state/` の下に作る。消すのも呼ぶ側）に取る。
/// `want(rel, metadata)` は先端の一覧の外のファイルと連鎖の組を写すか（組は `.jsonl` の道と属性で決め、外す時は
/// `.sig` も外す。段1設計 SD11）。`append_only(rel)` は追記の記録か。
pub fn take(
    chain: &Chain,
    into: &Path,
    want: &dyn Fn(&str, &std::fs::Metadata) -> bool,
    append_only: &dyn Fn(&str) -> bool,
) -> Result<Snapshot, Event> {
    let data = chain.paths().data_dir().to_path_buf();
    std::fs::create_dir_all(into).map_err(|_| sto(6))?;
    let mut files = Vec::new();
    let mut done: HashSet<String> = HashSet::new();
    // 1. 先端の一覧
    let heads = data.join(CHAIN_HEADS);
    if heads.is_file() {
        files.push(link_or_copy(&heads, into, CHAIN_HEADS, false)?);
        done.insert(CHAIN_HEADS.to_string());
    }
    // 2. 連鎖の組（stream の鍵の下）。`want` が `.jsonl` を外す組は写さず、3 でも拾わない（段1設計 SD11。流れは結ばず
    // に写すので、控えの書き手が入れない変わっていない流れまで写さない）
    for s in all_streams(&data) {
        let jsonl = format!("{s}.jsonl");
        if let Ok(meta) = std::fs::metadata(data.join(&jsonl)) {
            if !want(&jsonl, &meta) {
                done.insert(jsonl);
                done.insert(format!("{s}.sig"));
                continue;
            }
        }
        for f in chain.snapshot_stream(&s, into)? {
            done.insert(f.rel.clone());
            files.push(f);
        }
    }
    // 3. ほかのファイル
    let mut stack = vec![data.clone()];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            let name = e.file_name().to_string_lossy().into_owned();
            if meta.is_dir() {
                if d == data && (name == "state" || name == "migration-backup") {
                    continue;
                }
                stack.push(p);
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            let Ok(rel) = p.strip_prefix(&data) else {
                continue;
            };
            let rel = rel.to_string_lossy().replace('\\', "/");
            if done.contains(&rel) || !want(&rel, &meta) {
                continue;
            }
            files.push(link_or_copy(&p, into, &rel, append_only(&rel))?);
        }
    }
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(Snapshot {
        root: into.to_path_buf(),
        files,
    })
}
