// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-080・B-082〜B-085・B-087・B-089：署名の情報（第2章 2〜4、6、7）。

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use core_common::error::Event;
use core_common::hash::hex;
use core_common::ids::NoticeCode;
use core_store::chain::{Chain, ClockSource};
use core_store::jws::CertDer;
use core_store::jws::{root_fingerprint, same_root};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::transition::{open, transition_path, Transition, TransitionReason};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};
use zeroize::Zeroizing;

use crate::certs::{self, CertBuilder, Keys};
use crate::keystore::Keystore;
use crate::signer::{CertState, IdentitySigner};
use crate::validator::{Account, Normalized, Role};
use crate::{aut, sto, ITEM_ROOT_KEY, ITEM_SIGNING_KEY};

pub(crate) const SCHEMA_PROFILE: &str = "nrsd.identity_profile/1";
pub(crate) const SCHEMA_EPOCH: &str = "nrsd.epoch/1";
pub(crate) const SCHEMA_HISTORY: &str = "nrsd.history/1";
pub(crate) const SCHEMA_PAST_ROOT: &str = "nrsd.past_root/1";
/// 作り直しの宣言の本文（第2章 3.6、第1章 8.3。段1設計 決め19）。確かめと同じ名を core-store の B-033 から使う（決め22）。
pub(crate) const SCHEMA_ROOT_TRANSITION: &str = core_store::transition::SCHEMA;

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Profile {
    schema: String,
    handle: String,
    role: Role,
    accounts: Vec<Account>,
    /// 今の署名用の証明書の通し番号（16進）。
    signing_serial: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Epoch {
    pub schema: String,
    /// 初めて時刻証明を得た日（`YYYY-MM-DD`）。無ければ作った日を使う。
    pub first_timestamp_date: Option<String>,
    pub root_created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Identity {
    pub signing_cert: CertDer,
    pub root_cert: CertDer,
    pub notice_code: NoticeCode,
    pub handle: String,
    pub role: Role,
    pub accounts: Vec<Account>,
    pub signing_serial: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RotateReason {
    TwentyYears,
    LostWithoutBackup,
    SuspectedLeak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpiryStatus {
    Ok,
    /// 19年：1年の内に作り直す案内（AUT-011）。
    Warn19,
    /// 20年：署名を止める（AUT-010）。
    Stop20,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PastRoot {
    pub schema: String,
    /// DER の base64。
    pub cert: String,
    pub notice_code: String,
    pub period_start: String,
    pub period_end: String,
    pub reason: RotateReason,
    pub suspected_leak: bool,
    /// 作品データにも控えにも無い出力から取り出したもの（第2章 3.6）。
    pub unverifiable: bool,
}

/// 自分の別の端末から受けた身元（段1設計 決め21。core-sync の決め15・16、core-backup の決め44）。線上と控えで同じ形。
/// 鍵は落ちる時に消し、`Debug` に出さない。
#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ReceivedIdentity {
    pub root_pkcs8: Vec<u8>,
    pub signing_pkcs8: Vec<u8>,
    pub root_cert: CertDer,
    pub signing_cert: CertDer,
    /// `identity/profile.json`（`nrsd.identity_profile/1`）。
    pub profile: serde_json::Value,
    /// `identity/epoch.json`（`nrsd.epoch/1`）。
    pub epoch: Option<serde_json::Value>,
    pub past_roots: Vec<PastRoot>,
    /// 送る側の作り直しの宣言（`root_transitions()`）。
    pub transitions: Vec<serde_json::Value>,
}

impl Drop for ReceivedIdentity {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.root_pkcs8.zeroize();
        self.signing_pkcs8.zeroize();
    }
}

impl std::fmt::Debug for ReceivedIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReceivedIdentity")
            .field("root_cert", &self.root_cert.len())
            .field("signing_cert", &self.signing_cert.len())
            .field("past_roots", &self.past_roots.len())
            .field("transitions", &self.transitions.len())
            .finish_non_exhaustive()
    }
}

/// 自分の署名用の証明書の期間（段1設計 決め27。G-13 の示し方）。`to` が無いのは今の物か替えた行が無い物。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SerialPeriod {
    pub from: String,
    pub to: Option<String>,
    pub current: bool,
}

/// 受けた身元の判定（段1設計 決め21）。`Newer` は `compare` だけ、`Adopted` は `adopt` が入れた時。
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AdoptOutcome {
    Newer { root_changed: bool },
    Adopted { root_changed: bool },
    Same,
    MineNewer,
    Diverged,
}

fn rotate_reason_of(r: TransitionReason) -> RotateReason {
    match r {
        TransitionReason::TwentyYears => RotateReason::TwentyYears,
        TransitionReason::LostWithoutBackup => RotateReason::LostWithoutBackup,
        TransitionReason::SuspectedLeak => RotateReason::SuspectedLeak,
    }
}

/// 変更の履歴の1行（第2章 6）。
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Change {
    pub at: String,
    pub field: String,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
    pub before: serde_json::Value,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
    pub after: serde_json::Value,
    pub cert_serial: String,
}

fn b64(b: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(b)
}
fn unb64(s: &str) -> Result<Vec<u8>, Event> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD
        .decode(s)
        .map_err(|_| aut(2))
}
/// 書き口の名と版（`nrsd.x/1`）から、読み口の引数の名（`nrsd.x`）。
fn bare(schema_id: &str) -> &str {
    schema_id.split('/').next().unwrap_or(schema_id)
}
fn remove_quiet(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            tracing::warn!(path = %path.display(), error = %e, "cannot remove");
        }
    }
}

pub struct IdentityStore {
    paths: Paths,
    keystore: Arc<Keystore>,
    certs: Arc<RwLock<CertState>>,
    chain: Chain,
    signer: Arc<IdentitySigner>,
    schema: Arc<Schema>,
    clock: fn() -> OffsetDateTime,
    /// 試験で倉の時計だけを進めた秒（本番は常に0。段1設計 決め50。工程の時計は並んだ試験に漏れるので使わない）。
    skew_for_test: std::sync::atomic::AtomicI64,
    /// 身元を書く口を1つずつにする錠（段1設計 決め24。並んだ時刻証明が2度延ばさない）。
    write: std::sync::Mutex<()>,
}

