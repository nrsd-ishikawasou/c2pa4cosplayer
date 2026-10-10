// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 回復の鍵（第8章 5.1。段1設計 2・10）：X25519。公開鍵は端末に依らない設定、秘密鍵は OS の鍵保管と緊急キット。

use base64::Engine as _;
use core_common::error::Event;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::container::wrap_recovery;
use crate::{bak, keys, BackupEnv};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryKey {
    /// `age1…`。
    pub public: String,
}

impl RecoveryKey {
    /// 新しい鍵対（秘密鍵は `AGE-SECRET-KEY-1…`）。
    pub fn generate() -> (RecoveryKey, Zeroizing<String>) {
        let id = age::x25519::Identity::generate();
        let public = id.to_public().to_string();
        let secret = {
            use age::secrecy::ExposeSecret as _;
            Zeroizing::new(id.to_string().expose_secret().to_string())
        };
        (RecoveryKey { public }, secret)
    }

    pub fn from_settings(env: &BackupEnv) -> Option<RecoveryKey> {
        env.settings.get(keys::RECOVERY_PUBLIC).and_then(|v| {
            v.as_str().map(|s| RecoveryKey {
                public: s.to_string(),
            })
        })
    }

    /// 初回（最初の置き場の `add`）と「回復の鍵を作り直す」：公開鍵を設定、秘密鍵を鍵保管へ。戻りは緊急キットに渡す秘密鍵。
    pub fn setup(env: &BackupEnv) -> Result<(RecoveryKey, Zeroizing<String>), Event> {
        let (key, secret) = RecoveryKey::generate();
        env.keystore
            .set_secret(keys::KEYSTORE_RECOVERY, secret.as_bytes())?;
        env.settings
            .set(keys::RECOVERY_PUBLIC, Value::String(key.public.clone()))?;
        // 古い合言葉の包みは古い鍵の物なので捨てる（合言葉を決め直す）
        env.settings.set(keys::RECOVERY_WRAPPED, Value::Null)?;
        Ok((key, secret))
    }

    /// 鍵保管の秘密鍵。
    pub fn secret(env: &BackupEnv) -> Result<Zeroizing<String>, Event> {
        let b = env
            .keystore
            .get_secret(keys::KEYSTORE_RECOVERY)?
            .ok_or_else(|| bak(3))?;
        Ok(Zeroizing::new(
            String::from_utf8(b.to_vec()).map_err(|_| bak(3))?,
        ))
    }
}

/// 合言葉を決める・変える：秘密鍵を合言葉で包んで設定に持つ（毎回の控えに添える）。
pub fn set_passphrase(env: &BackupEnv, passphrase: &str) -> Result<(), Event> {
    let secret = RecoveryKey::secret(env)?;
    let blob = wrap_recovery(&secret, passphrase)?;
    env.settings.set(
        keys::RECOVERY_WRAPPED,
        Value::String(base64::engine::general_purpose::STANDARD.encode(blob)),
    )
}

/// 包んだ秘密鍵（無ければ合言葉が未設定）。
pub fn wrapped_blob(env: &BackupEnv) -> Result<Vec<u8>, Event> {
    let s = env
        .settings
        .get(keys::RECOVERY_WRAPPED)
        .and_then(|v| v.as_str().map(String::from))
        .ok_or_else(|| bak(2))?;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|_| bak(3))
}
