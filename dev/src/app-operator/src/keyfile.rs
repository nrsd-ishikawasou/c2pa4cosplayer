// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 合言葉で暗号化した鍵のファイル（段1設計 8）。minisign の秘密鍵の形で、`tauri signer generate` が作る物と同じ
//! （tauri-cli 2.12 の helpers/updater_signature.rs：minisign の `generate_encrypted_keypair` の box を base64 にしてファイルに置く）。
//! 中身：`Ed` ‖ `Sc` ‖ `B2` ‖ 塩32 ‖ opslimit(u64 LE) ‖ memlimit(u64 LE) ‖ (鍵の番号8 ‖ 秘密鍵64 ‖ 検査値32) xor scrypt の流れ。
//! 検査値は BLAKE2b-256(`Ed` ‖ 鍵の番号 ‖ 秘密鍵)。scrypt の係数は libsodium の pickparams の写像（minisign の helpers.rs）。
//! 更新の電子署名の鍵と、TUF のオフライン・オンラインの鍵に同じ形を使う。

use std::path::Path;

use base64::Engine as _;
use core_common::error::Event;
use core_store::minisign::PublicKey;
use ed25519_dalek::SigningKey;
use zeroize::Zeroizing;

use crate::upd;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
const SIG_ALG: &[u8; 2] = b"Ed";
const KDF_ALG: &[u8; 2] = b"Sc";
const CHK_ALG: &[u8; 2] = b"B2";
/// minisign（0.7 以降）の既定。N=2^15、r=8、p=1 に落ちる。
pub const OPSLIMIT: u64 = 1_048_576;
pub const MEMLIMIT: u64 = 33_554_432;
const MEMLIMIT_MAX: u64 = 1 << 30;
const N_LOG2_MAX: u8 = 20;
const COMMENT_PREFIX: &str = "untrusted comment: ";
const RAW_LEN: usize = 2 + 2 + 2 + 32 + 8 + 8 + 8 + 64 + 32;
const STREAM_LEN: usize = 8 + 64 + 32;

#[derive(Debug)]
pub struct KeyFile {
    pub key_id: [u8; 8],
    pub signing: SigningKey,
}

impl KeyFile {
    pub fn generate() -> Result<KeyFile, Event> {
        let mut seed = Zeroizing::new([0u8; 32]);
        getrandom::fill(seed.as_mut()).map_err(|_| upd(6))?;
        let mut key_id = [0u8; 8];
        getrandom::fill(&mut key_id).map_err(|_| upd(6))?;
        Ok(KeyFile {
            key_id,
            signing: SigningKey::from_bytes(&seed),
        })
    }

    pub fn public(&self) -> PublicKey {
        core_store::minisign::public_key_of(&self.signing, self.key_id)
    }

    /// ファイルの中身（box の全文の base64。tauri の形）。合言葉が空なら暗号化しない（minisign と同じ）。
    pub fn to_tauri_string(&self, password: &str, comment: &str) -> Result<String, Event> {
        let mut salt = [0u8; 32];
        getrandom::fill(&mut salt).map_err(|_| upd(6))?;
        let kp = Zeroizing::new(self.signing.to_keypair_bytes());
        let chk = checksum(&self.key_id, kp.as_ref());
        let mut body = Zeroizing::new([0u8; STREAM_LEN]);
        body[..8].copy_from_slice(&self.key_id);
        body[8..72].copy_from_slice(kp.as_ref());
        body[72..].copy_from_slice(&chk);
        if !password.is_empty() {
            let stream = stream(password, &salt, OPSLIMIT, MEMLIMIT)?;
            for (b, s) in body.iter_mut().zip(stream.iter()) {
                *b ^= *s;
            }
        }
        let mut raw = Vec::with_capacity(RAW_LEN);
        raw.extend_from_slice(SIG_ALG);
        raw.extend_from_slice(KDF_ALG);
        raw.extend_from_slice(CHK_ALG);
        raw.extend_from_slice(&salt);
        raw.extend_from_slice(&OPSLIMIT.to_le_bytes());
        raw.extend_from_slice(&MEMLIMIT.to_le_bytes());
        raw.extend_from_slice(body.as_ref());
        let text = format!("{COMMENT_PREFIX}{comment}\n{}\n", B64.encode(&raw));
        Ok(B64.encode(text))
    }