impl IdentityStore {
    /// `identity/` を読む。無ければ空（`current` は None）。
    pub fn open(
        paths: Paths,
        keystore: Arc<Keystore>,
        schema: Arc<Schema>,
        clock_source: ClockSource,
    ) -> Result<IdentityStore, Event> {
        let certs = Arc::new(RwLock::new(CertState::default()));
        keystore.attach_certs(certs.clone());
        let signer = Arc::new(IdentitySigner::new(keystore.clone(), certs.clone()));
        let chain = Chain::with_clock(paths.clone(), signer.clone(), schema.clone(), clock_source);
        let st = IdentityStore {
            paths,
            keystore,
            certs,
            chain,
            signer,
            schema,
            clock: OffsetDateTime::now_utc,
            skew_for_test: std::sync::atomic::AtomicI64::new(0),
            write: std::sync::Mutex::new(()),
        };
        st.load_certs()?;
        Ok(st)
    }
    /// 書く口の錠（毒されていても中の値は無いので取り直す）。
    fn write_lock(&self) -> std::sync::MutexGuard<'_, ()> {
        self.write.lock().unwrap_or_else(|e| e.into_inner())
    }
    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, f: fn() -> OffsetDateTime) {
        self.clock = f;
    }
    /// 倉の時計だけを進める（累積。L1 の19年・20年の試験。段1設計 決め50）。殻（feature なし）からは呼べない。
    #[cfg(any(test, feature = "test-support"))]
    pub fn advance_clock_for_test(&self, by: time::Duration) {
        self.skew_for_test
            .fetch_add(by.whole_seconds(), std::sync::atomic::Ordering::Relaxed);
    }
    fn now(&self) -> OffsetDateTime {
        (self.clock)()
            + time::Duration::seconds(
                self.skew_for_test
                    .load(std::sync::atomic::Ordering::Relaxed),
            )
    }
    pub fn signer(&self) -> Arc<IdentitySigner> {
        self.signer.clone()
    }
    pub fn chain(&self) -> &Chain {
        &self.chain
    }
    pub(crate) fn dir(&self) -> PathBuf {
        self.paths.data_dir().join("identity")
    }
    /// 控えの取り込みの後に証明書を読み直す（core-backup。第8章 5.3 の6）。
    pub fn reload(&self) -> Result<(), Event> {
        self.load_certs()
    }

    fn load_certs(&self) -> Result<(), Event> {
        let d = self.dir();
        let root = std::fs::read(d.join("root.der")).unwrap_or_default();
        let signing = std::fs::read(d.join("signing.der")).unwrap_or_default();
        let past: Vec<CertDer> = self
            .past_roots()
            .into_iter()
            .filter(|p| !p.unverifiable)
            .filter_map(|p| unb64(&p.cert).ok())
            .collect();
        *self.certs.write().unwrap() = CertState {
            signing_cert: signing,
            root_cert: root,
            past_roots: past,
        };
        Ok(())
    }

    /// 記録の読み口（段1設計 決め13。core-store の B-024）。無い・読めない（core-store が `.bad` に退けて STO-002）・
    /// 読めない入出力は None。自分より新しい版は型に読めた時だけ使う。
    pub(crate) fn read_rec<T: DeserializeOwned>(&self, path: &Path, schema_id: &str) -> Option<T> {
        match self.schema.read_record(path, bare(schema_id)) {
            Ok(Some(r)) => match serde_json::from_value(r.value) {
                Ok(v) => Some(v),
                Err(e) => {
                    tracing::warn!(path = %path.display(), newer = r.newer, error = %e, "cannot read the record into its type");
                    None
                }
            },
            Ok(None) => None,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = ?e, "cannot read the record");
                None
            }
        }
    }
    /// 記録の書き口（段1設計 決め13）。読み取り専用は STO-013、形が合わない・置く先が新しい版は STO-002・005、
    /// 書けなければ STO-006（core-store の `write_record`）。
    pub(crate) fn write_rec<T: Serialize>(
        &self,
        path: &Path,
        schema_id: &str,
        value: &T,
    ) -> Result<(), Event> {
        let v = serde_json::to_value(value).map_err(|_| sto(2))?;
        self.schema.write_record(path, schema_id, &v)
    }
    /// 書く前の確かめ（段1設計 決め16。第9章 4.4 の読み取り専用）。
    fn ensure_writable(&self) -> Result<(), Event> {
        if self.schema.writable() {
            Ok(())
        } else {
            Err(sto(13))
        }
    }
    /// 証明書の DER（記録でない。B-017）。読み取り専用は STO-013、書けなければ STO-006（段2設計 V1）。
    /// 空のバイト列は「無かった」として消す（戻しの時）。
    fn write_der(&self, name: &str, bytes: &[u8]) -> Result<(), Event> {
        self.ensure_writable()?;
        let d = self.dir();
        if bytes.is_empty() {
            remove_quiet(&d.join(name));
            return Ok(());
        }
        std::fs::create_dir_all(&d).map_err(|_| sto(6))?;
        core_common::atomic::replace_file(&d.join(name), bytes).map_err(|_| sto(6))
    }
    fn profile(&self) -> Option<Profile> {
        self.read_rec(&self.dir().join("profile.json"), SCHEMA_PROFILE)
    }
    fn save_profile(&self, p: &Profile) -> Result<(), Event> {
        self.write_rec(&self.dir().join("profile.json"), SCHEMA_PROFILE, p)
    }
    fn epoch(&self) -> Option<Epoch> {
        self.read_rec(&self.dir().join("epoch.json"), SCHEMA_EPOCH)
    }
    fn save_epoch(&self, e: &Epoch) -> Result<(), Event> {
        self.write_rec(&self.dir().join("epoch.json"), SCHEMA_EPOCH, e)
    }
    fn history_stream(&self) -> Result<String, Event> {
        Ok(format!(
            "identity/history/{}",
            self.keystore.device_id()?.display()
        ))
    }
    fn append_history(
        &self,
        field: &str,
        before: serde_json::Value,
        after: serde_json::Value,
        cert_serial: &str,
    ) -> Result<(), Event> {
        let row = json!({
            "schema": SCHEMA_HISTORY,
            "at": self.now().replace_nanosecond(0).unwrap().format(&Rfc3339).unwrap(),
            "field": field,
            "before": before,
            "after": after,
            "cert_serial": cert_serial,
        });
        self.chain.append(&self.history_stream()?, row).map(|_| ())
    }

    /// 途中の失敗の戻し（段2設計の内側5）。戻しにも失敗した時は記録し、元の誤りは呼ぶ側が返す。
    fn restore(&self, ders: &[(&str, &[u8])], profile: &Profile, epoch: Option<&Option<Epoch>>) {
        for (name, bytes) in ders {
            if let Err(e) = self.write_der(name, bytes) {
                tracing::error!(file = name, error = ?e, "cannot restore the certificates while undoing a failed step");
            }
        }
        if let Err(e) = self.save_profile(profile) {
            tracing::error!(error = ?e, "cannot restore the profile while undoing a failed step");
        }
        match epoch {
            Some(Some(ep)) => {
                if let Err(e) = self.save_epoch(ep) {
                    tracing::error!(error = ?e, "cannot restore the epoch while undoing a failed step");
                }
            }
            Some(None) => remove_quiet(&self.dir().join("epoch.json")),
            None => {}
        }
    }

    /// 今の署名の情報。無ければ None（初回の前）。
    pub fn current(&self) -> Option<Identity> {
        let p = self.profile()?;
        let c = self.certs.read().unwrap();
        if c.root_cert.is_empty() {
            return None;
        }
        let spki = core_store::jws::spki_der_of(&c.root_cert).ok()?;
        Some(Identity {
            signing_cert: c.signing_cert.clone(),
            root_cert: c.root_cert.clone(),
            notice_code: NoticeCode::from_spki_der(&spki),
            handle: p.handle,
            role: p.role,
            accounts: p.accounts,
            signing_serial: p.signing_serial,
        })
    }

    fn account_urls(accounts: &[Account]) -> Vec<String> {
        accounts.iter().map(|a| a.url.canonical.clone()).collect()
    }

    /// 前の物（段2設計の内側4）：プロフィール・個人のルートと署名用の証明書・鍵保管の2つの鍵のどれかが残っている。
    fn has_remnants(&self) -> Result<bool, Event> {
        let d = self.dir();
        if ["profile.json", "root.der", "signing.der"]
            .iter()
            .any(|f| d.join(f).exists())
        {
            return Ok(true);
        }
        self.keystore.has_any_key()
    }

    /// 初回：個人のルート・署名用の証明書・端末の鍵を作る（第2章 2.1 の段2、7.1）。前の物が残っていれば作らない
    /// （AUT-012。今の鍵を上書きしない）。途中で失敗したら、この呼び出しが書いた物を消して元の誤りを返す。
    pub fn create(&self, n: &Normalized) -> Result<Identity, Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        if self.has_remnants()? {
            return Err(aut(12));
        }
        let root_keys = Keys::generate();
        let signing_keys = Keys::generate();
        let now = self.now();
        let root = CertBuilder::root(&root_keys, &n.handle, certs::provisional_not_after(now))?;
        let signing = CertBuilder::signing(
            &root_keys,
            &root,
            &signing_keys,
            &n.handle,
            &Self::account_urls(&n.accounts),
        )?;
        let serial = hex(&certs::inspect(&signing)?.serial);
        self.keystore.device_key()?;
        let mut wrote: Vec<&'static str> = Vec::new();
        let r = (|| -> Result<(), Event> {
            self.keystore.set_root_key(&root_keys.pkcs8)?;
            wrote.push(ITEM_ROOT_KEY);
            self.keystore.set_signing_key(&signing_keys.pkcs8)?;
            wrote.push(ITEM_SIGNING_KEY);
            for (name, bytes) in [("root.der", &root), ("signing.der", &signing)] {
                self.write_der(name, bytes)?;
                wrote.push(name);
            }
            self.save_profile(&Profile {
                schema: SCHEMA_PROFILE.to_string(),
                handle: n.handle.clone(),
                role: n.role,
                accounts: n.accounts.clone(),
                signing_serial: serial,
            })?;
            wrote.push("profile.json");
            self.save_epoch(&Epoch {
                schema: SCHEMA_EPOCH.to_string(),
                first_timestamp_date: None,
                root_created_at: now.format(&Rfc3339).unwrap(),
            })
        })();
        if let Err(e) = r {
            for w in wrote {
                let undone = if w == ITEM_ROOT_KEY || w == ITEM_SIGNING_KEY {
                    self.keystore.store().delete(w)
                } else {
                    remove_quiet(&self.dir().join(w));
                    Ok(())
                };
                if let Err(err) = undone {
                    tracing::error!(item = w, error = ?err, "cannot remove a half-made key");
                }
            }
            return Err(e);
        }
        self.draft_clear();
        self.load_certs()?;
        self.current().ok_or_else(|| sto(2))
    }

    /// 署名用の証明書だけ作り直す（鍵は同じ、通し番号は新しく）。
    fn reissue_signing(&self, handle: &str, accounts: &[Account]) -> Result<CertDer, Event> {
        let root = self.certs.read().unwrap().root_cert.clone();
        let signing = self.keystore.with_root_key(|rk| {
            self.keystore.with_signing_key(|sk| {
                CertBuilder::signing(
                    &Keys { pkcs8: rk.to_vec() },
                    &root,
                    &Keys { pkcs8: sk.to_vec() },
                    handle,
                    &Self::account_urls(accounts),
                )
            })
        })?;
        Ok(signing)
    }

    /// ハンドルネーム・役割・告知先の変更（第2章 3.4、6）。証明書とプロフィールを先に書き、変えた欄ごとの行と `cert` の行を
    /// 最後に積む（行は前の証明書で署名。段2設計の内側5）。
    pub fn update_profile(&self, n: &Normalized) -> Result<Identity, Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        let old = self.profile().ok_or_else(|| aut(2))?;
        let old_signing = self.certs.read().unwrap().signing_cert.clone();
        let signing = self.reissue_signing(&n.handle, &n.accounts)?;
        let new_serial = hex(&certs::inspect(&signing)?.serial);
        let r = (|| -> Result<(), Event> {
            self.write_der("signing.der", &signing)?;
            self.save_profile(&Profile {
                schema: SCHEMA_PROFILE.to_string(),
                handle: n.handle.clone(),
                role: n.role,
                accounts: n.accounts.clone(),
                signing_serial: new_serial.clone(),
            })?;
            if old.handle != n.handle {
                self.append_history(
                    "handle",
                    json!(old.handle),
                    json!(n.handle),
                    &old.signing_serial,
                )?;
            }
            if old.role != n.role {
                self.append_history("role", json!(old.role), json!(n.role), &old.signing_serial)?;
            }
            let (oa, na) = (
                Self::account_urls(&old.accounts),
                Self::account_urls(&n.accounts),
            );
            if oa != na {
                self.append_history("accounts", json!(oa), json!(na), &old.signing_serial)?;
            }
            self.append_history(
                "cert",
                json!(old.signing_serial),
                json!(new_serial),
                &old.signing_serial,
            )
        })();
        if let Err(e) = r {
            self.restore(&[("signing.der", old_signing.as_slice())], &old, None);
            return Err(e);
        }
        self.load_certs()?;
        self.current().ok_or_else(|| aut(2))
    }

    /// 変更の履歴（この端末の分）。
    pub fn history(&self) -> Result<Vec<Change>, Event> {
        let rows = self.chain.read(&self.history_stream()?)?.rows;
        Ok(rows
            .into_iter()
            .filter_map(|r| serde_json::from_value(r.body).ok())
            .collect())
    }

    pub fn past_roots(&self) -> Vec<PastRoot> {
        let dir = self.dir().join("past_roots");
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut v: Vec<PastRoot> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "json"))
            .filter_map(|p| self.read_rec(&p, SCHEMA_PAST_ROOT))
            .collect();
        v.sort_by(|a, b| a.period_start.cmp(&b.period_start));
        v
    }
    /// 過去のルートの置き場：`past_roots/<SKI の16進>.json`。SKI の拡張が無い証明書は RFC 5280 の方法1で計算する
    /// （段2設計 V6）。
    fn past_root_path(&self, p: &PastRoot) -> Result<PathBuf, Event> {
        let ski = certs::ski_of(&unb64(&p.cert)?)?;
        Ok(self
            .dir()
            .join("past_roots")
            .join(format!("{}.json", hex(&ski))))
    }
    pub fn add_past_root(&self, p: &PastRoot) -> Result<(), Event> {
        let _w = self.write_lock();
        let path = self.past_root_path(p)?;
        self.write_rec(&path, SCHEMA_PAST_ROOT, p)?;
        self.load_certs()
    }
    /// 今か過去の自分のルートか（期間つき）。
    /// 個人のルートは公開鍵で見る（同じ鍵で延ばした証明書も同じルート。第2章 3.1、段1設計 決め23）。今のルートなら
    /// 期間は空。
    pub fn is_own_root(&self, cert: &[u8]) -> Option<(String, String)> {
        let c = self.certs.read().unwrap();
        if !c.root_cert.is_empty() && same_root(&c.root_cert, cert) {
            return Some((String::new(), String::new()));
        }
        drop(c);
        self.past_roots()
            .into_iter()
            .filter(|p| !p.unverifiable)
            .find(|p| unb64(&p.cert).map(|d| same_root(&d, cert)).unwrap_or(false))
            .map(|p| (p.period_start, p.period_end))
    }

    /// 自分の署名用の証明書の通し番号の期間（第2章 3.6 の「あなたの以前の署名用の証明書（期間…）」。段1設計 決め27）。
    /// `root_cert` はその証明書を発行した個人のルート（画像の連なりの最後）。番号が今の物でも履歴にも無ければ `None`。
    pub fn serial_period(&self, serial: &str, root_cert: &[u8]) -> Option<SerialPeriod> {
        let current = self
            .current()
            .and_then(|me| certs::inspect(&me.signing_cert).ok())
            .is_some_and(|i| hex(&i.serial) == serial);
        let rows = self.history_rows();
        let field =
            |b: &serde_json::Value| b.get("field").and_then(|f| f.as_str()).map(str::to_string);
        let at = |b: &serde_json::Value| b.get("at").and_then(|v| v.as_str()).map(str::to_string);
        let s = |v: Option<&serde_json::Value>| v.and_then(|x| x.as_str()).map(str::to_string);
        let made = rows.iter().find(|b| {
            matches!(field(b).as_deref(), Some("cert" | "epoch"))
                && s(b.get("after")).as_deref() == Some(serial)
        });
        let ended = rows.iter().find(|b| match field(b).as_deref() {
            Some("cert" | "epoch") => s(b.get("before")).as_deref() == Some(serial),
            Some("root") => s(b.get("cert_serial")).as_deref() == Some(serial),
            _ => false,
        });
        if !current && made.is_none() && ended.is_none() {
            return None;
        }
        // 作った時：その番号を作った行、無ければ発行したルートを作った作り直しの行、無ければそのルートの起点
        let from = made.and_then(at).or_else(|| {
            rows.iter()
                .filter(|b| field(b).as_deref() == Some("root"))
                .find(|b| {
                    s(b.get("after").and_then(|a| a.get("cert")))
                        .and_then(|c| unb64(&c).ok())
                        .is_some_and(|d| same_root(&d, root_cert))
                })
                .and_then(at)
        });
        let from = from.or_else(|| match self.is_own_root(root_cert) {
            Some((start, _)) if !start.is_empty() => Some(start),
            Some(_) => Some(self.root_created_at(self.epoch().as_ref())),
            None => None,
        })?;
        Some(SerialPeriod {
            from,
            to: if current { None } else { ended.and_then(at) },
            current,
        })
    }
    /// 今と過去の告知コード（漏れの疑いの印つき）。
    pub(crate) fn own_notice_codes(&self) -> Vec<(NoticeCode, bool)> {
        let mut v = Vec::new();
        if let Some(id) = self.current() {
            v.push((id.notice_code, false));
        }
        for p in self.past_roots().into_iter().filter(|p| !p.unverifiable) {
            if let Ok(nc) = NoticeCode::parse(&p.notice_code) {
                v.push((nc, p.suspected_leak));
            }
        }
        v
    }

    /// 個人のルートの作り直し（第2章 3.6、7.2）。過去のルート → 固定（切り替える前の鍵と連なり）→ 証明書・鍵・
    /// プロフィール・epoch → `root` の行（固定で署名）→ 読み直しの順（段2設計の内側5）。途中で失敗したら前に戻す。
    pub fn rotate_root(&self, reason: RotateReason) -> Result<Identity, Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        let old = self.current().ok_or_else(|| aut(2))?;
        let old_profile = self.profile().ok_or_else(|| aut(2))?;
        let old_epoch = self.epoch();
        let period_start = self.root_created_at(old_epoch.as_ref());
        let now = self.now();
        let root_keys = Keys::generate();
        let signing_keys = Keys::generate();
        let root = CertBuilder::root(&root_keys, &old.handle, certs::provisional_not_after(now))?;
        let signing = CertBuilder::signing(
            &root_keys,
            &root,
            &signing_keys,
            &old.handle,
            &Self::account_urls(&old.accounts),
        )?;
        let new_serial = hex(&certs::inspect(&signing)?.serial);
        // 切り替える前の鍵（戻しと固定。一括の保持でなく鍵保管の今の鍵）
        let old_root_key = self
            .keystore
            .get_secret(ITEM_ROOT_KEY)?
            .ok_or_else(|| aut(2))?;
        let old_signing_key = self
            .keystore
            .get_secret(ITEM_SIGNING_KEY)?
            .ok_or_else(|| aut(2))?;
        let past = PastRoot {
            schema: SCHEMA_PAST_ROOT.to_string(),
            cert: b64(&old.root_cert),
            notice_code: old.notice_code.display(),
            period_start,
            period_end: now.format(&Rfc3339).unwrap(),
            reason,
            suspected_leak: reason == RotateReason::SuspectedLeak,
            unverifiable: false,
        };
        let past_path = self.past_root_path(&past)?;
        let past_existed = past_path.exists();
        self.write_rec(&past_path, SCHEMA_PAST_ROOT, &past)?;
        // 固定は関数を抜ける時（読み直しの後）に外れる
        let _pinned = self.keystore.pin(
            Zeroizing::new(old_signing_key.to_vec()),
            vec![old.signing_cert.clone(), old.root_cert.clone()],
        );
        let at = now.format(&Rfc3339).unwrap();
        let r = (|| -> Result<(), Event> {
            // 宣言は固定した古い鍵で、切り替える前に署名する（失敗すれば何も変えずに戻る）
            let transition = self.sign_transition(&old.root_cert, &root, reason, &at)?;
            self.write_der("root.der", &root)?;
            self.write_der("signing.der", &signing)?;
            self.keystore.set_root_key(&root_keys.pkcs8)?;
            self.keystore.set_signing_key(&signing_keys.pkcs8)?;
            self.save_profile(&Profile {
                signing_serial: new_serial.clone(),
                ..old_profile.clone()
            })?;
            self.save_epoch(&Epoch {
                schema: SCHEMA_EPOCH.to_string(),
                first_timestamp_date: None,
                root_created_at: now.format(&Rfc3339).unwrap(),
            })?;
            // 「漏れの疑い」も行は積む。自動で伝えないのは core-sync の判断
            self.append_history(
                "root",
                json!(b64(&old.root_cert)),
                json!({"cert": b64(&root), "reason": reason, "at": at, "transition": transition}),
                &old_profile.signing_serial,
            )
        })();
        if let Err(e) = r {
            for (item, key) in [
                (ITEM_ROOT_KEY, &old_root_key),
                (ITEM_SIGNING_KEY, &old_signing_key),
            ] {
                if let Err(err) = self.keystore.store().set(item, key) {
                    tracing::error!(item, error = ?err, "cannot restore the key while undoing a failed step");
                }
            }
            self.restore(
                &[
                    ("root.der", old.root_cert.as_slice()),
                    ("signing.der", old.signing_cert.as_slice()),
                ],
                &old_profile,
                Some(&old_epoch),
            );
            if !past_existed {
                remove_quiet(&past_path);
            }
            let _ = self.load_certs();
            return Err(e);
        }
        self.load_certs()?;
        self.current().ok_or_else(|| aut(2))
    }

    /// 作り直しの宣言（第2章 3.6。段1設計 決め19）：本文の JCS に今の記録の署名者（固定した古い鍵と連なり）で
    /// 署名し、本文を `payload` に含めた flattened の JSON（第1章 8.3、RFC 7515 7.2.2）にする。
    fn sign_transition(
        &self,
        before: &[u8],
        after: &[u8],
        reason: RotateReason,
        at: &str,
    ) -> Result<serde_json::Value, Event> {
        use base64::Engine as _;
        let body = json!({
            "schema": SCHEMA_ROOT_TRANSITION,
            "before": b64(before),
            "after": b64(after),
            "reason": reason,
            "at": at,
        });
        self.chain
            .schema()
            .validate(SCHEMA_ROOT_TRANSITION, &body)?;
        let payload = core_store::jcs::canonicalize(&body).map_err(|_| sto(2))?;
        let jws = self.chain.signer().sign(&payload)?;
        Ok(json!({
            "payload": base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload),
            "protected": jws.protected,
            "signature": jws.signature,
        }))
    }

    /// 全端末の変更の履歴（`identity/history/<端末の番号>`）から作り直しの宣言を集める（第5章 2.4。段1設計
    /// 決め19）。署名の通る `root` の行の `after.transition` だけ。読めない stream は飛ばす。
    pub fn root_transitions(&self) -> Vec<serde_json::Value> {
        core_store::chain::all_streams(self.chain.paths().data_dir())
            .into_iter()
            .filter(|s| s.starts_with("identity/history/"))
            .filter_map(|s| self.chain.read(&s).ok())
            .flat_map(|r| r.rows)
            .filter(|row| row.body.get("field").and_then(|f| f.as_str()) == Some("root"))
            .filter_map(|row| {
                row.body
                    .get("after")
                    .and_then(|a| a.get("transition"))
                    .cloned()
            })
            .collect()
    }

    /// 作った日時（epoch.json、無ければ個人のルートから。段2設計の内側13）。
    fn root_created_at(&self, epoch: Option<&Epoch>) -> String {
        match epoch {
            Some(e) => e.root_created_at.clone(),
            None => self
                .derived_start()
                .and_then(|t| t.format(&Rfc3339).ok())
                .unwrap_or_default(),
        }
    }
    /// epoch.json が無い・読めない時の起点（段2設計の内側13）：個人のルートの notAfter の40年前（第2章 3.1 の作り方。
    /// 仮の期限なら作った日、延ばした後なら初めて時刻証明を得た日に戻る）。
    fn derived_start(&self) -> Option<OffsetDateTime> {
        let root = self.certs.read().unwrap().root_cert.clone();
        if root.is_empty() {
            return None;
        }
        let not_after = certs::inspect(&root).ok()?.not_after;
        Some(certs::add_years(not_after, -40))
    }

    /// 起点（初めて時刻証明を得た日、無ければ作った日。epoch.json が無ければ個人のルートから）。
    fn epoch_start(&self) -> Option<OffsetDateTime> {
        let Some(e) = self.epoch() else {
            return self.derived_start();
        };
        if let Some(d) = &e.first_timestamp_date {
            let date = Date::parse(d, &time::format_description::well_known::Iso8601::DATE).ok()?;
            return Some(date.midnight().assume_utc());
        }
        OffsetDateTime::parse(&e.root_created_at, &Rfc3339).ok()
    }

    /// 送る側：今の身元（段1設計 決め21。core-sync の `Identity`、core-backup は控えの `keys/`・`identity/` から作る）。
    pub fn export_received(&self) -> Result<ReceivedIdentity, Event> {
        let me = self.current().ok_or_else(|| aut(2))?;
        let root_pkcs8 = self
            .keystore
            .get_secret(ITEM_ROOT_KEY)?
            .ok_or_else(|| aut(2))?
            .to_vec();
        let signing_pkcs8 = self
            .keystore
            .get_secret(ITEM_SIGNING_KEY)?
            .ok_or_else(|| aut(2))?
            .to_vec();
        let profile =
            serde_json::to_value(self.profile().ok_or_else(|| aut(2))?).map_err(|_| sto(2))?;
        let epoch = match self.epoch() {
            Some(e) => Some(serde_json::to_value(e).map_err(|_| sto(2))?),
            None => None,
        };
        Ok(ReceivedIdentity {
            root_pkcs8,
            signing_pkcs8,
            root_cert: me.root_cert,
            signing_cert: me.signing_cert,
            profile,
            epoch,
            past_roots: self.past_roots(),
            transitions: self.root_transitions(),
        })
    }

    /// 受けた身元の確かめ (a)（段2設計の決め21 の節の1）：鍵と証明書の公開鍵が同じ、署名用の証明書がルートから
    /// 出た、記録の形が合い、プロフィールの通し番号が署名用の証明書と同じ。合わなければ AUT-013。
    fn check_received(&self, r: &ReceivedIdentity) -> Result<(), Event> {
        let matches = |pkcs8: &[u8], cert: &[u8]| -> bool {
            let Ok(raw) = (Keys {
                pkcs8: pkcs8.to_vec(),
            })
            .public_key_raw() else {
                return false;
            };
            certs::public_point_of(cert).is_ok_and(|p| p == raw)
        };
        if !matches(&r.root_pkcs8, &r.root_cert)
            || !matches(&r.signing_pkcs8, &r.signing_cert)
            || core_store::jws::cert_signed_by(&r.signing_cert, &r.root_cert).is_err()
        {
            return Err(aut(13));
        }
        self.schema
            .validate(SCHEMA_PROFILE, &r.profile)
            .map_err(|_| aut(13))?;
        if let Some(e) = &r.epoch {
            self.schema.validate(SCHEMA_EPOCH, e).map_err(|_| aut(13))?;
        }
        let p: Profile = serde_json::from_value(r.profile.clone()).map_err(|_| aut(13))?;
        let serial = hex(&certs::inspect(&r.signing_cert).map_err(|_| aut(13))?.serial);
        if p.signing_serial != serial {
            return Err(aut(13));
        }
        Ok(())
    }

    /// 全端末の変更の履歴の行（`identity/history/<端末の番号>`。使える行だけ）。
    fn history_rows(&self) -> Vec<serde_json::Value> {
        core_store::chain::all_streams(self.chain.paths().data_dir())
            .into_iter()
            .filter(|s| s.starts_with("identity/history/"))
            .filter_map(|s| self.chain.read(&s).ok())
            .flat_map(|r| r.rows)
            .map(|r| r.body)
            .collect()
    }

    /// 通し番号の木（段2設計 2026-12-10 の 6）：`cert`・`epoch` の行の「後の番号 → (前の番号, 延ばしか)」。後の番号は
    /// 128ビットの乱数で1度しか作られないので、親は1つ。
    fn serial_parents(&self) -> std::collections::HashMap<String, (String, bool)> {
        let mut m = std::collections::HashMap::new();
        for b in self.history_rows() {
            let epoch = match b.get("field").and_then(|f| f.as_str()) {
                Some("cert") => false,
                Some("epoch") => true,
                _ => continue,
            };
            if let (Some(before), Some(after)) = (
                b.get("before").and_then(|v| v.as_str()),
                b.get("after").and_then(|v| v.as_str()),
            ) {
                m.insert(after.to_string(), (before.to_string(), epoch));
            }
        }
        m
    }

    /// その番号から木の根までの番号の列（自分を含む）。輪は見た所で止める。
    fn lineage(
        parents: &std::collections::HashMap<String, (String, bool)>,
        s: &str,
    ) -> Vec<String> {
        let mut out = vec![s.to_string()];
        let mut seen = std::collections::HashSet::from([s.to_string()]);
        let mut cur = s.to_string();
        while let Some((p, _)) = parents.get(&cur) {
            if !seen.insert(p.clone()) {
                break;
            }
            out.push(p.clone());
            cur = p.clone();
        }
        out
    }

    /// 同じ鍵の時の比べ（決め25）：たどれれば前後、たどれなければ分かれ目から両方の行の種類で決める。
    fn compare_serials(&self, mine: &str, theirs: &str) -> AdoptOutcome {
        if mine == theirs {
            return AdoptOutcome::Same;
        }
        let parents = self.serial_parents();
        let my_line = Self::lineage(&parents, mine);
        let their_line = Self::lineage(&parents, theirs);
        if their_line.iter().any(|s| s == mine) {
            return AdoptOutcome::Newer {
                root_changed: false,
            };
        }
        if my_line.iter().any(|s| s == theirs) {
            return AdoptOutcome::MineNewer;
        }
        let Some(fork) = my_line.iter().find(|s| their_line.contains(s)) else {
            return AdoptOutcome::Diverged;
        };
        // 分かれ目から今までの行が延ばし（`epoch`）だけか
        let only_extended = |line: &[String]| {
            line.iter()
                .take_while(|s| *s != fork)
                .all(|s| parents.get(s).is_some_and(|(_, e)| *e))
        };
        match (only_extended(&my_line), only_extended(&their_line)) {
            // 両方が延ばしただけ：通し番号の文字列の小さい方を正（両方の端末が同じく選ぶ）
            (true, true) if theirs < mine => AdoptOutcome::Newer {
                root_changed: false,
            },
            (true, true) => AdoptOutcome::MineNewer,
            // 延ばしだけの側が、利用者の変更のある側を入れる
            (true, false) => AdoptOutcome::Newer {
                root_changed: false,
            },
            (false, true) => AdoptOutcome::MineNewer,
            (false, false) => AdoptOutcome::Diverged,
        }
    }

    /// 宣言の並び（受けた物と自分の物）。
    fn transition_pool(&self, received: &[serde_json::Value]) -> Vec<Transition> {
        received
            .iter()
            .chain(self.root_transitions().iter())
            .filter_map(|v| serde_json::from_value(v.clone()).ok())
            .collect()
    }

    /// 鍵を受ける前の判定（段1設計 決め21・23・25。core-sync の名乗り合い）：受けた身元が自分より新しいか。同じ鍵の
    /// ルートなら変更の履歴の通し番号の木で比べ、違う鍵なら作り直しの宣言でたどる（漏れの疑いを含む道は AUT-014）。
    pub fn compare(
        &self,
        root_cert: &[u8],
        signing_serial: &str,
        transitions: &[serde_json::Value],
    ) -> Result<AdoptOutcome, Event> {
        let me = self.current().ok_or_else(|| aut(2))?;
        let my_serial = hex(&certs::inspect(&me.signing_cert)?.serial);
        if same_root(root_cert, &me.root_cert) {
            return Ok(self.compare_serials(&my_serial, signing_serial));
        }
        let pool = self.transition_pool(transitions);
        let to: CertDer = root_cert.to_vec();
        if let Some(path) = transition_path(&root_fingerprint(&me.root_cert)?, &to, &pool) {
            let leak = path.iter().any(|t| {
                open(t)
                    .map(|(_, _, h)| h.reason == TransitionReason::SuspectedLeak)
                    .unwrap_or(true)
            });
            if leak {
                return Err(aut(14));
            }
            return Ok(AdoptOutcome::Newer { root_changed: true });
        }
        if self.is_own_root(root_cert).is_some() {
            return Ok(AdoptOutcome::MineNewer);
        }
        Ok(AdoptOutcome::Diverged)
    }

    /// 受けた身元を入れる（段1設計 決め21、段2設計の同じ節の5）。新しい時だけ入れ、ほかは判定をそのまま返す。
    /// 入れ替えの間は今の鍵と連なりを固定する（監査 DJ2）。途中で失敗したら前に戻す。
    pub fn adopt(&self, r: &ReceivedIdentity) -> Result<AdoptOutcome, Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        self.check_received(r)?;
        let serial = hex(&certs::inspect(&r.signing_cert)?.serial);
        let root_changed = match self.compare(&r.root_cert, &serial, &r.transitions)? {
            AdoptOutcome::Newer { root_changed } => root_changed,
            other => return Ok(other),
        };
        let old = self.current().ok_or_else(|| aut(2))?;
        let old_profile = self.profile().ok_or_else(|| aut(2))?;
        let old_epoch = self.epoch();
        let old_root_key = self
            .keystore
            .get_secret(ITEM_ROOT_KEY)?
            .ok_or_else(|| aut(2))?;
        let old_signing_key = self
            .keystore
            .get_secret(ITEM_SIGNING_KEY)?
            .ok_or_else(|| aut(2))?;
        let new_profile: Profile =
            serde_json::from_value(r.profile.clone()).map_err(|_| aut(13))?;
        let received_epoch: Option<Epoch> = match &r.epoch {
            Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| aut(13))?),
            None => None,
        };
        // 同じ鍵の時の起点（決め25）：初めて時刻証明を得た日は両方の早い方。受けた物が延ばす前（日が無い）で自分に
        // 日があれば、日の無い epoch を書いてから、入れた後にその日で延ばし直す（日だけ残すと延ばしが二度と起きない）。
        // 作り直し（鍵が変わる）は受けた物のまま（起点は新しいルートの物）。
        let mut extend_with: Option<Date> = None;
        let new_epoch: Option<Epoch> = if root_changed {
            received_epoch
        } else {
            let my_date = old_epoch
                .as_ref()
                .and_then(|e| e.first_timestamp_date.clone());
            let their_date = received_epoch
                .as_ref()
                .and_then(|e| e.first_timestamp_date.clone());
            let mut e = received_epoch.or_else(|| old_epoch.clone());
            match (my_date, their_date) {
                (Some(m), Some(t)) if m < t => {
                    if let Some(e) = e.as_mut() {
                        e.first_timestamp_date = Some(m);
                    }
                }
                (Some(m), None) => {
                    if let Some(e) = e.as_mut() {
                        e.first_timestamp_date = None;
                    }
                    extend_with = Some(
                        Date::parse(&m, &time::format_description::well_known::Iso8601::DATE)
                            .map_err(|_| sto(2))?,
                    );
                }
                _ => {}
            }
            e
        };
        // 前のルートを過去のルートに（作り直しの時。期間の終わりと理由は、今のルートから出る道の最初の宣言）
        let mut past: Vec<PastRoot> = Vec::new();
        if root_changed {
            let pool = self.transition_pool(&r.transitions);
            let to: CertDer = r.root_cert.clone();
            let path = transition_path(&root_fingerprint(&old.root_cert)?, &to, &pool)
                .ok_or_else(|| aut(13))?;
            let hop = path
                .first()
                .and_then(open)
                .map(|(_, _, h)| h)
                .ok_or_else(|| aut(13))?;
            past.push(PastRoot {
                schema: SCHEMA_PAST_ROOT.to_string(),
                cert: b64(&old.root_cert),
                notice_code: old.notice_code.display(),
                period_start: self.root_created_at(old_epoch.as_ref()),
                period_end: hop.at.clone(),
                reason: rotate_reason_of(hop.reason),
                suspected_leak: false,
                unverifiable: false,
            });
        }
        past.extend(r.past_roots.iter().cloned());
        let _pinned = self.keystore.pin(
            Zeroizing::new(old_signing_key.to_vec()),
            vec![old.signing_cert.clone(), old.root_cert.clone()],
        );
        let mut written: Vec<PathBuf> = Vec::new();
        let res = (|| -> Result<(), Event> {
            for p in &past {
                let path = self.past_root_path(p)?;
                if !path.exists() {
                    self.write_rec(&path, SCHEMA_PAST_ROOT, p)?;
                    written.push(path);
                }
            }
            self.write_der("root.der", &r.root_cert)?;
            self.write_der("signing.der", &r.signing_cert)?;
            self.keystore.set_root_key(&r.root_pkcs8)?;
            self.keystore.set_signing_key(&r.signing_pkcs8)?;
            self.save_profile(&new_profile)?;
            match &new_epoch {
                Some(e) => self.save_epoch(e)?,
                None => remove_quiet(&self.dir().join("epoch.json")),
            }
            if let Some(d) = extend_with {
                // 入れた証明書と鍵で延ばし直す（`epoch` の行。相手は次の比べでこの行をたどって入れる）
                self.load_certs()?;
                self.extend_locked(d)?;
            }
            Ok(())
        })();
        if let Err(e) = res {
            for (item, key) in [
                (ITEM_ROOT_KEY, &old_root_key),
                (ITEM_SIGNING_KEY, &old_signing_key),
            ] {
                if let Err(err) = self.keystore.store().set(item, key) {
                    tracing::error!(item, error = ?err, "cannot restore the key while undoing an adopted identity");
                }
            }
            self.restore(
                &[
                    ("root.der", old.root_cert.as_slice()),
                    ("signing.der", old.signing_cert.as_slice()),
                ],
                &old_profile,
                Some(&old_epoch),
            );
            for p in &written {
                remove_quiet(p);
            }
            let _ = self.load_certs();
            return Err(e);
        }
        self.load_certs()?;
        Ok(AdoptOutcome::Adopted { root_changed })
    }

    /// 身元の無い端末のリンク（段1設計 決め21 の `adopt_initial`。core-sync の決め25）：身元があれば AUT-015。受けた
    /// ルートが確かめで通った相手のルートと同じ事と (a) を見て入れる。
    pub fn adopt_initial(&self, r: &ReceivedIdentity, verified_root: &[u8]) -> Result<(), Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        if self.current().is_some() {
            return Err(aut(15));
        }
        self.check_received(r)?;
        if !same_root(&r.root_cert, verified_root) {
            return Err(aut(13));
        }
        let profile: Profile = serde_json::from_value(r.profile.clone()).map_err(|_| aut(13))?;
        let epoch: Option<Epoch> = match &r.epoch {
            Some(v) => Some(serde_json::from_value(v.clone()).map_err(|_| aut(13))?),
            None => None,
        };
        for p in &r.past_roots {
            let path = self.past_root_path(p)?;
            self.write_rec(&path, SCHEMA_PAST_ROOT, p)?;
        }
        self.write_der("root.der", &r.root_cert)?;
        self.write_der("signing.der", &r.signing_cert)?;
        self.keystore.set_root_key(&r.root_pkcs8)?;
        self.keystore.set_signing_key(&r.signing_pkcs8)?;
        self.save_profile(&profile)?;
        if let Some(e) = &epoch {
            self.save_epoch(e)?;
        }
        self.load_certs()
    }

    /// 19年・20年（第2章 3.4、8）。
    pub fn expiry_status(&self) -> ExpiryStatus {
        let Some(start) = self.epoch_start() else {
            return ExpiryStatus::Ok;
        };
        let now = self.now();
        if now >= certs::add_years(start, 20) {
            ExpiryStatus::Stop20
        } else if now >= certs::add_years(start, 19) {
            ExpiryStatus::Warn19
        } else {
            ExpiryStatus::Ok
        }
    }

    /// 初めて時刻証明を得た日を記録し、個人のルートの notAfter をその40年後に延ばし、署名用の証明書も作り直す（第2章 3.1）。
    /// 時刻証明の口（core-sign の `Timestamps`）から来る。起点が既にあれば何もしない（段1設計 決め24）。
    pub fn set_epoch(&self, first_timestamp: Date) -> Result<(), Event> {
        self.ensure_writable()?;
        let _w = self.write_lock();
        self.extend_locked(first_timestamp)
    }

    /// `set_epoch` の中身（錠を持って呼ぶ。`adopt` の延ばし直しも使う）。主体は前のルートの物を写し（決め28）、証明書・
    /// プロフィール・epoch を先に書き、`epoch` の行（`before`・`after` は通し番号。決め25）を最後に積む（段2設計の内側5）。
    fn extend_locked(&self, first_timestamp: Date) -> Result<(), Event> {
        let old_epoch = self.epoch();
        let mut epoch = match &old_epoch {
            Some(e) if e.first_timestamp_date.is_some() => return Ok(()),
            Some(e) => e.clone(),
            None => Epoch {
                schema: SCHEMA_EPOCH.to_string(),
                first_timestamp_date: None,
                root_created_at: self.root_created_at(None),
            },
        };
        let old_profile = self.profile().ok_or_else(|| aut(2))?;
        let old_certs = self.certs.read().unwrap().clone();
        let handle = old_profile.handle.clone();
        let new_not_after = certs::add_years(first_timestamp.midnight().assume_utc(), 40);
        let root = self.keystore.with_root_key(|rk| {
            CertBuilder::extend_root(
                &Keys { pkcs8: rk.to_vec() },
                &old_certs.root_cert,
                new_not_after,
            )
        })?;
        let signing = self.keystore.with_root_key(|rk| {
            self.keystore.with_signing_key(|sk| {
                CertBuilder::signing(
                    &Keys { pkcs8: rk.to_vec() },
                    &root,
                    &Keys { pkcs8: sk.to_vec() },
                    &handle,
                    &Self::account_urls(&old_profile.accounts),
                )
            })
        })?;
        let new_serial = hex(&certs::inspect(&signing)?.serial);
        epoch.first_timestamp_date = Some(
            first_timestamp
                .format(&time::format_description::well_known::Iso8601::DATE)
                .map_err(|_| sto(2))?,
        );
        let r = (|| -> Result<(), Event> {
            self.write_der("root.der", &root)?;
            self.write_der("signing.der", &signing)?;
            self.save_profile(&Profile {
                signing_serial: new_serial.clone(),
                ..old_profile.clone()
            })?;
            self.save_epoch(&epoch)?;
            // 延ばしは利用者の変更（`cert`）と分けて `epoch` の行（端末どうしの比べで分かれと扱わない。決め25）
            self.append_history(
                "epoch",
                json!(old_profile.signing_serial),
                json!(new_serial),
                &old_profile.signing_serial,
            )
        })();
        if let Err(e) = r {
            self.restore(
                &[
                    ("root.der", old_certs.root_cert.as_slice()),
                    ("signing.der", old_certs.signing_cert.as_slice()),
                ],
                &old_profile,
                Some(&old_epoch),
            );
            return Err(e);
        }
        self.load_certs()
    }

    pub fn epoch_info(&self) -> Option<Epoch> {
        self.epoch()
    }
}

/// B-089：連なりの最後が自己署名の CA なら、その SPKI から告知コード（第2章 4.1）。
pub fn expected_notice_code(cert_chain: &[CertDer]) -> Option<NoticeCode> {
    let last = cert_chain.last()?;
    if !certs::is_self_signed_ca(last) {
        return None;
    }
    core_store::jws::spki_der_of(last)
        .ok()
        .map(|s| NoticeCode::from_spki_der(&s))
}
