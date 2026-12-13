// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 容器（段1設計 決め1・20、段2設計 2）：外側の ZIP（圧縮なし）に `README.txt`、`recovery.age`（合言葉で包んだ
//! 回復の鍵）、`payload.age`（回復の鍵への age。中は ZIP）。中の ZIP は age の流しに直に書き、読む時も外側の
//! 項目の窓を復号しながら読む（平文の中間をディスクに置かない）。目録 `manifest.json` と、その記録の電子署名
//! `manifest.jws`（端末の鍵。段1設計 決め44）が中の ZIP の最後の2つの項目（署名が最後）。読む側は名で引く。

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use age::secrecy::SecretString;
use core_common::error::Event;
use core_common::hash::{hex, Sha256Stream};
use core_store::archive::{zip_entries, ZipLimits};
use zeroize::Zeroizing;

use crate::manifest::{FileEntry, Manifest};
use crate::{bak, sto, SCRYPT_LOG_N, SCRYPT_MAX_LOG_N};

pub const PAYLOAD: &str = "payload.age";
pub const RECOVERY: &str = "recovery.age";
pub const README: &str = "README.txt";
pub const MANIFEST: &str = "manifest.json";
/// 目録の記録の電子署名（`manifest.json` のバイト列への JWS。中の ZIP の最後の項目。段1設計 決め44）。
pub const MANIFEST_SIG: &str = "manifest.jws";

/// 目録を署名する口（`Writer::create` が記録の署名者で渡す）。
pub type ManifestSigner<'a> = &'a dyn Fn(&[u8]) -> Result<core_store::jws::Jws, Event>;
const README_TEXT: &str = "c2pa4cosplayer backup (.nrsdbak)\n\
payload.age: the records, encrypted to the recovery key (age, X25519). Inside is a ZIP with keys/, data/ and manifest.json.\n\
recovery.age: the recovery key's secret, wrapped with your passphrase (age, scrypt).\n\
Open with the app (Settings > Backup > Restore), or with the age tool: decrypt recovery.age with the passphrase, then payload.age with that key.\n";

/// 鍵を開く手段。
pub enum Secret<'a> {
    Passphrase(&'a str),
    /// `AGE-SECRET-KEY-1…`（緊急キット）。
    RecoveryKey(&'a str),
}

impl Secret<'_> {
    pub fn describe(&self) -> &'static str {
        match self {
            Secret::Passphrase(_) => "passphrase",
            Secret::RecoveryKey(_) => "recovery_key",
        }
    }
}

/// 回復の鍵の秘密鍵を合言葉で包む（scrypt 2^18）。
pub fn wrap_recovery(secret: &str, passphrase: &str) -> Result<Vec<u8>, Event> {
    let mut recipient = age::scrypt::Recipient::new(SecretString::from(passphrase.to_string()));
    recipient.set_work_factor(SCRYPT_LOG_N);
    let enc = age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
        .map_err(|_| bak(3))?;
    let mut out = Vec::new();
    let mut w = enc.wrap_output(&mut out).map_err(|_| sto(6))?;
    w.write_all(secret.as_bytes()).map_err(|_| sto(6))?;
    w.finish().map_err(|_| sto(6))?;
    Ok(out)
}

/// 合言葉で回復の鍵を取り出す。強さが 2^22 を超えれば BAK-004、合言葉違い・壊れは BAK-003。
pub fn unwrap_recovery(bytes: &[u8], passphrase: &str) -> Result<Zeroizing<String>, Event> {
    let mut identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_string()));
    identity.set_max_work_factor(SCRYPT_MAX_LOG_N);
    let dec = age::Decryptor::new(bytes).map_err(|_| bak(3))?;
    let mut r = dec
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|e| match e {
            age::DecryptError::ExcessiveWork { .. } => bak(4),
            _ => bak(3),
        })?;
    let mut s = Zeroizing::new(String::new());
    r.read_to_string(&mut s).map_err(|_| bak(3))?;
    Ok(Zeroizing::new(s.trim().to_string()))
}

fn recipient_of(public_key: &str) -> Result<age::x25519::Recipient, Event> {
    public_key
        .trim()
        .parse::<age::x25519::Recipient>()
        .map_err(|_| bak(3))
}

fn identity_of(secret: &str) -> Result<age::x25519::Identity, Event> {
    secret
        .trim()
        .parse::<age::x25519::Identity>()
        .map_err(|_| bak(3))
}

/// 秘密鍵の文字列から公開鍵（`age1…`）。
pub fn public_of(secret: &str) -> Result<String, Event> {
    Ok(identity_of(secret)?.to_public().to_string())
}

