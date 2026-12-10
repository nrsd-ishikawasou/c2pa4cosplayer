// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 回復の鍵（第8章 5.1。段1設計 決め2・32・33・36）：X25519。公開鍵と合言葉で包んだ秘密鍵は端末に依らない
//! 設定（どの端末の控えも同じ鍵で暗号化する）、秘密鍵は各端末の OS の鍵保管と緊急キットの印刷。

use base64::Engine as _;
use core_common::error::Event;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::container::{public_of, unwrap_recovery, wrap_recovery};
use crate::passphrase::{PassphrasePolicy, StandardPolicy};
use crate::{bak, keys, BackupEnv};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecoveryKey {
    /// `age1…`。
    pub public: String,
}

fn b64(bytes: &[u8]) -> Value {
    Value::String(base64::engine::general_purpose::STANDARD.encode(bytes))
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

    /// 最初の置き場（`Destinations::add`）で作る：公開鍵を設定、秘密鍵を鍵保管へ。合言葉の包みと印刷の印は
    /// 空にする（古い鍵の物なので）。戻りは緊急キットに渡す秘密鍵。
    pub fn setup(env: &BackupEnv) -> Result<(RecoveryKey, Zeroizing<String>), Event> {
        let (key, secret) = RecoveryKey::generate();
        env.keystore
            .set_secret(keys::KEYSTORE_RECOVERY, secret.as_bytes())?;
        env.settings
            .set(keys::RECOVERY_PUBLIC, Value::String(key.public.clone()))?;
        env.settings.set(keys::RECOVERY_WRAPPED, Value::Null)?;
        env.settings.set(keys::HAS_KIT, Value::Bool(false))?;
        Ok((key, secret))
    }

    /// この端末で控えを暗号化し確かめる鍵が揃っているか（段1設計 決め19・33）。設定に公開鍵が無い、鍵保管に
    /// 秘密鍵が無い、秘密鍵から作った公開鍵が設定と違う（別の端末で作り直した）、のどれかで BAK-013。
    pub fn ready(env: &BackupEnv) -> Result<(RecoveryKey, Zeroizing<String>), Event> {
        let key = RecoveryKey::from_settings(env).ok_or_else(|| bak(13))?;
        let b = env
            .keystore
            .get_secret(keys::KEYSTORE_RECOVERY)?
            .ok_or_else(|| bak(13))?;
        let secret = Zeroizing::new(String::from_utf8(b.to_vec()).map_err(|_| bak(13))?);
        if public_of(&secret).map_err(|_| bak(13))? != key.public {
            return Err(bak(13));
        }
        Ok((key, secret))
    }

    /// 鍵保管の秘密鍵（`ready` を通す）。
    pub fn secret(env: &BackupEnv) -> Result<Zeroizing<String>, Event> {
        Ok(RecoveryKey::ready(env)?.1)
    }

    /// 回復の鍵を作り直す（段1設計 決め36。印刷を失った時）。新しい合言葉で包み、印刷の印を空にする。次の
    /// 控えは置き場ごとに全体になる（連なりの鍵が設定と違うため。writer）。戻りは緊急キットに渡す秘密鍵。
    pub fn recreate(env: &BackupEnv, passphrase: &str) -> Result<Zeroizing<String>, Event> {
        if !StandardPolicy::load(&env.assets_dir)
            .check(passphrase, false)
            .accepted
        {
            return Err(bak(2));
        }
        let (key, secret) = RecoveryKey::generate();
        let blob = wrap_recovery(&secret, passphrase)?;
        env.keystore
            .set_secret(keys::KEYSTORE_RECOVERY, secret.as_bytes())?;
        env.settings
            .set(keys::RECOVERY_PUBLIC, Value::String(key.public))?;
        env.settings.set(keys::RECOVERY_WRAPPED, b64(&blob))?;
        env.settings.set(keys::HAS_KIT, Value::Bool(false))?;
        Ok(secret)
    }

    /// 鍵保管に合う秘密鍵が無い端末で、設定の包みを合言葉で開いて入れる（段1設計 決め33）。包みが無ければ
    /// BAK-002、開けなければ BAK-003・BAK-004、公開鍵が設定と違えば BAK-013。
    pub fn unlock(env: &BackupEnv, passphrase: &str) -> Result<(), Event> {
        let blob = wrapped_blob(env)?;
        let secret = unwrap_recovery(&blob, passphrase)?;
        let key = RecoveryKey::from_settings(env).ok_or_else(|| bak(13))?;
        if public_of(&secret)? != key.public {
            return Err(bak(13));
        }
        env.keystore
            .set_secret(keys::KEYSTORE_RECOVERY, secret.as_bytes())
    }

    /// 戻しで開くのに使った秘密鍵を受け継ぐ（段1設計 決め33）。設定の公開鍵と同じ時だけ鍵保管に入れ、包みが
    /// 設定に無ければ控えの `recovery.age` を包みにする。戻りは入れたか。
    pub fn adopt(
        env: &BackupEnv,
        secret: &str,
        recovery_blob: Option<&[u8]>,
    ) -> Result<bool, Event> {
        let Some(key) = RecoveryKey::from_settings(env) else {
            return Ok(false);
        };
        if public_of(secret)? != key.public {
            return Ok(false);
        }
        env.keystore
            .set_secret(keys::KEYSTORE_RECOVERY, secret.as_bytes())?;
        if wrapped_blob(env).is_err() {
            if let Some(b) = recovery_blob {
                env.settings.set(keys::RECOVERY_WRAPPED, b64(b))?;
            }
        }
        Ok(true)
    }
}

/// 合言葉を決める・変える：秘密鍵を合言葉で包んで設定に持つ（毎回の控えに添える。端末に依らない）。
pub fn set_passphrase(env: &BackupEnv, passphrase: &str) -> Result<(), Event> {
    let (_, secret) = RecoveryKey::ready(env)?;
    let blob = wrap_recovery(&secret, passphrase)?;
    env.settings.set(keys::RECOVERY_WRAPPED, b64(&blob))
}

/// 包んだ秘密鍵（無ければ合言葉がまだ決まっていない。BAK-002）。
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
