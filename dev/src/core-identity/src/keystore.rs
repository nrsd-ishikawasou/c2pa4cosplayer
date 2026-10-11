// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-086・B-090・B-091：鍵保管（第2章 7.1・7.5・7.6）。実体は OS の鍵保管・合言葉のファイル・記憶（試験）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_common::secret::Secret;
use zeroize::Zeroizing;

use crate::{aut, ITEM_DEVICE_KEY, ITEM_ROOT_KEY, ITEM_SIGNING_KEY, KEYSTORE_SERVICE};

/// 保管の実体。値は秘密のバイト列。
pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event>;
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event>;
    fn delete(&self, name: &str) -> Result<(), Event>;
    fn names(&self) -> Result<Vec<String>, Event>;
    /// 合言葉での解除。合言葉のファイル以外は解除する物が無い（AUT-004）。
    fn unlock(&self, _passphrase: &str) -> Result<(), Event> {
        Err(aut(4))
    }
    fn is_unlocked(&self) -> bool {
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum KeystoreStatus {
    /// OS の鍵保管。
    Os,
    /// 合言葉のファイル（解除済み）。
    FileUnlocked,
    /// 合言葉のファイル（解除が要る）。
    FileLocked,
    /// 試験の記憶。
    Memory,
}

/// OS の鍵保管（keyring）。
pub struct OsStore;

impl OsStore {
    pub fn available() -> bool {
        keyring::Entry::store_status().is_ok()
    }
    fn entry(name: &str) -> Result<keyring_core::Entry, Event> {
        // 既定の保管を初期化する（v1 の最初の Entry::new が行う）
        let _ = keyring::Entry::store_status();
        #[cfg(windows)]
        {
            let mut m = std::collections::HashMap::new();
            m.insert("persistence", "Local");
            keyring_core::Entry::new_with_modifiers(KEYSTORE_SERVICE, name, &m).map_err(|_| aut(1))
        }
        #[cfg(not(windows))]
        {
            keyring_core::Entry::new(KEYSTORE_SERVICE, name).map_err(|_| aut(1))
        }
    }
}

impl SecretStore for OsStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        match Self::entry(name)?.get_secret() {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => {
                tracing::warn!(error = %e, "keystore read");
                Err(aut(2))
            }
        }
    }
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        let e = Self::entry(name)?;
        #[cfg(windows)]
        {
            // 既にある項目の保存の種類が Local でなければ作り直す（第2章 7.5）
            if let Ok(attrs) = e.get_attributes() {
                if attrs
                    .get("persistence")
                    .map(|p| !p.eq_ignore_ascii_case("local"))
                    .unwrap_or(false)
                {
                    let _ = e.delete_credential();
                }
            }
        }
        e.set_secret(value).map_err(|err| {
            tracing::warn!(error = %err, "keystore write");
            aut(1)
        })
    }
    fn delete(&self, name: &str) -> Result<(), Event> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring_core::Error::NoEntry) => Ok(()),
            Err(_) => Err(aut(1)),
        }
    }
    fn names(&self) -> Result<Vec<String>, Event> {
        Ok([ITEM_ROOT_KEY, ITEM_SIGNING_KEY, ITEM_DEVICE_KEY]
            .iter()
            .map(|s| s.to_string())
            .collect())
    }
}

/// 合言葉で暗号化したファイル（Secret Service の無い Linux。age の scrypt、2^18）。
pub struct FileStore {
    path: PathBuf,
    passphrase: Mutex<Option<Secret<String>>>,
    cache: Mutex<BTreeMap<String, Zeroizing<Vec<u8>>>>,
}

pub const SCRYPT_LOG_N: u8 = 18;