/// 外側の項目の窓（開始と長さを持つ Read＋Seek。段2設計 0）。
pub struct Window<R> {
    inner: R,
    start: u64,
    len: u64,
    pos: u64,
}

impl<R: Read> Read for Window<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let max = (self.len - self.pos).min(buf.len() as u64) as usize;
        let n = self.inner.read(&mut buf[..max])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Seek> Seek for Window<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let new = match pos {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(d) => i128::from(self.len) + i128::from(d),
            SeekFrom::Current(d) => i128::from(self.pos) + i128::from(d),
        };
        if new < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start of the window",
            ));
        }
        self.pos = new as u64;
        self.inner.seek(SeekFrom::Start(self.start + self.pos))?;
        Ok(self.pos)
    }
}

/// 外側の `payload.age` の窓（圧縮なしの項目だけ。ZIP の借りを持ち越さない）。
pub fn payload_window(outer: &Path) -> Result<Window<std::fs::File>, Event> {
    let file = std::fs::File::open(outer).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let (start, len) = {
        let e = archive.by_name(PAYLOAD).map_err(|_| bak(3))?;
        if e.compression() != zip::CompressionMethod::Stored {
            return Err(bak(6));
        }
        (e.data_start().ok_or_else(|| bak(3))?, e.compressed_size())
    };
    drop(archive);
    let mut f = std::fs::File::open(outer).map_err(|_| sto(7))?;
    f.seek(SeekFrom::Start(start)).map_err(|_| sto(7))?;
    Ok(Window {
        inner: f,
        start,
        len,
        pos: 0,
    })
}

/// 復号しながら読む中の ZIP。
pub type Inner = zip::ZipArchive<age::stream::StreamReader<Window<std::fs::File>>>;

/// 中の ZIP を復号しながら開く（Seek できる。中央の目録と読んだ項目の区切りだけを復号する）。
pub fn open_inner(outer: &Path, secret_key: &str) -> Result<Inner, Event> {
    let identity = identity_of(secret_key)?;
    let w = payload_window(outer)?;
    let dec = age::Decryptor::new(w).map_err(|_| bak(3))?;
    let r = dec
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| bak(3))?;
    zip::ZipArchive::new(r).map_err(|_| bak(3))
}

/// 外側の `recovery.age`（16MB で切る）。
pub fn read_recovery_blob(outer: &Path) -> Result<Vec<u8>, Event> {
    let file = std::fs::File::open(outer).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let mut f = archive.by_name(RECOVERY).map_err(|_| bak(3))?;
    let mut out = Vec::new();
    (&mut f)
        .take(16 * 1024 * 1024)
        .read_to_end(&mut out)
        .map_err(|_| bak(3))?;
    Ok(out)
}

/// 開く手段から回復の鍵の秘密鍵を得る（合言葉なら `recovery.age` を開く）。
pub fn open_identity(outer: &Path, secret: &Secret<'_>) -> Result<Zeroizing<String>, Event> {
    match secret {
        Secret::RecoveryKey(k) => {
            identity_of(k)?;
            Ok(Zeroizing::new(k.trim().to_string()))
        }
        Secret::Passphrase(p) => unwrap_recovery(&read_recovery_blob(outer)?, p),
    }
}

/// 目録を名で引く（今の控えは先頭、決め20 の後は最後）。
pub fn read_manifest_from<R: Read + Seek>(a: &mut zip::ZipArchive<R>) -> Result<Manifest, Event> {
    let mut f = a.by_name(MANIFEST).map_err(|_| bak(6))?;
    let mut bytes = Vec::new();
    (&mut f)
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| bak(6))?;
    serde_json::from_slice(&bytes).map_err(|_| bak(6))
}

/// 目録だけを読む。
pub fn read_manifest(outer: &Path, secret_key: &str) -> Result<Manifest, Event> {
    read_manifest_from(&mut open_inner(outer, secret_key)?)
}

/// 目録の署名（決め44）：目録のバイト列と `manifest.jws`。署名の無い前の控えは `None`。
pub fn read_manifest_signature<R: Read + Seek>(
    a: &mut zip::ZipArchive<R>,
) -> Result<Option<(Vec<u8>, core_store::jws::Jws)>, Event> {
    let read = |a: &mut zip::ZipArchive<R>, name: &str| -> Result<Option<Vec<u8>>, Event> {
        let mut f = match a.by_name(name) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(_) => return Err(bak(6)),
        };
        let mut bytes = Vec::new();
        (&mut f)
            .take(64 * 1024 * 1024)
            .read_to_end(&mut bytes)
            .map_err(|_| bak(6))?;
        Ok(Some(bytes))
    };
    let Some(sig) = read(a, MANIFEST_SIG)? else {
        return Ok(None);
    };
    let manifest = read(a, MANIFEST)?.ok_or_else(|| bak(6))?;
    let jws = serde_json::from_slice(&sig).map_err(|_| bak(6))?;
    Ok(Some((manifest, jws)))
}

