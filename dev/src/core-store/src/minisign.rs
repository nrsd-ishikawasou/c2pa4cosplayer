// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 更新の電子署名の形（minisign。tauri-plugin-updater・`tauri signer` と同じ形。B-034）。検証は app-client、署名は app-operator。
//! 公開鍵：base64 の中に「untrusted comment」の行と、base64（`Ed` ‖ 鍵の番号8 ‖ 公開鍵32）の行。
//! 署名：base64 の中に、untrusted comment、base64（`Ed`／`ED` ‖ 鍵の番号8 ‖ 署名64）、`trusted comment: …`、base64（全体の署名64）。
//! `ED` は BLAKE2b-512 の前ハッシュ（minisign 0.8 以降の既定）、`Ed` は生の本文。

use base64::Engine as _;
use core_common::error::Event;
use ed25519_dalek::{Signature, Signer as _, SigningKey, Verifier as _, VerifyingKey};

use core_common::error::Category;

fn upd(n: u16) -> Event {
    Event::new(Category::UPD, n)
}

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey {
    pub key_id: [u8; 8],
    pub key: VerifyingKey,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SignatureBox {
    pub prehashed: bool,
    pub key_id: [u8; 8],
    pub signature: Signature,
    pub trusted_comment: String,
    pub global_signature: Signature,
}

fn decode_text(b64_or_text: &str) -> String {
    // tauri は公開鍵・署名のファイルの全文を base64 で持つ。生の文も受ける。
    match B64.decode(b64_or_text.trim()) {
        Ok(bytes) => String::from_utf8(bytes).unwrap_or_else(|_| b64_or_text.to_string()),
        Err(_) => b64_or_text.to_string(),
    }
}

impl PublicKey {
    pub fn parse(text: &str) -> Result<PublicKey, Event> {
        let t = decode_text(text);
        let line = t
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty() && !l.starts_with("untrusted comment"))
            .ok_or_else(|| upd(3))?;
        let raw = B64.decode(line).map_err(|_| upd(3))?;
        if raw.len() != 42 || &raw[..2] != b"Ed" {
            return Err(upd(3));
        }
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&raw[2..10]);
        let mut pk = [0u8; 32];
        pk.copy_from_slice(&raw[10..42]);
        Ok(PublicKey {
            key_id,
            key: VerifyingKey::from_bytes(&pk).map_err(|_| upd(3))?,
        })
    }
    /// tauri の設定に置く形（公開鍵のファイルの全文の base64）。
    pub fn to_tauri_string(&self) -> String {
        let mut raw = b"Ed".to_vec();
        raw.extend_from_slice(&self.key_id);
        raw.extend_from_slice(self.key.as_bytes());
        let text = format!(
            "untrusted comment: minisign public key\n{}\n",
            B64.encode(raw)
        );
        B64.encode(text)
    }
}

impl SignatureBox {
    pub fn parse(text: &str) -> Result<SignatureBox, Event> {
        let t = decode_text(text);
        let lines: Vec<&str> = t.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
        if lines.len() < 4 {
            return Err(upd(3));
        }
        let raw = B64.decode(lines[1]).map_err(|_| upd(3))?;
        if raw.len() != 74 {
            return Err(upd(3));
        }
        let prehashed = match &raw[..2] {
            b"Ed" => false,
            b"ED" => true,
            _ => return Err(upd(3)),
        };
        let mut key_id = [0u8; 8];
        key_id.copy_from_slice(&raw[2..10]);
        let signature = Signature::from_slice(&raw[10..74]).map_err(|_| upd(3))?;
        let trusted_comment = lines[2]
            .strip_prefix("trusted comment:")
            .map(|s| s.trim().to_string())
            .ok_or_else(|| upd(3))?;
        let g = B64.decode(lines[3]).map_err(|_| upd(3))?;
        let global_signature = Signature::from_slice(&g).map_err(|_| upd(3))?;
        Ok(SignatureBox {
            prehashed,
            key_id,
            signature,
            trusted_comment,
            global_signature,
        })
    }
}

fn prehash(bytes: &[u8]) -> Vec<u8> {
    use blake2::Digest as _;
    blake2::Blake2b512::digest(bytes).to_vec()
}

/// 本文（配布物のバイト列）と署名を確かめる。鍵の番号・本文の署名・trusted comment の署名の3つ。
pub fn verify(pk: &PublicKey, sig: &SignatureBox, content: &[u8]) -> Result<(), Event> {
    if pk.key_id != sig.key_id {
        return Err(upd(3));
    }
    let body: Vec<u8> = if sig.prehashed {
        prehash(content)
    } else {
        content.to_vec()
    };
    pk.key.verify(&body, &sig.signature).map_err(|_| upd(3))?;
    let mut global = sig.signature.to_bytes().to_vec();
    global.extend_from_slice(sig.trusted_comment.as_bytes());
    pk.key
        .verify(&global, &sig.global_signature)
        .map_err(|_| upd(3))
}

/// 試験と運営の道具のための署名（`tauri signer sign` と同じ形。前ハッシュ）。
pub fn sign(secret: &SigningKey, key_id: [u8; 8], content: &[u8], trusted_comment: &str) -> String {
    let signature = secret.sign(&prehash(content));
    let mut raw = b"ED".to_vec();
    raw.extend_from_slice(&key_id);
    raw.extend_from_slice(&signature.to_bytes());
    let mut global = signature.to_bytes().to_vec();
    global.extend_from_slice(trusted_comment.as_bytes());
    let gsig = secret.sign(&global);
    let text = format!(
        "untrusted comment: signature from tauri secret key\n{}\ntrusted comment: {}\n{}\n",
        B64.encode(raw),
        trusted_comment,
        B64.encode(gsig.to_bytes())
    );
    B64.encode(text)
}

pub fn public_key_of(secret: &SigningKey, key_id: [u8; 8]) -> PublicKey {
    PublicKey {
        key_id,
        key: secret.verifying_key(),
    }
}
