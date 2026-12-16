// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-086・B-090・B-091：鍵保管（第2章 7.1・7.5・7.6）。実体は OS の鍵保管・合言葉のファイル・記憶（試験）。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_common::secret::Secret;
use core_store::jws::CertDer;
use zeroize::Zeroizing;

use crate::signer::CertState;
use crate::{aut, ITEM_DEVICE_KEY, ITEM_ROOT_KEY, ITEM_SIGNING_KEY};

/// 保管の実体。値は秘密のバイト列。
pub(crate) trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event>;
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event>;
    fn delete(&self, name: &str) -> Result<(), Event>;
    fn names(&self) -> Result<Vec<String>, Event>;
    /// 合言葉での解除。合言葉のファイル以外は解除する物が無い（AUT-004）。
    fn unlock(&self, _passphrase: &str) -> Result<(), Event> {
        Err(aut(4))
    }
    /// 合言葉のファイルを新しく始める（段1設計 決め17）。合言葉のファイル以外は始める物が無い（AUT-004）。
    fn create(&self, _passphrase: &str) -> Result<(), Event> {
        Err(aut(4))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum KeystoreStatus {
    /// OS の鍵保管。
    Os,
    /// 合言葉のファイル（まだ無い。初回に合言葉を決める）。
    FileUnset,
    /// 合言葉のファイル（解除済み）。
    FileUnlocked,
    /// 合言葉のファイル（解除が要る）。
    FileLocked,
    /// 試験の記憶。
    Memory,
}

/// OS の鍵保管（keyring）。service の名は構成から受ける（本人のアプリと引き継ぎの窓を分ける。段1設計 決め20）。
pub struct OsStore {
    service: String,
}

impl OsStore {
    pub fn new(service: &str) -> OsStore {
        OsStore {
            service: service.to_string(),
        }
    }
    pub fn service(&self) -> &str {
        &self.service
    }
    pub fn available() -> bool {
        keyring::Entry::store_status().is_ok()
    }
    fn entry(&self, name: &str) -> Result<keyring_core::Entry, Event> {
        // 既定の保管を初期化する（v1 の最初の Entry::new が行う）
        let _ = keyring::Entry::store_status();
        #[cfg(windows)]
        {
            let mut m = std::collections::HashMap::new();
            m.insert("persistence", "Local");
            keyring_core::Entry::new_with_modifiers(&self.service, name, &m).map_err(|_| aut(1))
        }
        #[cfg(not(windows))]
        {
            keyring_core::Entry::new(&self.service, name).map_err(|_| aut(1))
        }
    }
}

impl SecretStore for OsStore {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        match self.entry(name)?.get_secret() {
            Ok(v) => Ok(Some(Zeroizing::new(v))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => {
                tracing::warn!(error = %e, "keystore read");
                Err(aut(2))
            }
        }
    }
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        let e = self.entry(name)?;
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
        match self.entry(name)?.delete_credential() {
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
/// 解除で受け付ける scrypt の強さの上限（2^22。第8章 5.3 の2 の控えと同じ。age の公式の Go の実装が受け入れる上限。
/// 機械の今の速さに依らない。段1設計 決め38）。
pub const SCRYPT_MAX_LOG_N: u8 = 22;

/// 端末ごとの鍵の置き場（データの置き場の直下の `keystore/`）。控え・同期・置き換えの取り込みのどれにも入らない
/// （段1設計 決め33。第8章 2.1）。
fn keystore_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("keystore")
}

/// 端末の公開鍵のファイル（暗号化しない。端末の番号を合言葉の前に示す。段1設計 決め34）。
pub fn device_file(data_dir: &Path) -> PathBuf {
    keystore_dir(data_dir).join("device.pub")
}

/// 鍵のファイルが Secret の portal の秘密で守られている印（Flatpak の版。利用者の合言葉では解けない。段1設計 決め43）。
pub fn portal_marker(data_dir: &Path) -> PathBuf {
    keystore_dir(data_dir).join("key.portal")
}

/// Secret の portal が返した `token`（次の `RetrieveSecret` に渡す。秘密ではない。決め43）。
pub fn portal_token_file(data_dir: &Path) -> PathBuf {
    keystore_dir(data_dir).join("portal-token")
}

/// portal の秘密から鍵のファイルの合言葉の代わりの字を導く（形が不定の秘密を SHA-256 で伸ばす。portal の文書の
/// 「要れば KDF で伸ばす」。決め43）。
pub fn portal_passphrase(secret: &[u8]) -> Zeroizing<String> {
    let mut input = Zeroizing::new(b"jp.nrsd.c2pa4cosplayer keystore".to_vec());
    input.extend_from_slice(secret);
    Zeroizing::new(core_common::hash::hex(&core_common::hash::sha256(&input)))
}

impl FileStore {
    pub fn new(data_dir: &Path) -> FileStore {
        FileStore {
            path: keystore_dir(data_dir).join("key.age"),
            passphrase: Mutex::new(None),
            cache: Mutex::new(BTreeMap::new()),
        }
    }
    pub fn exists(&self) -> bool {
        self.path.exists()
    }
    pub(crate) fn is_unlocked(&self) -> bool {
        self.passphrase.lock().unwrap().is_some()
    }
    /// 合言葉で開く。ファイルが無ければ AUT-002（鍵がない。新しく始めるのは `create`）、合言葉が違えば AUT-004。
    pub fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        let bytes = std::fs::read(&self.path).map_err(|_| aut(2))?;
        let map = Self::decrypt(&bytes, passphrase)?;
        *self.cache.lock().unwrap() = map;
        *self.passphrase.lock().unwrap() = Some(Secret::new(passphrase.to_string()));
        Ok(())
    }
    /// 新しく始める（段1設計 決め17。合言葉の強さは呼ぶ側が先に確かめる）。ファイルが有れば `unlock` と同じで上書きしない。
    /// 無ければ合言葉を記憶に置くだけで、ファイルは最初の鍵の書き込みで作る（途中でやめても空のファイルを残さない）。
    pub fn create(&self, passphrase: &str) -> Result<(), Event> {
        if self.path.exists() {
            return self.unlock(passphrase);
        }
        self.cache.lock().unwrap().clear();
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
        // 強さの上限は決まった値（段1設計 決め38。age の既定は作った時に測ったこの機械の速さに4を足した上限で、CPU と
        // 記憶が混むと正しい合言葉でも断る）。上限を超える見出しは本アプリが書いた鍵のファイルではないので AUT-002
        let mut identity = age::scrypt::Identity::new(SecretString::from(passphrase.to_string()));
        identity.set_max_work_factor(SCRYPT_MAX_LOG_N);
        let dec = age::Decryptor::new(bytes).map_err(|_| aut(2))?;
        let mut r = dec
            .decrypt(std::iter::once(&identity as &dyn age::Identity))
            .map_err(|e| match e {
                age::DecryptError::ExcessiveWork { .. } => aut(2),
                _ => aut(4),
            })?;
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
    fn create(&self, passphrase: &str) -> Result<(), Event> {
        FileStore::create(self, passphrase)
    }
}

/// 試験の記憶の保管。
#[derive(Default)]
pub(crate) struct MemoryStore {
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

/// 一括の保持（第2章 7.6）：開始の時の署名用の鍵と連なり（`x5c`）の写しと、重なった一括の数（段2設計の内側6）。
struct Held {
    key: Zeroizing<Vec<u8>>,
    x5c: Option<Vec<CertDer>>,
    count: usize,
}

/// 連鎖の行の署名に使う保持の鍵と、連なりの写し（無ければ今の証明書を使う）。
pub(crate) type HeldPair = (Zeroizing<Vec<u8>>, Option<Vec<CertDer>>);

/// 固定を外す見張り（`Keystore::pin` の戻り）。
pub(crate) struct PinGuard<'a>(&'a Keystore);

impl Drop for PinGuard<'_> {
    fn drop(&mut self) {
        self.0.unpin();
    }
}

/// 作り直しの間だけ置く固定：切り替える前の鍵と連なり（段2設計の内側5・6）。
struct Pinned {
    key: Zeroizing<Vec<u8>>,
    x5c: Vec<CertDer>,
}

/// 裏の保管を初回だけ差し替えられる包み（段1設計 決め40）。口は今の裏の保管へ読みの錠で委ね、差し替えは書きの錠。
struct Switchable(RwLock<Box<dyn SecretStore>>);

impl SecretStore for Switchable {
    fn get(&self, name: &str) -> Result<Option<Zeroizing<Vec<u8>>>, Event> {
        self.0.read().unwrap().get(name)
    }
    fn set(&self, name: &str, value: &[u8]) -> Result<(), Event> {
        self.0.read().unwrap().set(name, value)
    }
    fn delete(&self, name: &str) -> Result<(), Event> {
        self.0.read().unwrap().delete(name)
    }
    fn names(&self) -> Result<Vec<String>, Event> {
        self.0.read().unwrap().names()
    }
    fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        self.0.read().unwrap().unlock(passphrase)
    }
    fn create(&self, passphrase: &str) -> Result<(), Event> {
        self.0.read().unwrap().create(passphrase)
    }
}