/// 控えの中の変更の履歴（`data/identity/history/*.jsonl`）にある作り直しの宣言（決め44 の目録の署名の確かめ。
/// 作り直した別の端末の控えのルートへ、自分のルートからたどるため）。宣言は自分で確かめられる JWS なので、行の
/// 署名はここで見ない。
pub fn read_transitions<R: Read + Seek>(a: &mut zip::ZipArchive<R>) -> Vec<serde_json::Value> {
    // zip 9 は名が読めない項を誤りで返す。読めない項は、`by_name` が読めない時と同じく飛ばす（段1設計 決め51 の ZB4）
    let names: Vec<String> = a
        .file_names()
        .filter_map(Result::ok)
        .filter(|n| n.starts_with("data/identity/history/") && n.ends_with(".jsonl"))
        .map(|n| n.into_owned())
        .collect();
    let mut out = Vec::new();
    for n in names {
        let Ok(mut f) = a.by_name(&n) else {
            continue;
        };
        let mut text = String::new();
        if (&mut f)
            .take(16 * 1024 * 1024)
            .read_to_string(&mut text)
            .is_err()
        {
            continue;
        }
        for line in text.lines() {
            let Ok(row) = serde_json::from_str::<serde_json::Value>(line) else {
                continue;
            };
            let body = &row["body"];
            if body["field"] == "root" {
                if let Some(t) = body["after"].get("transition") {
                    out.push(t.clone());
                }
            }
        }
    }
    out
}

/// 中の ZIP を書く手（`write_container` の中だけ）。項目ごとに書きながら SHA-256 と大きさを数える。
pub struct InnerWriter<'a> {
    zip: zip::ZipWriter<
        zip::write::StreamWriter<age::stream::StreamWriter<&'a mut zip::ZipWriter<std::fs::File>>>,
    >,
    files: Vec<FileEntry>,
}

impl InnerWriter<'_> {
    /// 1つを書く。`compress` が偽なら圧縮なし（原本は既に圧縮された形式が多い）。
    pub fn add(
        &mut self,
        zip_path: &str,
        src: &mut dyn Read,
        compress: bool,
    ) -> Result<FileEntry, Event> {
        let method = if compress {
            zip::CompressionMethod::Deflated
        } else {
            zip::CompressionMethod::Stored
        };
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .large_file(true);
        self.zip.start_file(zip_path, opts).map_err(|_| sto(6))?;
        let mut h = Sha256Stream::new();
        let mut n: u64 = 0;
        let mut buf = vec![0u8; 1 << 16];
        loop {
            let k = match src.read(&mut buf) {
                Ok(0) => break,
                Ok(k) => k,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => return Err(sto(7)),
            };
            h.update(&buf[..k]);
            self.zip.write_all(&buf[..k]).map_err(|_| sto(6))?;
            n += k as u64;
        }
        let e = FileEntry {
            path: zip_path.to_string(),
            size: n,
            sha256: hex(&h.finish()),
        };
        self.files.push(e.clone());
        Ok(e)
    }

    /// 記憶の物（鍵）を書く。
    pub fn add_bytes(&mut self, zip_path: &str, bytes: &[u8]) -> Result<FileEntry, Event> {
        self.add(zip_path, &mut std::io::Cursor::new(bytes), true)
    }
}

