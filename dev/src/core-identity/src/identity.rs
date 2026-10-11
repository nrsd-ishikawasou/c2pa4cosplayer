// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-080・B-082〜B-085・B-087・B-089：署名の情報（第2章 2〜4、6、7）。

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use core_common::error::Event;
use core_common::ids::NoticeCode;
use core_store::chain::{Chain, ClockSource};
use core_store::jws::CertDer;
use core_store::paths::Paths;
use core_store::schema::Schema;
use serde_json::json;
use time::format_description::well_known::Rfc3339;
use time::{Date, OffsetDateTime};

use crate::aut;
use crate::certs::{self, CertBuilder, Keys};
use crate::keystore::Keystore;
use crate::signer::{CertState, IdentitySigner};
use crate::validator::{Account, Normalized, Role};

pub const SCHEMA_PROFILE: &str = "nrsd.identity_profile/1";
pub const SCHEMA_EPOCH: &str = "nrsd.epoch/1";
pub const SCHEMA_HISTORY: &str = "nrsd.history/1";
pub const SCHEMA_PAST_ROOT: &str = "nrsd.past_root/1";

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

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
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

pub struct IdentityStore {
    paths: Paths,
    keystore: Arc<Keystore>,
    certs: Arc<RwLock<CertState>>,
    chain: Chain,
    signer: Arc<IdentitySigner>,
    schema: Arc<Schema>,
    clock: fn() -> OffsetDateTime,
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
        };
        st.load_certs()?;
        Ok(st)
    }
    #[cfg(test)]
    pub(crate) fn set_clock(&mut self, f: fn() -> OffsetDateTime) {
        self.clock = f;
    }
    fn now(&self) -> OffsetDateTime {
        (self.clock)()
    }
    pub fn signer(&self) -> Arc<IdentitySigner> {
        self.signer.clone()
    }
    pub fn chain(&self) -> &Chain {
        &self.chain
    }
    fn dir(&self) -> PathBuf {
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
    fn write_file(&self, name: &str, bytes: &[u8]) -> Result<(), Event> {
        let d = self.dir();
        std::fs::create_dir_all(&d).map_err(|_| aut(1))?;
        core_common::atomic::replace_file(&d.join(name), bytes).map_err(|_| aut(1))
    }
    fn profile(&self) -> Option<Profile> {
        serde_json::from_str(&std::fs::read_to_string(self.dir().join("profile.json")).ok()?).ok()
    }
    fn save_profile(&self, p: &Profile) -> Result<(), Event> {
        let v = serde_json::to_value(p).map_err(|_| aut(1))?;
        self.schema.validate(SCHEMA_PROFILE, &v)?;
        self.write_file(
            "profile.json",
            &serde_json::to_vec_pretty(&v).map_err(|_| aut(1))?,
        )
    }
    fn epoch(&self) -> Option<Epoch> {
        serde_json::from_str(&std::fs::read_to_string(self.dir().join("epoch.json")).ok()?).ok()
    }
    fn save_epoch(&self, e: &Epoch) -> Result<(), Event> {
        let v = serde_json::to_value(e).map_err(|_| aut(1))?;
        self.schema.validate(SCHEMA_EPOCH, &v)?;
        self.write_file(
            "epoch.json",
            &serde_json::to_vec_pretty(&v).map_err(|_| aut(1))?,
        )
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

    /// 初回：個人のルート・署名用の証明書・端末の鍵を作る（第2章 2.1 の段2、7.1）。
    pub fn create(&self, n: &Normalized) -> Result<Identity, Event> {
        if self.current().is_some() {
            return Err(aut(1));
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
        self.keystore.set_root_key(&root_keys.pkcs8)?;
        self.keystore.set_signing_key(&signing_keys.pkcs8)?;
        self.keystore.device_key()?;
        self.write_file("root.der", &root)?;
        self.write_file("signing.der", &signing)?;
        let serial = hex(&certs::inspect(&signing)?.serial);
        self.save_profile(&Profile {
            schema: SCHEMA_PROFILE.to_string(),
            handle: n.handle.clone(),
            role: n.role,
            accounts: n.accounts.clone(),
            signing_serial: serial,
        })?;
        self.save_epoch(&Epoch {
            schema: SCHEMA_EPOCH.to_string(),
            first_timestamp_date: None,
            root_created_at: now.format(&Rfc3339).unwrap(),
        })?;
        crate::draft::Draft::draft_clear(self.paths.data_dir());
        self.load_certs()?;
        self.current().ok_or_else(|| aut(1))
    }

    /// 署名用の証明書だけ作り直す（鍵は同じ、通し番号は新しく）。履歴に変えた欄と `cert` の行。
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

    pub fn update_profile(&self, n: &Normalized) -> Result<Identity, Event> {
        let old = self.profile().ok_or_else(|| aut(2))?;
        let signing = self.reissue_signing(&n.handle, &n.accounts)?;
        let new_serial = hex(&certs::inspect(&signing)?.serial);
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
        )?;
        self.write_file("signing.der", &signing)?;
        self.save_profile(&Profile {
            schema: SCHEMA_PROFILE.to_string(),
            handle: n.handle.clone(),
            role: n.role,
            accounts: n.accounts.clone(),
            signing_serial: new_serial,
        })?;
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
            .filter_map(|e| std::fs::read_to_string(e.path()).ok())
            .filter_map(|s| serde_json::from_str(&s).ok())
            .collect();
        v.sort_by(|a, b| a.period_start.cmp(&b.period_start));
        v
    }
    pub fn add_past_root(&self, p: &PastRoot) -> Result<(), Event> {
        let v = serde_json::to_value(p).map_err(|_| aut(1))?;
        self.schema.validate(SCHEMA_PAST_ROOT, &v)?;
        let ski = certs::inspect(&unb64(&p.cert)?)?
            .ski
            .map(|s| hex(&s))
            .unwrap_or_else(|| "unknown".into());
        let d = self.dir().join("past_roots");
        std::fs::create_dir_all(&d).map_err(|_| aut(1))?;
        core_common::atomic::replace_file(
            &d.join(format!("{ski}.json")),
            &serde_json::to_vec_pretty(&v).map_err(|_| aut(1))?,
        )
        .map_err(|_| aut(1))?;
        self.load_certs()
    }
    /// 今か過去の自分のルートか（期間つき）。
    pub fn is_own_root(&self, cert: &[u8]) -> Option<(String, String)> {
        let c = self.certs.read().unwrap();
        if c.root_cert == cert {
            return Some((String::new(), String::new()));
        }
        drop(c);
        self.past_roots()
            .into_iter()
            .filter(|p| !p.unverifiable)
            .find(|p| unb64(&p.cert).map(|d| d == cert).unwrap_or(false))
            .map(|p| (p.period_start, p.period_end))
    }
    /// 今と過去の告知コード（漏れの疑いの印つき）。
    pub fn own_notice_codes(&self) -> Vec<(NoticeCode, bool)> {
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

    /// 個人のルートの作り直し（第2章 3.6、7.2）。`root` の行は古い鍵で署名してから切り替える。
    pub fn rotate_root(&self, reason: RotateReason) -> Result<Identity, Event> {
        let old = self.current().ok_or_else(|| aut(2))?;
        let old_profile = self.profile().ok_or_else(|| aut(2))?;
        let epoch = self.epoch().unwrap_or_default();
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
        // 古い鍵で履歴の行（「漏れの疑い」も行は積む。自動で伝えないのは core-sync の判断）
        self.append_history(
            "root",
            json!(b64(&old.root_cert)),
            json!({"cert": b64(&root), "reason": reason, "at": now.format(&Rfc3339).unwrap()}),
            &old_profile.signing_serial,
        )?;
        let past = PastRoot {
            schema: SCHEMA_PAST_ROOT.to_string(),
            cert: b64(&old.root_cert),
            notice_code: old.notice_code.display(),
            period_start: epoch.root_created_at.clone(),
            period_end: now.format(&Rfc3339).unwrap(),
            reason,
            suspected_leak: reason == RotateReason::SuspectedLeak,
            unverifiable: false,
        };
        self.keystore.set_root_key(&root_keys.pkcs8)?;
        self.keystore.set_signing_key(&signing_keys.pkcs8)?;
        self.write_file("root.der", &root)?;
        self.write_file("signing.der", &signing)?;
        self.save_profile(&Profile {
            signing_serial: new_serial,
            ..old_profile
        })?;
        self.save_epoch(&Epoch {
            schema: SCHEMA_EPOCH.to_string(),
            first_timestamp_date: None,
            root_created_at: now.format(&Rfc3339).unwrap(),
        })?;
        self.add_past_root(&past)?;
        self.current().ok_or_else(|| aut(2))
    }

    /// 起点（初めて時刻証明を得た日、無ければ作った日）。
    fn epoch_start(&self) -> Option<OffsetDateTime> {
        let e = self.epoch()?;
        if let Some(d) = &e.first_timestamp_date {
            let date = Date::parse(d, &time::format_description::well_known::Iso8601::DATE).ok()?;
            return Some(date.midnight().assume_utc());
        }
        OffsetDateTime::parse(&e.root_created_at, &Rfc3339).ok()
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
    pub fn set_epoch(&self, first_timestamp: Date) -> Result<(), Event> {
        let mut epoch = self.epoch().ok_or_else(|| aut(2))?;
        if epoch.first_timestamp_date.is_some() {
            return Ok(());
        }
        let old_profile = self.profile().ok_or_else(|| aut(2))?;
        let handle = old_profile.handle.clone();
        let new_not_after = certs::add_years(first_timestamp.midnight().assume_utc(), 40);
        let root = self.keystore.with_root_key(|rk| {
            CertBuilder::extend_root(&Keys { pkcs8: rk.to_vec() }, &handle, new_not_after)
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
        self.append_history(
            "cert",
            json!(old_profile.signing_serial),
            json!(new_serial),
            &old_profile.signing_serial,
        )?;
        self.write_file("root.der", &root)?;
        self.write_file("signing.der", &signing)?;
        self.save_profile(&Profile {
            signing_serial: new_serial,
            ..old_profile
        })?;
        epoch.first_timestamp_date = Some(
            first_timestamp
                .format(&time::format_description::well_known::Iso8601::DATE)
                .map_err(|_| aut(1))?,
        );
        self.save_epoch(&epoch)?;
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