pub struct Keystore {
    store: Switchable,
    status: Mutex<KeystoreStatus>,
    batch: Mutex<Option<Held>>,
    pin: Mutex<Option<Pinned>>,
    /// 一括が連なりを写す今の証明書（`IdentityStore::open` が渡す）。
    certs: Mutex<Option<Arc<RwLock<CertState>>>>,
    /// 端末の公開鍵のファイル（段1設計 決め34。記憶の鍵保管は無し）。
    device_file: Option<PathBuf>,
    /// この起動で取れた端末の番号（決め35 (a)）。
    device: Mutex<Option<DeviceId>>,
    /// 合言葉が決まる前（`FileUnset`）の端末の鍵。合言葉を決めた時に鍵のファイルへ書く（決め36）。
    pending_device: Mutex<Option<Zeroizing<[u8; 32]>>>,
}

impl Keystore {
    pub(crate) fn with_store(store: Box<dyn SecretStore>, status: KeystoreStatus) -> Keystore {
        Keystore {
            store: Switchable(RwLock::new(store)),
            status: Mutex::new(status),
            batch: Mutex::new(None),
            pin: Mutex::new(None),
            certs: Mutex::new(None),
            device_file: None,
            device: Mutex::new(None),
            pending_device: Mutex::new(None),
        }
    }
    /// 端末の公開鍵のファイルの置き場を足す（OS の鍵保管は呼ぶ側が `device_file(データの置き場)` を渡す。決め34）。
    pub fn with_device_file(mut self, path: PathBuf) -> Keystore {
        self.device_file = Some(path);
        self
    }
    /// OS の鍵保管（`service` は構成の名。本人のアプリは `DEFAULT_KEYSTORE_SERVICE`）。
    pub fn os(service: &str) -> Keystore {
        Keystore::with_store(Box::new(OsStore::new(service)), KeystoreStatus::Os)
    }
    pub fn file(store: FileStore) -> Keystore {
        let status = if !store.exists() {
            KeystoreStatus::FileUnset
        } else if store.is_unlocked() {
            KeystoreStatus::FileUnlocked
        } else {
            KeystoreStatus::FileLocked
        };
        // 公開鍵のファイルは鍵のファイルの隣（決め34）
        let device_file = store.path.with_file_name("device.pub");
        Keystore::with_store(Box::new(store), status).with_device_file(device_file)
    }
    /// OS の鍵保管に書けない初回に、裏の保管を合言葉のファイルへ替える（第2章 7.5・8 の1行目。段1設計 決め40）。状態は
    /// `file` と同じ決め方（ファイルが無ければ `FileUnset`）。今が OS の鍵保管でなければ AUT-018。署名の情報が無いことは
    /// 呼ぶ側（app-client）が確かめる。端末の公開鍵のファイルは、OS の鍵保管でも同じ `keystore/device.pub` に置く。
    /// 錠は1つずつ取って放す（入れ子にしない）。
    pub fn switch_to_file(&self, file: FileStore) -> Result<KeystoreStatus, Event> {
        if self.status() != KeystoreStatus::Os {
            return Err(aut(18));
        }
        let next = if !file.exists() {
            KeystoreStatus::FileUnset
        } else if file.is_unlocked() {
            KeystoreStatus::FileUnlocked
        } else {
            KeystoreStatus::FileLocked
        };
        *self.store.0.write().unwrap() = Box::new(file);
        *self.status.lock().unwrap() = next;
        // OS の鍵保管の側で覚えた端末の番号と書きかけの端末の鍵は捨て、ファイルの側から作り直す（KS2）
        *self.device.lock().unwrap() = None;
        *self.pending_device.lock().unwrap() = None;
        Ok(next)
    }
    pub fn memory() -> Keystore {
        Keystore::with_store(Box::new(MemoryStore::default()), KeystoreStatus::Memory)
    }
    pub fn status(&self) -> KeystoreStatus {
        *self.status.lock().unwrap()
    }
    /// 合言葉のファイルの解除（B-090）。ファイルが無ければ AUT-002、合言葉が違えば AUT-004。
    pub fn unlock(&self, passphrase: &str) -> Result<(), Event> {
        self.store.unlock(passphrase)?;
        self.mark_unlocked();
        // 秘密鍵で端末の番号と公開鍵のファイルを合わせる（段1設計 決め35 (d)）。解除はできているので、誤りは記録に残すだけ
        if let Err(e) = self.device_key() {
            tracing::warn!(error_number = %e.number_text(), "could not read the device key after unlocking");
        }
        Ok(())
    }
    /// 合言葉のファイルを新しく始める（B-090。段1設計 決め17）。合言葉の強さは呼ぶ側が先に確かめる。
    pub fn create(&self, passphrase: &str) -> Result<(), Event> {
        let was_unset = self.status() == KeystoreStatus::FileUnset;
        self.store.create(passphrase)?;
        self.mark_unlocked();
        // 合言葉の前に記憶に作った端末の鍵を鍵のファイルへ書く（決め36）。書けなければ記憶の鍵を残し、次の `create` で書く。
        // 記憶の鍵が無ければ何もしない（端末の鍵は要る時に作る。最初の鍵の書き込みまでファイルを作らない。決め17、段2設計 項5）
        let reconcile = if was_unset {
            let mut pending = self.pending_device.lock().unwrap();
            match pending.as_ref() {
                Some(seed) => {
                    if self.store.get(ITEM_DEVICE_KEY)?.is_none() {
                        self.store.set(ITEM_DEVICE_KEY, seed.as_ref())?;
                    }
                    *pending = None;
                    true
                }
                None => false,
            }
        } else {
            // 有るファイルへの `create` は解除と同じ
            true
        };
        if reconcile {
            if let Err(e) = self.device_key() {
                tracing::warn!(error_number = %e.number_text(), "could not read the device key after setting the passphrase");
            }
        }
        Ok(())
    }
    fn mark_unlocked(&self) {
        let mut s = self.status.lock().unwrap();
        if matches!(*s, KeystoreStatus::FileLocked | KeystoreStatus::FileUnset) {
            *s = KeystoreStatus::FileUnlocked;
        }
    }
    pub(crate) fn attach_certs(&self, certs: Arc<RwLock<CertState>>) {
        *self.certs.lock().unwrap() = Some(certs);
    }