    /// 形が違う・合言葉が違う（検査値が合わない）は UPD-006。
    pub fn from_tauri_string(text: &str, password: &str) -> Result<KeyFile, Event> {
        let t = match B64.decode(text.trim()) {
            Ok(b) => String::from_utf8(b).map_err(|_| upd(6))?,
            Err(_) => text.to_string(),
        };
        let line = t
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("untrusted comment"))
            .ok_or_else(|| upd(6))?;
        let raw = Zeroizing::new(B64.decode(line).map_err(|_| upd(6))?);
        if raw.len() != RAW_LEN
            || &raw[..2] != SIG_ALG
            || &raw[2..4] != KDF_ALG
            || &raw[4..6] != CHK_ALG
        {
            return Err(upd(6));
        }
        let salt = &raw[6..38];
        let ops = u64::from_le_bytes(raw[38..46].try_into().unwrap());
        let mem = u64::from_le_bytes(raw[46..54].try_into().unwrap());
        let mut body = Zeroizing::new([0u8; STREAM_LEN]);
        body.copy_from_slice(&raw[54..]);
        if !password.is_empty() {
            let stream = stream(password, salt, ops, mem)?;
            for (b, s) in body.iter_mut().zip(stream.iter()) {
                *b ^= *s;
            }
        }
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&body[..8]);
        let kp: [u8; 64] = body[8..72].try_into().unwrap();
        let chk = checksum(&key_id, &kp);
        if chk[..] != body[72..] {
            return Err(upd(6));
        }
        let signing = SigningKey::from_keypair_bytes(&kp).map_err(|_| upd(6))?;
        Ok(KeyFile { key_id, signing })
    }

    /// `path` に鍵、`path.pub` に公開鍵（どちらも tauri の形）。既にある鍵のファイルは `force` の時だけ置き換え、無ければ
    /// STO-011（段1設計 決め21。tauri-cli の `save_keypair` も `--force` が無ければ止める）。上書きしないのは OS の上書きしない
    /// 置き換えで決め、確かめてから書く道を持たない（競りが無い）。`.pub` は鍵を置いた後に置き換える。
    pub fn save(
        &self,
        path: &Path,
        password: &str,
        comment: &str,
        force: bool,
    ) -> Result<(), Event> {
        use std::io::Write as _;
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|_| upd(6))?;
        }
        let text = self.to_tauri_string(password, comment)?;
        if force {
            core_common::atomic::replace_file(path, text.as_bytes()).map_err(|_| upd(6))?;
        } else {
            let tmp = core_common::atomic::temp_path(path).map_err(|_| upd(6))?;
            let written = std::fs::File::create(&tmp).and_then(|mut f| {
                f.write_all(text.as_bytes())?;
                f.sync_all()
            });
            let placed = written.and_then(|()| core_common::atomic::rename_noreplace(&tmp, path));
            if let Err(e) = placed {
                let _ = std::fs::remove_file(&tmp);
                return Err(if e.kind() == std::io::ErrorKind::AlreadyExists {
                    Event::new(core_common::error::Category::STO, 11)
                } else {
                    upd(6)
                });
            }
        }
        let pub_path = std::path::PathBuf::from(format!("{}.pub", path.display()));
        core_common::atomic::replace_file(&pub_path, self.public().to_tauri_string().as_bytes())
            .map_err(|_| upd(6))
    }

    pub fn load(path: &Path, password: &str) -> Result<KeyFile, Event> {
        let text = std::fs::read_to_string(path).map_err(|_| upd(6))?;
        Self::from_tauri_string(&text, password)
    }
}

fn checksum(key_id: &[u8; 8], kp: &[u8]) -> [u8; 32] {
    use blake2::digest::consts::U32;
    use blake2::Digest as _;
    let mut h = blake2::Blake2b::<U32>::new();
    h.update(SIG_ALG);
    h.update(key_id);
    h.update(kp);
    let out = h.finalize();
    let mut r = [0u8; 32];
    r.copy_from_slice(&out[..]);
    r
}

/// libsodium の pickparams（minisign の raw_scrypt_params と同じ）。
fn scrypt_params(opslimit: u64, memlimit: u64) -> Result<scrypt::Params, Event> {
    if memlimit > MEMLIMIT_MAX {
        return Err(upd(6));
    }
    let opslimit = opslimit.max(32768);
    let r = 8u32;
    let mut n_log2 = 1u8;
    let p;
    if opslimit < memlimit / 32 {
        p = 1u32;
        let maxn = opslimit / (u64::from(r) * 4);
        while n_log2 < 63 {
            if 1u64 << n_log2 > maxn / 2 {
                break;
            }
            n_log2 += 1;
        }
    } else {
        let maxn = memlimit / (u64::from(r) * 128);
        while n_log2 < 63 {
            if 1u64 << n_log2 > maxn / 2 {
                break;
            }
            n_log2 += 1;
        }
        let maxrp = ((opslimit / 4) / (1u64 << n_log2)).min(0x3fff_ffff);
        p = (maxrp as u32) / r;
    }
    if n_log2 > N_LOG2_MAX {
        return Err(upd(6));
    }
    scrypt::Params::new(n_log2, r, p, scrypt::Params::RECOMMENDED_LEN).map_err(|_| upd(6))
}

fn stream(
    password: &str,
    salt: &[u8],
    ops: u64,
    mem: u64,
) -> Result<Zeroizing<[u8; STREAM_LEN]>, Event> {
    let params = scrypt_params(ops, mem)?;
    let mut out = Zeroizing::new([0u8; STREAM_LEN]);
    scrypt::scrypt(password.as_bytes(), salt, &params, out.as_mut()).map_err(|_| upd(6))?;
    Ok(out)
}

#[cfg(test)]
pub(crate) fn params_for_test(ops: u64, mem: u64) -> (u8, u32, u32) {
    let p = scrypt_params(ops, mem).unwrap();
    (p.log_n(), p.r(), p.p())
}