impl FileStore {
    pub fn new(data_dir: &Path) -> FileStore {
        FileStore {
            path: data_dir.join("identity").join("key.age"),
            passphrase: Mutex::new(None),
            cache: Mutex::new(BTreeMap::new()),
        }
    }
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
    pub fn is_unlocked(&self) -> bool {
        self.passphrase.lock().unwrap().is_some()
    }
    /// 合言葉で開く（無ければ空で始める）。合言葉が違えば AUT-004。
    pub fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        let map = if self.path.exists() {
            let bytes = std::fs::read(&self.path).map_err(|_| aut(2))?;
            Self::decrypt(&bytes, passphrase)?
        } else {
            BTreeMap::new()
        };
        *self.cache.lock().unwrap() = map;
        *self.passphrase.lock().unwrap() = Some(Secret::new(passphrase.to_string()));
        Ok(())
    }
    pub fn lock(&self) {
        *self.passphrase.lock().unwrap() = None;
        self.cache.lock().unwrap().clear();
    }
    fn decrypt(
        bytes: &[u8],
        passphrase: &str,
    ) -> Result<BTreeMap<String, Zeroizing<Vec<u8>>>, Event> {
        use age::secrecy::SecretString;
        let identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_string()));
        let dec = age::Decryptor::new(bytes).map_err(|_| aut(2))?;
        let mut r = dec
            .decrypt(std::iter::once(&identity as &dyn age::Identity))
            .map_err(|_| aut(4))?;
        let mut json = Vec::new();
        r.read_to_end(&mut json).map_err(|_| aut(2))?;
        let raw: BTreeMap<String, String> = serde_json::from_slice(&json).map_err(|_| aut(2))?;
        use base64::Engine as _;
        let mut out = BTreeMap::new();
        for (k, v) in raw {
            out.insert(
                k,
                Zeroizing::new(
                    base64::engine::general_purpose::STANDARD
                        .decode(v)
                        .map_err(|_| aut(2))?,
                ),
            );
        }
        Ok(out)
    }
    fn save(&self) -> Result<(), Event> {
        use age::secrecy::SecretString;
        use base64::Engine as _;
        let pass = self.passphrase.lock().unwrap();
        let pass = pass.as_ref().ok_or_else(|| aut(4))?;
        let map = self.cache.lock().unwrap();
        let raw: BTreeMap<String, String> = map
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    base64::engine::general_purpose::STANDARD.encode(v.as_slice()),
                )
            })
            .collect();
        let json = serde_json::to_vec(&raw).map_err(|_| aut(1))?;
        let mut recipient = age::scrypt::Recipient::new(SecretString::from(pass.expose().clone()));
        recipient.set_work_factor(SCRYPT_LOG_N);
        let enc =
            age::Encryptor::with_recipients(std::iter::once(&recipient as &dyn age::Recipient))
                .map_err(|_| aut(1))?;
        let mut out = Vec::new();
        let mut w = enc.wrap_output(&mut out).map_err(|_| aut(1))?;
        w.write_all(&json).map_err(|_| aut(1))?;
        w.finish().map_err(|_| aut(1))?;
        std::fs::create_dir_all(self.path.parent().unwrap()).map_err(|_| aut(1))?;
        core_common::atomic::replace_file(&self.path, &out).map_err(|_| aut(1))
    }
}

impl SecretStore for FileStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        if !self.is_unlocked() {
            return Err(aut(4));
        }
        Ok(self.cache.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        if !self.is_unlocked() {
            return Err(aut(4));
        }
        self.cache
            .lock()
            .unwrap()
            .insert(name.to_string(), Zeroizing::new(value.to_vec()));
        self.save()
    }
    fn delete(&self, name: &str) -> Result<(), Event> {
        if !self.is_unlocked() {
            return Err(aut(4));
        }
        self.cache.lock().unwrap().remove(name);
        self.save()
    }
    fn names(&self) -> Result<Vec<String>, Event> {
        Ok(self.cache.lock().unwrap().keys().cloned().collect())
    }
    fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        FileStore::unlock(self, passphrase)
    }
    fn is_unlocked(&self) -> bool {
        FileStore::is_unlocked(self)
    }
}

/// 試験の記憶の保管。
#[derive(Default)]
pub struct MemoryStore {
    map: Mutex<BTreeMap<String, Zeroizing<Vec<u8>>>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        Ok(self.map.lock().unwrap().get(name).cloned())
    }
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        self.map
            .lock()
            .unwrap()
            .insert(name.to_string(), Zeroizing::new(value.to_vec()));
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), Event> {
        self.map.lock().unwrap().remove(name);
        Ok(())
    }
    fn names(&self) -> Result<Vec<String>, Event> {
        Ok(self.map.lock().unwrap().keys().cloned().collect())
    }
}

/// 鍵の控えの形（第2章 7.1、第8章 5.2 の `keys/`）。PKCS#8 の DER。
pub struct Pkcs8Pair {
    pub root: Zeroizing<Vec<u8>>,
    pub signing: Zeroizing<Vec<u8>>,
}

pub struct Keystore {
    store: Box<dyn SecretStore>,
    status: Mutex<KeystoreStatus>,
    /// 一括の書き出しの間だけ保持する署名用の鍵（第2章 7.6）。
    batch: Mutex<Option<Zeroizing<Vec<u8>>>>,
}

