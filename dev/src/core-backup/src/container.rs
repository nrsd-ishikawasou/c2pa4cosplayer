// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 容器（段1設計 1・3）：外側の ZIP（圧縮なし）に `payload.age`（回復の鍵への age。中は ZIP）、`recovery.age`（合言葉で包んだ回復の鍵）、`README.txt`。

use std::io::{Read, Write};
use std::path::Path;

use age::secrecy::{ExposeSecret, SecretString};
use core_common::error::Event;
use zeroize::Zeroizing;

use crate::manifest::{Manifest, Planned};
use crate::{bak, hex, sto, SCRYPT_LOG_N, SCRYPT_MAX_LOG_N};

pub const PAYLOAD: &str = "payload.age";
pub const RECOVERY: &str = "recovery.age";
pub const README: &str = "README.txt";
const README_TEXT: &str = "c2pa4cosplayer backup (.nrsdbak)\n\
payload.age: the records, encrypted to the recovery key (age, X25519). Inside is a ZIP with manifest.json, keys/ and data/.\n\
recovery.age: the recovery key's secret, wrapped with your passphrase (age, scrypt).\n\
Open with the app (Settings > Backup > Restore), or with the age tool: decrypt recovery.age with the passphrase, then payload.age with that key.\n";

/// 鍵を開く手段。
pub enum Secret<'a> {
    Passphrase(&'a str),
    /// `AGE-SECRET-KEY-1…`（緊急キット）。
    RecoveryKey(&'a str),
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
    let t = s.trim().to_string();
    Ok(Zeroizing::new(t))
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

/// 中の ZIP（deflate、zip64）を一時のファイルに書き切る。
pub fn build_inner_zip(
    dest: &Path,
    manifest_json: &[u8],
    entries: &[Planned],
) -> Result<(), Event> {
    if let Some(p) = dest.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    let file = std::fs::File::create(dest).map_err(|_| sto(6))?;
    let mut w = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    w.start_file("manifest.json", opts).map_err(|_| sto(6))?;
    w.write_all(manifest_json).map_err(|_| sto(6))?;
    for e in entries {
        w.start_file(&e.zip_path, opts).map_err(|_| sto(6))?;
        let mut f = std::fs::File::open(&e.source).map_err(|_| sto(7))?;
        std::io::copy(&mut f, &mut w).map_err(|_| sto(6))?;
    }
    let f = w.finish().map_err(|_| sto(6))?;
    f.sync_all().map_err(|_| sto(6))?;
    Ok(())
}

/// 外側の ZIP（圧縮なし）：`payload.age` は中の ZIP を age で流し書き。
pub fn encrypt_to_container(
    outer: &Path,
    inner_zip: &Path,
    public_key: &str,
    recovery_wrapped: &[u8],
) -> Result<(), Event> {
    let recipient = recipient_of(public_key)?;
    let file = std::fs::File::create(outer).map_err(|_| sto(6))?;
    let mut zw = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .large_file(true);
    zw.start_file(README, opts).map_err(|_| sto(6))?;
    zw.write_all(README_TEXT.as_bytes()).map_err(|_| sto(6))?;
    zw.start_file(RECOVERY, opts).map_err(|_| sto(6))?;
    zw.write_all(recovery_wrapped).map_err(|_| sto(6))?;
    zw.start_file(PAYLOAD, opts).map_err(|_| sto(6))?;
    {
        let enc =
            age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
                .map_err(|_| bak(3))?;
        let mut sw = enc.wrap_output(&mut zw).map_err(|_| sto(6))?;
        let mut f = std::fs::File::open(inner_zip).map_err(|_| sto(7))?;
        std::io::copy(&mut f, &mut sw).map_err(|_| sto(6))?;
        sw.finish().map_err(|_| sto(6))?;
    }
    let f = zw.finish().map_err(|_| sto(6))?;
    f.sync_all().map_err(|_| sto(6))?;
    Ok(())
}

/// 外側の項目を読む（名前の確かめつき）。
fn outer_entry(outer: &Path, name: &str) -> Result<Vec<u8>, Event> {
    let file = std::fs::File::open(outer).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let mut f = archive.by_name(name).map_err(|_| bak(3))?;
    let mut out = Vec::new();
    let mut limited = (&mut f).take(16 * 1024 * 1024);
    limited.read_to_end(&mut out).map_err(|_| bak(3))?;
    Ok(out)
}

/// 開く手段から回復の鍵の秘密鍵を得る。
pub fn open_identity(outer: &Path, secret: &Secret<'_>) -> Result<Zeroizing<String>, Event> {
    match secret {
        Secret::RecoveryKey(k) => {
            identity_of(k)?;
            Ok(Zeroizing::new(k.trim().to_string()))
        }
        Secret::Passphrase(p) => {
            let blob = outer_entry(outer, RECOVERY)?;
            unwrap_recovery(&blob, p)
        }
    }
}

/// `payload.age` を一時のファイルへ復号する（流し読み）。
pub fn decrypt_payload(outer: &Path, secret_key: &str, out_inner: &Path) -> Result<u64, Event> {
    let identity = identity_of(secret_key)?;
    let file = std::fs::File::open(outer).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let entry = archive.by_name(PAYLOAD).map_err(|_| bak(3))?;
    let dec = age::Decryptor::new(std::io::BufReader::new(entry)).map_err(|_| bak(3))?;
    let mut r = dec
        .decrypt(std::iter::once(&identity as &dyn age::Identity))
        .map_err(|_| bak(3))?;
    if let Some(p) = out_inner.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    let mut out = std::fs::File::create(out_inner).map_err(|_| sto(6))?;
    let n = std::io::copy(&mut r, &mut out).map_err(|_| bak(3))?;
    out.sync_all().map_err(|_| sto(6))?;
    Ok(n)
}

/// 中の ZIP の `manifest.json`。
pub fn read_manifest(inner: &Path) -> Result<Manifest, Event> {
    let file = std::fs::File::open(inner).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let mut f = archive.by_name("manifest.json").map_err(|_| bak(6))?;
    let mut bytes = Vec::new();
    (&mut f)
        .take(64 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| bak(6))?;
    serde_json::from_slice(&bytes).map_err(|_| bak(6))
}

/// 中の ZIP を展開しながら、大きさの合計と各ファイルの SHA-256 を目録と照らす（5.3 の3・4）。戻りは展開したバイト数。
pub fn extract_inner_zip(inner: &Path, out_dir: &Path, expected: &Manifest) -> Result<u64, Event> {
    let file = std::fs::File::open(inner).map_err(|_| sto(7))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|_| bak(3))?;
    let mut total: u64 = 0;
    let mut seen = 0usize;
    for i in 0..archive.len() {
        let mut f = archive.by_index(i).map_err(|_| bak(6))?;
        let name = f.name().to_string();
        if f.is_dir() {
            continue;
        }
        let absolute =
            name.starts_with('/') || name.starts_with('\\') || name.chars().nth(1) == Some(':');
        if f.is_symlink() || absolute || name.split(['/', '\\']).any(|s| s == "..") {
            return Err(sto(7));
        }
        if name == "manifest.json" {
            continue;
        }
        let Some(entry) = expected.files.iter().find(|e| e.path == name) else {
            return Err(bak(6));
        };
        let dest = out_dir.join(&name);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        let mut out = std::fs::File::create(&dest).map_err(|_| sto(6))?;
        let mut hasher = sha2::Sha256::default();
        let mut buf = vec![0u8; 1 << 16];
        let mut n: u64 = 0;
        loop {
            let k = f.read(&mut buf).map_err(|_| bak(6))?;
            if k == 0 {
                break;
            }
            use sha2::Digest as _;
            hasher.update(&buf[..k]);
            out.write_all(&buf[..k]).map_err(|_| sto(6))?;
            n += k as u64;
            if n > entry.size {
                return Err(bak(6));
            }
        }
        use sha2::Digest as _;
        let h: [u8; 32] = hasher.finalize().into();
        if n != entry.size || hex(&h) != entry.sha256 {
            return Err(bak(6));
        }
        total += n;
        seen += 1;
    }
    if seen != expected.files.len() || total != expected.total_size() {
        return Err(bak(6));
    }
    Ok(total)
}

/// `recovery.age` だけを読み直す（合言葉の変更の確かめ等）。
pub fn read_recovery_blob(outer: &Path) -> Result<Vec<u8>, Event> {
    outer_entry(outer, RECOVERY)
}

/// age の鍵の文字列を秘密として扱う。
pub fn secret_string(s: &str) -> SecretString {
    SecretString::from(s.to_string())
}

pub fn expose(s: &SecretString) -> &str {
    s.expose_secret()
}