/// 外側の ZIP を `outer_tmp` に書き切る。`build` は項目を書いて目録（`files` は空でよい）を返し、`files` は
/// `InnerWriter` が数えた値で置き換えて `manifest.json` を最後に書く。戻りは書いた目録。
pub fn write_container<F>(
    outer_tmp: &Path,
    public_key: &str,
    recovery_wrapped: &[u8],
    sign: Option<ManifestSigner<'_>>,
    build: F,
) -> Result<Manifest, Event>
where
    F: FnOnce(&mut InnerWriter<'_>) -> Result<Manifest, Event>,
{
    write_container_inner(outer_tmp, public_key, recovery_wrapped, sign, build, None)
}

/// 試験だけ：書く目録を書き換えた控え（中身と目録の食い違い。BAK-006 の試験）。
#[cfg(test)]
pub(crate) fn write_container_tampered<F>(
    outer_tmp: &Path,
    public_key: &str,
    recovery_wrapped: &[u8],
    build: F,
    tamper: &dyn Fn(&mut Manifest),
) -> Result<Manifest, Event>
where
    F: FnOnce(&mut InnerWriter<'_>) -> Result<Manifest, Event>,
{
    write_container_inner(
        outer_tmp,
        public_key,
        recovery_wrapped,
        None,
        build,
        Some(tamper),
    )
}

fn write_container_inner<F>(
    outer_tmp: &Path,
    public_key: &str,
    recovery_wrapped: &[u8],
    sign: Option<ManifestSigner<'_>>,
    build: F,
    tamper: Option<&dyn Fn(&mut Manifest)>,
) -> Result<Manifest, Event>
where
    F: FnOnce(&mut InnerWriter<'_>) -> Result<Manifest, Event>,
{
    let recipient = recipient_of(public_key)?;
    let file = std::fs::File::create(outer_tmp).map_err(|_| sto(6))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    zw.start_file(README, opts).map_err(|_| sto(6))?;
    zw.write_all(README_TEXT.as_bytes()).map_err(|_| sto(6))?;
    zw.start_file(RECOVERY, opts).map_err(|_| sto(6))?;
    zw.write_all(recovery_wrapped).map_err(|_| sto(6))?;
    zw.start_file(PAYLOAD, opts).map_err(|_| sto(6))?;
    let manifest = {
        let enc =
            age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
                .map_err(|_| bak(3))?;
        let aw = enc.wrap_output(&mut zw).map_err(|_| sto(6))?;
        let mut inner = InnerWriter {
            zip: zip::ZipWriter::new_stream(aw),
            files: Vec::new(),
        };
        let mut m = build(&mut inner)?;
        m.files = std::mem::take(&mut inner.files);
        if let Some(t) = tamper {
            t(&mut m);
        }
        let json = serde_json::to_vec_pretty(&m).map_err(|_| sto(6))?;
        let in_opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        inner
            .zip
            .start_file(MANIFEST, in_opts)
            .map_err(|_| sto(6))?;
        inner.zip.write_all(&json).map_err(|_| sto(6))?;
        // 目録のバイト列への記録の電子署名（決め44。別の端末が追いつく時に自分の控えと確かめる）
        if let Some(sign) = sign {
            let jws = serde_json::to_vec(&sign(&json)?).map_err(|_| sto(6))?;
            inner
                .zip
                .start_file(MANIFEST_SIG, in_opts)
                .map_err(|_| sto(6))?;
            inner.zip.write_all(&jws).map_err(|_| sto(6))?;
        }
        let sw = inner.zip.finish().map_err(|_| sto(6))?;
        sw.into_inner().finish().map_err(|_| sto(6))?;
        m
    };
    let f = zw.finish().map_err(|_| sto(6))?;
    f.sync_all().map_err(|_| sto(6))?;
    Ok(manifest)
}

/// 読みながら数える読み手。
struct Hashing<'r> {
    inner: &'r mut dyn Read,
    h: Sha256Stream,
    n: u64,
}

impl Read for Hashing<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let k = self.inner.read(buf)?;
        self.h.update(&buf[..k]);
        self.n += k as u64;
        Ok(k)
    }
}

/// 中の ZIP の項目を全部読み、目録と照らす（第8章 5.2 の4・5.3 の4。BAK-006）。`on_entry` は項目ごとに呼び
/// （取り込みは書き出す）、読み残しはここで読み切って数える。名・件数・合計の確かめは core-store の B-027。
pub fn check_inner<R: Read + Seek>(
    a: &mut zip::ZipArchive<R>,
    manifest: &Manifest,
    limits: ZipLimits,
    on_entry: &mut dyn FnMut(&FileEntry, &mut dyn Read) -> Result<(), Event>,
) -> Result<(), Event> {
    let by_name: HashMap<&str, &FileEntry> = manifest
        .files
        .iter()
        .map(|e| (e.path.as_str(), e))
        .collect();
    let mut seen = 0usize;
    let mut total: u64 = 0;
    zip_entries(a, limits, &mut |name, r| {
        if name == MANIFEST || name == MANIFEST_SIG {
            return Ok(());
        }
        let Some(entry) = by_name.get(name) else {
            return Err(bak(6));
        };
        let mut hr = Hashing {
            inner: r,
            h: Sha256Stream::new(),
            n: 0,
        };
        on_entry(entry, &mut hr)?;
        std::io::copy(&mut hr, &mut std::io::sink()).map_err(|_| bak(6))?;
        if hr.n != entry.size || hex(&hr.h.finish()) != entry.sha256 {
            return Err(bak(6));
        }
        seen += 1;
        total += hr.n;
        Ok(())
    })?;
    if seen != manifest.files.len() || total != manifest.total_size() {
        return Err(bak(6));
    }
    Ok(())
}