impl Keystore {
    pub fn with_store(store: Box<dyn SecretStore>, status: KeystoreStatus) -> Keystore {
        Keystore {
            store,
            status: Mutex::new(status),
            batch: Mutex::new(None),
        }
    }
    pub fn os() -> Keystore {
        Keystore::with_store(Box::new(OsStore), KeystoreStatus::Os)
    }
    pub fn file(store: FileStore) -> Keystore {
        let status = if store.is_unlocked() {
            KeystoreStatus::FileUnlocked
        } else {
            KeystoreStatus::FileLocked
        };
        Keystore::with_store(Box::new(store), status)
    }
    pub fn memory() -> Keystore {
        Keystore::with_store(Box::new(MemoryStore::default()), KeystoreStatus::Memory)
    }
    pub fn status(&self) -> KeystoreStatus {
        *self.status.lock().unwrap()
    }
    /// 合言葉のファイルの解除（B-090）。合言葉が違えば AUT-004。
    pub fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        self.store.unlock(passphrase)?;
        let mut s = self.status.lock().unwrap();
        if *s == KeystoreStatus::FileLocked {
            *s = KeystoreStatus::FileUnlocked;
        }
        Ok(())
    }

    pub fn store(&self) -> &dyn SecretStore {
        self.store.as_ref()
    }

    /// 署名用の鍵を読んで `f` に渡し、使い終えたら消す。一括の間は保持したものを使う。
    pub fn with_signing_key<T>(
        &self,
        f: impl FnOnce(&[u8]) -> Result<T, Event>,
    ) -> Result<T, Event> {
        if let Some(k) = self.batch.lock().unwrap().as_ref() {
            return f(k);
        }
        let k = self.store.get(ITEM_SIGNING_KEY)?.ok_or_else(|| aut(2))?;
        f(&k)
    }
    pub fn with_root_key<T>(&self, f: impl FnOnce(&[u8]) -> Result<T, Event>) -> Result<T, Event> {
        let k = self.store.get(ITEM_ROOT_KEY)?.ok_or_else(|| aut(2))?;
        f(&k)
    }
    pub fn begin_batch(&self) -> Result<(), Event> {
        let k = self.store.get(ITEM_SIGNING_KEY)?.ok_or_else(|| aut(2))?;
        *self.batch.lock().unwrap() = Some(k);
        Ok(())
    }
    pub fn end_batch(&self) {
        *self.batch.lock().unwrap() = None;
    }

    pub fn set_root_key(&self, pkcs8: &[u8]) -> Result<(), Event> {
        self.store.set(ITEM_ROOT_KEY, pkcs8)
    }
    pub fn set_signing_key(&self, pkcs8: &[u8]) -> Result<(), Event> {
        self.store.set(ITEM_SIGNING_KEY, pkcs8)
    }
    pub fn has_keys(&self) -> Result<bool, Event> {
        Ok(self.store.get(ITEM_ROOT_KEY)?.is_some() && self.store.get(ITEM_SIGNING_KEY)?.is_some())
    }

    pub fn export_keys(&self) -> Result<Pkcs8Pair, Event> {
        Ok(Pkcs8Pair {
            root: self.store.get(ITEM_ROOT_KEY)?.ok_or_else(|| aut(2))?,
            signing: self.store.get(ITEM_SIGNING_KEY)?.ok_or_else(|| aut(2))?,
        })
    }
    pub fn import_keys(&self, pair: &Pkcs8Pair) -> Result<(), Event> {
        self.store.set(ITEM_ROOT_KEY, &pair.root)?;
        self.store.set(ITEM_SIGNING_KEY, &pair.signing)
    }

    /// 端末の鍵（Ed25519）。無ければ作る。控えに含めず同期しない（第2章 7.1）。
    pub fn device_key(&self) -> Result<ed25519_dalek::SigningKey, Event> {
        if let Some(seed) = self.store.get(ITEM_DEVICE_KEY)? {
            let bytes: [u8; 32] = seed.as_slice().try_into().map_err(|_| aut(2))?;
            return Ok(ed25519_dalek::SigningKey::from_bytes(&bytes));
        }
        let mut seed = Zeroizing::new([0u8; 32]);
        getrandom::fill(seed.as_mut()).map_err(|_| aut(1))?;
        self.store.set(ITEM_DEVICE_KEY, seed.as_ref())?;
        Ok(ed25519_dalek::SigningKey::from_bytes(&seed))
    }
    pub fn device_id(&self) -> Result<DeviceId, Event> {
        Ok(DeviceId::from_pubkey(
            &self.device_key()?.verifying_key().to_bytes(),
        ))
    }

    /// 秘密の項目（`tsa-<事業者の番号>` 等）。
    pub fn set_secret(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        self.store.set(name, value)
    }
    pub fn get_secret(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        self.store.get(name)
    }
    pub fn delete_secret(&self, name: &str) -> Result<(), Event> {
        self.store.delete(name)
    }

    /// 「この端末の記録を消す」（第9章 2.3）：鍵を全部消す。
    pub fn wipe_keys(&self) -> Result<(), Event> {
        self.end_batch();
        for n in self.store.names()? {
            self.store.delete(&n)?;
        }
        Ok(())
    }
}