    pub(crate) fn store(&self) -> &dyn SecretStore {
        &self.store
    }

    /// 署名用の鍵を読んで `f` に渡し、使い終えたら消す。取る順は一括の保持 → 作り直しの固定 → 鍵保管
    /// （連なりは呼ぶ側の写し。段2設計の内側6）。
    pub fn with_signing_key<T>(
        &self,
        f: impl FnOnce(&[u8]) -> Result<T, Event>,
    ) -> Result<T, Event> {
        let held = self.batch.lock().unwrap().as_ref().map(|h| h.key.clone());
        let held = held.or_else(|| self.pin.lock().unwrap().as_ref().map(|p| p.key.clone()));
        if let Some(k) = held {
            return f(&k);
        }
        let k = self.store.get(ITEM_SIGNING_KEY)?.ok_or_else(|| aut(2))?;
        f(&k)
    }
    /// 連鎖の行の署名の鍵と連なり（`IdentitySigner`）。取る順は固定 → 一括（連なりの写しが無ければ None）。
    pub(crate) fn held_for_record(&self) -> Option<HeldPair> {
        if let Some(p) = self.pin.lock().unwrap().as_ref() {
            return Some((p.key.clone(), Some(p.x5c.clone())));
        }
        self.batch
            .lock()
            .unwrap()
            .as_ref()
            .map(|h| (h.key.clone(), h.x5c.clone()))
    }
    /// 固定を置く。戻りの見張りが落ちる時に外す（作り直しの途中で抜けても固定を残さない）。
    pub(crate) fn pin(&self, key: Zeroizing<Vec<u8>>, x5c: Vec<CertDer>) -> PinGuard<'_> {
        *self.pin.lock().unwrap() = Some(Pinned { key, x5c });
        PinGuard(self)
    }
    fn unpin(&self) {
        *self.pin.lock().unwrap() = None;
    }
    pub(crate) fn with_root_key<T>(
        &self,
        f: impl FnOnce(&[u8]) -> Result<T, Event>,
    ) -> Result<T, Event> {
        let k = self.store.get(ITEM_ROOT_KEY)?.ok_or_else(|| aut(2))?;
        f(&k)
    }
    /// 一括の始め（第2章 7.6）。保持が無ければ今の鍵と連なりを写して数1、有れば数を足すだけ。
    pub fn begin_batch(&self) -> Result<(), Event> {
        if let Some(h) = self.batch.lock().unwrap().as_mut() {
            h.count += 1;
            return Ok(());
        }
        // 鍵保管と証明書は一括の錠の外で読む（`IdentitySigner::sign` は証明書の錠を持たずに一括の錠を取る）
        let key = self.store.get(ITEM_SIGNING_KEY)?.ok_or_else(|| aut(2))?;
        let certs = self.certs.lock().unwrap().clone();
        let x5c = certs.and_then(|c| {
            let c = c.read().unwrap();
            (!c.signing_cert.is_empty() && !c.root_cert.is_empty())
                .then(|| vec![c.signing_cert.clone(), c.root_cert.clone()])
        });
        let mut b = self.batch.lock().unwrap();
        match b.as_mut() {
            Some(h) => h.count += 1,
            None => *b = Some(Held { key, x5c, count: 1 }),
        }
        Ok(())
    }
    /// 一括の終わり。数を引き、0 で保持を消す。保持が無い時は何もしない。
    pub fn end_batch(&self) {
        let mut b = self.batch.lock().unwrap();
        if let Some(h) = b.as_mut() {
            h.count = h.count.saturating_sub(1);
            if h.count == 0 {
                *b = None;
            }
        }
    }

    pub(crate) fn set_root_key(&self, pkcs8: &[u8]) -> Result<(), Event> {
        self.store.set(ITEM_ROOT_KEY, pkcs8)
    }
    pub(crate) fn set_signing_key(&self, pkcs8: &[u8]) -> Result<(), Event> {
        self.store.set(ITEM_SIGNING_KEY, pkcs8)
    }
    pub fn has_keys(&self) -> Result<bool, Event> {
        Ok(self.store.get(ITEM_ROOT_KEY)?.is_some() && self.store.get(ITEM_SIGNING_KEY)?.is_some())
    }
    /// 個人のルートの鍵か署名用の鍵のどちらかがある（`create` の前の物。段2設計の内側4）。
    pub(crate) fn has_any_key(&self) -> Result<bool, Event> {
        Ok(self.store.get(ITEM_ROOT_KEY)?.is_some() || self.store.get(ITEM_SIGNING_KEY)?.is_some())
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

    /// 端末の鍵（Ed25519）。無ければ作る。控えに含めず同期しない（第2章 7.1）。合言葉が決まる前（`FileUnset`）は
    /// 記憶にだけ作って持つ（段1設計 決め36）。鍵保管から読めた時は端末の番号と公開鍵のファイルを合わせる（決め35 (d)）。
    pub fn device_key(&self) -> Result<ed25519_dalek::SigningKey, Event> {
        {
            // 錠を先に取ってから状態を見る（`create` が記憶の鍵を書く間に別の鍵を作らない。段2設計 DK1）
            let mut pending = self.pending_device.lock().unwrap();
            if self.status() == KeystoreStatus::FileUnset {
                if pending.is_none() {
                    let mut seed = Zeroizing::new([0u8; 32]);
                    getrandom::fill(seed.as_mut()).map_err(|_| aut(1))?;
                    *pending = Some(seed);
                }
                let seed = pending.as_ref().expect("set above");
                return Ok(ed25519_dalek::SigningKey::from_bytes(seed));
            }
        }
        let key = if let Some(seed) = self.store.get(ITEM_DEVICE_KEY)? {
            let bytes: [u8; 32] = seed.as_slice().try_into().map_err(|_| aut(2))?;
            ed25519_dalek::SigningKey::from_bytes(&bytes)
        } else {
            let mut seed = Zeroizing::new([0u8; 32]);
            getrandom::fill(seed.as_mut()).map_err(|_| aut(1))?;
            self.store.set(ITEM_DEVICE_KEY, seed.as_ref())?;
            ed25519_dalek::SigningKey::from_bytes(&seed)
        };
        self.note_device(&key);
        Ok(key)
    }
    /// 端末の番号（段1設計 決め35）：この起動で取れた値、鍵保管の秘密鍵、公開鍵のファイルの順に見る。どれも無ければ
    /// 鍵保管の誤り（解除の前は AUT-004）。
    pub fn device_id(&self) -> Result<DeviceId, Event> {
        if let Some(id) = *self.device.lock().unwrap() {
            return Ok(id);
        }
        let id = match self.device_key() {
            Ok(k) => DeviceId::from_pubkey(&k.verifying_key().to_bytes()),
            Err(e) => self.read_device_file().ok_or(e)?,
        };
        *self.device.lock().unwrap() = Some(id);
        Ok(id)
    }
    /// 鍵保管から読めた端末の鍵で、記憶の番号と公開鍵のファイルを合わせる（決め35 (b)(d)。値は記録に書かない）。
    fn note_device(&self, key: &ed25519_dalek::SigningKey) {
        let pk = key.verifying_key().to_bytes();
        let id = DeviceId::from_pubkey(&pk);
        {
            let mut cur = self.device.lock().unwrap();
            if cur.is_some_and(|c| c != id) {
                tracing::warn!(
                    "device number differed from the keystore's device key; matched the keystore"
                );
            }
            *cur = Some(id);
        }
        let Some(path) = &self.device_file else {
            return;
        };
        if std::fs::read(path).ok().as_deref() == Some(pk.as_slice()) {
            return;
        }
        let written = path
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|_| core_common::atomic::replace_file(path, &pk));
        if written.is_err() {
            tracing::warn!("could not write the device public key file");
        }
    }
    /// 公開鍵のファイル（32バイトで、曲線の上の点の物だけ。決め35 (c)）。
    fn read_device_file(&self) -> Option<DeviceId> {
        let bytes = std::fs::read(self.device_file.as_ref()?).ok()?;
        let pk: [u8; 32] = bytes.as_slice().try_into().ok()?;
        ed25519_dalek::VerifyingKey::from_bytes(&pk).ok()?;
        Some(DeviceId::from_pubkey(&pk))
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
        *self.batch.lock().unwrap() = None;
        self.unpin();
        for n in self.store.names()? {
            self.store.delete(&n)?;
        }
        // 端末の番号と公開鍵のファイルも消す（段1設計 決め35 (e)）
        *self.device.lock().unwrap() = None;
        *self.pending_device.lock().unwrap() = None;
        if let Some(p) = &self.device_file {
            if let Err(e) = std::fs::remove_file(p) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!("could not remove the device public key file");
                }
            }
        }
        Ok(())
    }
}
