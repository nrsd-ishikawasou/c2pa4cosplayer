// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。鍵保管は記憶、時計は自前。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::error::{Category, Event};
use core_common::url::{HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_store::chain::ClockSource;
use core_store::paths::Paths;
use core_store::schema::Schema;
use der::Decode;
use time::macros::{date, datetime};
use time::OffsetDateTime;
use x509_cert::Certificate;

use crate::certs::{self, CertBuilder, Keys};
use crate::grants::{Counterparty, GrantKind, Grants, ImportResult, Scope, Term};
use crate::identity::{expected_notice_code, ExpiryStatus, IdentityStore, RotateReason};
use crate::keystore::{FileStore, Keystore, KeystoreStatus};
use crate::validator::{IdentityInput, Normalized, Role, Validator};

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!(
        "c2pa4cosplayer-identity-{}-{t}",
        std::process::id()
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn paths_in(root: &Path) -> Paths {
    let p = Paths::new(&root.join("data"), &root.join("cache"), &root.join("logs"));
    p.ensure_layout().unwrap();
    p
}

fn rules() -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into()), HostPattern("*.x.com".into())],
        paths: vec![PathPattern {
            kind: PathKind::Profile,
            glob: "/*".into(),
        }],
    }]
}

fn normalized(handle: &str, accounts: &[&str]) -> Normalized {
    Validator::validate_input(
        &IdentityInput {
            handle: handle.into(),
            role: Some(Role::Cosplayer),
            accounts: accounts.iter().map(|s| s.to_string()).collect(),
        },
        &WhatwgNormalizer,
        &rules(),
    )
    .unwrap()
}

fn store_in(root: &Path) -> IdentityStore {
    let paths = paths_in(root);
    let clock = Clock::open_for_test(&paths.state_dir());
    IdentityStore::open(
        paths,
        Arc::new(Keystore::memory()),
        Arc::new(Schema::new()),
        ClockSource::Own(clock),
    )
    .unwrap()
}

fn is(e: &Event, cat: Category, n: u16) -> bool {
    e.category == cat && e.number == n
}

pub mod validator {
    use super::*;

    #[test]
    fn handle_rules_follow_2_3() {
        assert_eq!(
            Validator::normalize_handle("  花子 Hanako  ").unwrap(),
            "花子 Hanako"
        );
        assert_eq!(Validator::normalize_handle("ガ").unwrap(), "ガ"); // NFC（結合文字を合成）
        for bad in [
            "",
            "a\u{200B}b",
            "a\u{202E}b",
            "x\u{0007}",
            "pаypal",
            &"あ".repeat(51),
        ] {
            let e = Validator::normalize_handle(bad).unwrap_err();
            assert!(is(&e, Category::INP, 10), "{bad:?}");
        }
        assert!(Validator::normalize_handle("日本語とlatin混在").is_ok());
        assert!(
            Validator::normalize_handle("☆ Hana ☆").is_ok(),
            "記号と空白は体系を持たない"
        );
        assert!(
            Validator::normalize_handle("Hanа").is_err(),
            "ラテンとキリルの混在"
        );
        assert_eq!(Validator::skeleton("pаypal"), Validator::skeleton("paypal"));
    }

    #[test]
    fn accounts_require_https_and_dedupe_and_detect_platform() {
        let n = normalized(
            "hanako",
            &[
                "https://x.com/hanako?utm=1",
                "https://X.com/hanako",
                "https://example.org/me/",
            ],
        );
        assert_eq!(n.accounts.len(), 2);
        assert_eq!(n.accounts[0].platform, Some(PlatformId("x".into())));
        assert!(n.accounts[1].platform.is_none());
        assert!(!n.accounts[0].url.canonical.contains("utm"));
        let err = Validator::validate_input(
            &IdentityInput {
                handle: "ok".into(),
                role: Some(Role::Photographer),
                accounts: vec!["http://x.com/a".into(), "https://x.com/b".into()],
            },
            &WhatwgNormalizer,
            &rules(),
        )
        .unwrap_err();
        assert_eq!(err.len(), 1);
        assert!(is(&err[0].reason, Category::INP, 11));
        let many: Vec<String> = (0..11)
            .map(|i| format!("https://example.org/{i}"))
            .collect();
        assert!(Validator::validate_input(
            &IdentityInput {
                handle: "ok".into(),
                role: Some(Role::Cosplayer),
                accounts: many
            },
            &WhatwgNormalizer,
            &rules()
        )
        .is_err());
    }

    #[test]
    fn draft_round_trip_and_schema() {
        let root = tempdir();
        let paths = paths_in(&root);
        let input = IdentityInput {
            handle: "途中".into(),
            role: None,
            accounts: vec!["https://x.com/a".into()],
        };
        crate::draft::Draft::draft_save(paths.data_dir(), &input).unwrap();
        let v: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(paths.data_dir().join("identity/draft.json")).unwrap(),
        )
        .unwrap();
        Schema::new().validate(crate::draft::SCHEMA, &v).unwrap();
        assert_eq!(
            crate::draft::Draft::draft_load(paths.data_dir()),
            Some(input)
        );
        crate::draft::Draft::draft_clear(paths.data_dir());
        assert!(crate::draft::Draft::draft_load(paths.data_dir()).is_none());
    }
}

pub mod certs_tests {
    use super::*;
    use x509_cert::ext::pkix::{
        AuthorityKeyIdentifier, BasicConstraints, ExtendedKeyUsage, KeyUsage, KeyUsages,
        SubjectKeyIdentifier,
    };

    fn ext<'a>(c: &'a Certificate, oid: &str) -> Option<&'a x509_cert::ext::Extension> {
        c.tbs_certificate()
            .extensions()
            .and_then(|e| e.iter().find(|x| x.extn_id.to_string() == oid))
    }

    /// 第2章 3.5 の表の各項目。
    #[test]
    fn certificates_match_section_3_5() {
        let rk = Keys::generate();
        let sk = Keys::generate();
        let now = datetime!(2026-10-03 00:00 UTC);
        let root = CertBuilder::root(&rk, "花子", certs::provisional_not_after(now)).unwrap();
        let signing = CertBuilder::signing(
            &rk,
            &root,
            &sk,
            "花子",
            &[
                "https://x.com/hanako".into(),
                "https://example.org/me".into(),
            ],
        )
        .unwrap();
        let r = Certificate::from_der(&root).unwrap();
        let s = Certificate::from_der(&signing).unwrap();
        for c in [&r, &s] {
            assert_eq!(c.tbs_certificate().version(), x509_cert::Version::V3);
            assert!(c.tbs_certificate().serial_number().as_bytes().len() <= 16);
            assert!(c.tbs_certificate().serial_number().as_bytes()[0] & 0x80 == 0);
            assert_eq!(
                c.signature_algorithm().oid.to_string(),
                "1.2.840.10045.4.3.2"
            );
            assert_eq!(c.tbs_certificate().subject().to_string(), "CN=花子");
            assert_eq!(
                certs::x509_time(&c.tbs_certificate().validity().not_before).unwrap(),
                certs::not_before()
            );
            assert!(
                matches!(
                    c.tbs_certificate().validity().not_after,
                    x509_cert::time::Time::GeneralTime(_)
                ),
                "2050年以降は GeneralizedTime"
            );
        }
        assert_eq!(
            certs::x509_time(&r.tbs_certificate().validity().not_after).unwrap(),
            datetime!(2066-10-03 00:00 UTC)
        );
        assert_eq!(
            r.tbs_certificate().validity().not_after,
            s.tbs_certificate().validity().not_after
        );
        // 個人のルート
        let bc = ext(&r, "2.5.29.19").unwrap();
        assert!(bc.critical);
        let bc = BasicConstraints::from_der(bc.extn_value.as_bytes()).unwrap();
        assert!(bc.ca && bc.path_len_constraint == Some(0));
        let ku = ext(&r, "2.5.29.15").unwrap();
        assert!(ku.critical);
        assert_eq!(
            KeyUsage::from_der(ku.extn_value.as_bytes()).unwrap(),
            KeyUsage(KeyUsages::KeyCertSign.into())
        );
        assert!(
            ext(&r, "2.5.29.37").is_none()
                && ext(&r, "2.5.29.35").is_none()
                && ext(&r, "2.5.29.17").is_none()
        );
        let root_ski =
            SubjectKeyIdentifier::from_der(ext(&r, "2.5.29.14").unwrap().extn_value.as_bytes())
                .unwrap();
        assert_eq!(
            root_ski.0.as_bytes(),
            certs::subject_key_identifier(&rk.public_key_raw().unwrap())
        );
        assert!(certs::is_self_signed_ca(&root));
        assert_eq!(r.tbs_certificate().issuer(), r.tbs_certificate().subject());
        // 署名用
        let bc = BasicConstraints::from_der(ext(&s, "2.5.29.19").unwrap().extn_value.as_bytes())
            .unwrap();
        assert!(!bc.ca);
        let ku = ext(&s, "2.5.29.15").unwrap();
        assert!(ku.critical);
        assert_eq!(
            KeyUsage::from_der(ku.extn_value.as_bytes()).unwrap(),
            KeyUsage(KeyUsages::DigitalSignature.into())
        );
        let eku = ExtendedKeyUsage::from_der(ext(&s, "2.5.29.37").unwrap().extn_value.as_bytes())
            .unwrap();
        let oids: Vec<String> = eku.0.iter().map(|o| o.to_string()).collect();
        assert_eq!(
            oids,
            vec![
                "1.3.6.1.4.1.62558.2.1".to_string(),
                "1.3.6.1.5.5.7.3.36".to_string()
            ]
        );
        let info = certs::inspect(&signing).unwrap();
        assert_eq!(
            info.san_uris,
            vec![
                "https://x.com/hanako".to_string(),
                "https://example.org/me".to_string()
            ]
        );
        assert!(!info.is_ca);
        let aki =
            AuthorityKeyIdentifier::from_der(ext(&s, "2.5.29.35").unwrap().extn_value.as_bytes())
                .unwrap();
        assert_eq!(
            aki.key_identifier.unwrap().as_bytes(),
            root_ski.0.as_bytes()
        );
        assert_eq!(
            info.ski.unwrap(),
            certs::subject_key_identifier(&sk.public_key_raw().unwrap())
        );
        assert!(core_store::jws::cert_signed_by(&signing, &root).is_ok());
        assert!(!certs::is_self_signed_ca(&signing));
        // 同じ鍵で延ばす：SKI（告知コード）は変わらない
        let ext_root =
            CertBuilder::extend_root(&rk, "花子", datetime!(2070-01-01 00:00 UTC)).unwrap();
        assert_eq!(
            certs::inspect(&ext_root).unwrap().ski,
            certs::inspect(&root).unwrap().ski
        );
        assert_ne!(
            certs::inspect(&ext_root).unwrap().serial,
            certs::inspect(&root).unwrap().serial
        );
    }

    #[test]
    fn provisional_not_after_is_later_of_2060_and_plus_40() {
        assert_eq!(
            certs::provisional_not_after(datetime!(2026-01-01 00:00 UTC)),
            datetime!(2066-01-01 00:00 UTC)
        );
        assert_eq!(
            certs::provisional_not_after(datetime!(2010-06-01 00:00 UTC)),
            datetime!(2060-01-01 00:00 UTC)
        );
        assert_eq!(
            certs::add_years(datetime!(2024-02-29 00:00 UTC), 1),
            datetime!(2025-02-28 00:00 UTC)
        );
    }
}

pub mod keystore_tests {
    use super::*;

    #[test]
    fn memory_store_keys_batch_and_wipe() {
        let ks = Keystore::memory();
        assert_eq!(ks.status(), KeystoreStatus::Memory);
        assert!(!ks.has_keys().unwrap());
        ks.set_root_key(b"root").unwrap();
        ks.set_signing_key(b"sign").unwrap();
        assert!(ks.has_keys().unwrap());
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"sign");
        let id1 = ks.device_id().unwrap();
        assert_eq!(ks.device_id().unwrap(), id1);
        let pair = ks.export_keys().unwrap();
        ks.begin_batch().unwrap();
        ks.set_signing_key(b"later").unwrap();
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"sign");
        ks.end_batch();
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"later");
        ks.set_secret("tsa-1", b"user:pass").unwrap();
        assert_eq!(
            ks.get_secret("tsa-1").unwrap().unwrap().as_slice(),
            b"user:pass"
        );
        ks.wipe_keys().unwrap();
        assert!(!ks.has_keys().unwrap());
        assert!(ks.get_secret("tsa-1").unwrap().is_none());
        assert!(is(
            &ks.with_signing_key(|_| Ok(())).unwrap_err(),
            Category::AUT,
            2
        ));
        ks.import_keys(&pair).unwrap();
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"sign");
    }

    /// 合言葉のファイル（Secret Service の無い Linux。AUT-004）。
    #[test]
    fn file_store_uses_age_and_rejects_wrong_passphrase() {
        let root = tempdir();
        let fs = FileStore::new(&root);
        assert!(is(&fs.unlock_err_probe(), Category::AUT, 4));
        let ks = Keystore::file(fs);
        assert_eq!(ks.status(), KeystoreStatus::FileLocked);
        assert!(is(&ks.set_root_key(b"x").unwrap_err(), Category::AUT, 4));
        ks.unlock("correct horse battery staple!").unwrap();
        assert_eq!(ks.status(), KeystoreStatus::FileUnlocked);
        assert!(is(
            &Keystore::memory().unlock("x").unwrap_err(),
            Category::AUT,
            4
        ));
        ks.set_root_key(b"root-pkcs8").unwrap();
        let bytes = std::fs::read(root.join("identity/key.age")).unwrap();
        assert!(bytes.starts_with(b"age-encryption.org/v1"));
        assert!(!bytes.windows(10).any(|w| w == b"root-pkcs8"));
        let again = FileStore::new(&root);
        assert!(is(&again.unlock("wrong").unwrap_err(), Category::AUT, 4));
        again.unlock("correct horse battery staple!").unwrap();
        assert_eq!(again.get_raw("root-key").unwrap().as_slice(), b"root-pkcs8");
        again.lock();
        assert!(is(&again.get_raw_err("root-key"), Category::AUT, 4));
    }
}

impl FileStore {
    fn unlock_err_probe(&self) -> Event {
        use crate::keystore::SecretStore;
        self.get("root-key").unwrap_err()
    }
    fn get_raw(&self, name: &str) -> Option<zeroize::Zeroizing<Vec<u8>>> {
        use crate::keystore::SecretStore;
        self.get(name).unwrap()
    }
    fn get_raw_err(&self, name: &str) -> Event {
        use crate::keystore::SecretStore;
        self.get(name).unwrap_err()
    }
}

pub mod identity_tests {
    use super::*;
    use core_store::jws::RecordSigner;

    #[test]
    fn create_gives_identity_with_notice_code_and_clears_draft() {
        let root = tempdir();
        let st = store_in(&root);
        crate::draft::Draft::draft_save(st.chain().paths().data_dir(), &IdentityInput::default())
            .unwrap();
        assert!(st.current().is_none());
        let id = st
            .create(&normalized("花子", &["https://x.com/hanako"]))
            .unwrap();
        assert_eq!(id.handle, "花子");
        assert!(id.notice_code.display().starts_with("NRSD-"));
        assert_eq!(id.notice_code.display().len(), 28);
        assert_eq!(id.accounts.len(), 1);
        assert!(crate::draft::Draft::draft_load(st.chain().paths().data_dir()).is_none());
        assert_eq!(
            expected_notice_code(&[id.signing_cert.clone(), id.root_cert.clone()]),
            Some(id.notice_code.clone())
        );
        assert_eq!(
            expected_notice_code(std::slice::from_ref(&id.signing_cert)),
            None
        );
        assert!(st.create(&normalized("x", &[])).is_err());
        let d = st.chain().paths().data_dir().join("identity");
        for f in ["root.der", "signing.der", "profile.json", "epoch.json"] {
            assert!(d.join(f).exists(), "{f}");
        }
        assert_eq!(st.expiry_status(), ExpiryStatus::Ok);
        assert!(st.history().unwrap().is_empty());
        // RecordSigner の実装
        let jws = st.signer().sign(b"payload").unwrap();
        let h = core_store::jws::verify(&jws, b"payload").unwrap();
        assert_eq!(h.x5c.len(), 2);
        assert_eq!(st.signer().own_roots(), vec![id.root_cert.clone()]);
    }

    /// ハンドルネーム・告知先の変更は署名用の証明書だけ作り直し、履歴に残す（第2章 3.4、6）。
    #[test]
    fn update_profile_reissues_signing_and_records_history() {
        let root = tempdir();
        let st = store_in(&root);
        let a = st
            .create(&normalized("花子", &["https://x.com/hanako"]))
            .unwrap();
        let b = st
            .update_profile(&normalized(
                "花子2",
                &["https://x.com/hanako", "https://example.org/me"],
            ))
            .unwrap();
        assert_eq!(a.notice_code, b.notice_code);
        assert_eq!(a.root_cert, b.root_cert);
        assert_ne!(a.signing_serial, b.signing_serial);
        assert_eq!(certs::inspect(&b.signing_cert).unwrap().san_uris.len(), 2);
        let h = st.history().unwrap();
        let fields: Vec<&str> = h.iter().map(|c| c.field.as_str()).collect();
        assert_eq!(fields, vec!["handle", "accounts", "cert"]);
        assert_eq!(h[0].cert_serial, a.signing_serial);
        let stream = format!("identity/history/{}", st.signer().device_id().display());
        let rows = st.chain().read(&stream).unwrap();
        assert_eq!(rows.rows.len(), 3);
        Schema::new()
            .validate(crate::identity::SCHEMA_HISTORY, &rows.rows[0].body)
            .unwrap();
    }

    /// 作り直し：古い鍵で `root` の行、過去のルート、告知コードが変わる（第2章 3.6）。
    #[test]
    fn rotate_root_keeps_past_root_and_signs_with_old_key() {
        let root = tempdir();
        let st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        let b = st.rotate_root(RotateReason::SuspectedLeak).unwrap();
        assert_ne!(a.notice_code, b.notice_code);
        let past = st.past_roots();
        assert_eq!(past.len(), 1);
        assert_eq!(past[0].notice_code, a.notice_code.display());
        assert!(past[0].suspected_leak);
        assert_eq!(
            st.is_own_root(&a.root_cert).map(|p| p.0),
            Some(past[0].period_start.clone())
        );
        assert!(st
            .own_notice_codes()
            .iter()
            .any(|(c, leak)| *c == a.notice_code && *leak));
        assert_eq!(
            st.signer().own_roots(),
            vec![b.root_cert.clone(), a.root_cert.clone()]
        );
        let stream = format!("identity/history/{}", st.signer().device_id().display());
        let rows = st.chain().read(&stream).unwrap();
        let row = rows.rows.last().unwrap();
        assert_eq!(row.body["field"], "root");
        let header = row.sig.header().unwrap();
        use base64::Engine as _;
        let x5c_root = base64::engine::general_purpose::STANDARD
            .decode(&header.x5c[1])
            .unwrap();
        assert_eq!(x5c_root, a.root_cert, "root の行は古い鍵の連なりで署名");
        let v = serde_json::to_value(&past[0]).unwrap();
        Schema::new()
            .validate(crate::identity::SCHEMA_PAST_ROOT, &v)
            .unwrap();
        // 開き直しても同じ
        let st2 = store_in(&root);
        assert_eq!(
            st2.current().unwrap().notice_code,
            b.notice_code,
            "証明書と profile は書類から読める（鍵は鍵保管）"
        );
        assert_eq!(st2.past_roots().len(), 1);
    }

    // 作った日（今日）から数える。日付を固定すると、日が経つにつれて落ちる（2026-10-10 に露呈）。
    fn at_19y() -> OffsetDateTime {
        certs::add_years(OffsetDateTime::now_utc(), 19) + time::Duration::days(1)
    }
    fn at_20y() -> OffsetDateTime {
        certs::add_years(OffsetDateTime::now_utc(), 20) + time::Duration::days(1)
    }

    /// 19年・20年（第2章 3.4、8）と、初めて時刻証明を得た日の起点（AUT-010・011）。
    #[test]
    fn expiry_follows_epoch_and_set_epoch_extends_root() {
        let root = tempdir();
        let mut st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        st.set_clock(at_19y);
        assert_eq!(st.expiry_status(), ExpiryStatus::Warn19);
        st.set_clock(at_20y);
        assert_eq!(st.expiry_status(), ExpiryStatus::Stop20);
        st.set_clock(OffsetDateTime::now_utc);
        st.set_epoch(date!(2026 - 12 - 01)).unwrap();
        let b = st.current().unwrap();
        assert_eq!(
            certs::inspect(&b.root_cert).unwrap().not_after,
            datetime!(2066-12-01 00:00 UTC)
        );
        assert_eq!(a.notice_code, b.notice_code);
        assert_ne!(a.signing_serial, b.signing_serial);
        assert_eq!(
            st.epoch_info().unwrap().first_timestamp_date.as_deref(),
            Some("2026-12-01")
        );
        assert_eq!(st.history().unwrap().last().unwrap().field, "cert");
        st.set_epoch(date!(2027 - 01 - 01)).unwrap();
        assert_eq!(
            st.epoch_info().unwrap().first_timestamp_date.as_deref(),
            Some("2026-12-01")
        );
        // 起点は 2026-12-01 に固定したので、その19年後の前日は固定の日でよい。
        fn before_19y_of_epoch() -> OffsetDateTime {
            datetime!(2045-11-30 00:00 UTC)
        }
        st.set_clock(before_19y_of_epoch);
        assert_eq!(st.expiry_status(), ExpiryStatus::Ok, "起点は時刻証明の日");
    }
}

pub mod grants_tests {
    use super::*;

    fn two() -> (PathBuf, IdentityStore, PathBuf, IdentityStore) {
        let ra = tempdir();
        let a = store_in(&ra);
        a.create(&normalized("A さん", &["https://x.com/a"]))
            .unwrap();
        let rb = tempdir();
        let b = store_in(&rb);
        b.create(&normalized("B さん", &["https://x.com/b"]))
            .unwrap();
        (ra, a, rb, b)
    }
    fn to(st: &IdentityStore) -> Counterparty {
        let id = st.current().unwrap();
        Counterparty {
            handle: id.handle,
            notice_code: id.notice_code.display(),
        }
    }
    fn root_sha(st: &IdentityStore) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(&st.current().unwrap().root_cert)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn grant_round_trip_import_checks_and_active_for() {
        let (ra, a, _rb, b) = two();
        let ga = Grants::new(&a);
        let gb = Grants::new(&b);
        let doc = ga
            .create_grant(
                &to(&b),
                Scope {
                    all: false,
                    shoots: vec!["Summer Shoot".into()],
                    period: None,
                },
                None,
                "条件の文",
                None,
            )
            .unwrap();
        assert_eq!(doc.kind, GrantKind::Grant);
        assert_eq!(doc.signatures.len(), 1);
        let path = ra
            .join("data/approvals/docs")
            .join(format!("grant-{}.nrsdgrant", doc.id));
        let bytes = std::fs::read(&path).unwrap();
        let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        Schema::new()
            .validate(crate::grants::SCHEMA_GRANT, &v)
            .unwrap();
        // B が取り込む
        assert!(matches!(
            gb.import(&bytes).unwrap(),
            ImportResult::Imported(_)
        ));
        let stream = format!(
            "approvals/{}",
            b.signer().keystore.device_id().unwrap().display()
        );
        let rows = b.chain().read(&stream).unwrap().rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].body["result"], "imported");
        Schema::new()
            .validate(crate::grants::SCHEMA_APPROVAL, &rows[0].body)
            .unwrap();
        assert_eq!(gb.list().len(), 1);
        assert!(gb.by_hash(&core_hash_hex(&bytes)).is_some());
        // 自分宛てでない（AUT-008）
        assert_eq!(ga.import(&bytes).unwrap(), ImportResult::NotForMe);
        // 書き換え（AUT-006）
        let tampered = String::from_utf8(bytes.clone())
            .unwrap()
            .replace("条件の文", "別の文");
        assert!(
            matches!(gb.import(tampered.as_bytes()).unwrap(), ImportResult::Invalid(e) if is(&e, Category::AUT, 6))
        );
        // 告知コードの不一致（AUT-007）：発行者の告知コードを書き換えて署名し直せないので署名が先に落ちる。計算の一致は正常の経路で確かめる
        // 期限の外（AUT-009）
        let old = ga
            .create_grant(
                &to(&b),
                Scope {
                    all: true,
                    ..Default::default()
                },
                Some(Term {
                    start: "2020-01-01".into(),
                    end: "2020-02-01".into(),
                }),
                "古い",
                None,
            )
            .unwrap();
        let old_bytes = serde_json::to_vec(&old).unwrap();
        assert!(matches!(
            gb.import(&old_bytes).unwrap(),
            ImportResult::OutOfTerm(_)
        ));
        // 範囲：撮影の名前は NFC・空白・大文字小文字を区別しない
        let today = OffsetDateTime::now_utc().date();
        assert_eq!(
            gb.active_for(&root_sha(&a), "  summer shoot ", today).len(),
            1
        );
        assert!(gb.active_for(&root_sha(&a), "Winter", today).is_empty());
        assert!(gb
            .active_for(&root_sha(&b), "Summer Shoot", today)
            .is_empty());
        // 取り消し：取り込むと以後は使えない
        let rev = ga.create_revoke(&doc.id, "終わり").unwrap();
        assert!(matches!(
            gb.import(&serde_json::to_vec(&rev).unwrap()).unwrap(),
            ImportResult::Imported(_)
        ));
        assert!(gb.is_revoked(&doc.id));
        assert!(gb
            .active_for(&root_sha(&a), "Summer Shoot", today)
            .is_empty());
        // 文の長さ（AUT-005）
        assert!(is(
            &ga.create_grant(&to(&b), Scope::default(), None, &"あ".repeat(501), None)
                .unwrap_err(),
            Category::AUT,
            5
        ));
        // 形式の不正（AUT-005）
        assert!(
            matches!(gb.import(b"{\"schema\":\"nrsd.grant/1\"}").unwrap(), ImportResult::Invalid(e) if is(&e, Category::AUT, 5))
        );
    }

    fn core_hash_hex(bytes: &[u8]) -> String {
        use sha2::Digest;
        sha2::Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// 期限の30日前に更新の書類を自動で作る（第2章 5.1）。
    #[test]
    fn auto_renew_creates_renews_document() {
        let (_ra, a, _rb, b) = two();
        let ga = Grants::new(&a);
        let today = OffsetDateTime::now_utc().date();
        let term = Term {
            start: (today - time::Duration::days(80)).to_string(),
            end: (today + time::Duration::days(10)).to_string(),
        };
        let doc = ga
            .create_grant(
                &to(&b),
                Scope {
                    all: true,
                    ..Default::default()
                },
                Some(term),
                "更新前",
                None,
            )
            .unwrap();
        assert_eq!(ga.renewals_due().len(), 1);
        let renewed = ga.auto_renew().unwrap();
        assert_eq!(renewed.len(), 1);
        assert_eq!(renewed[0].renews.as_deref(), Some(doc.id.as_str()));
        assert_eq!(
            renewed[0].term.as_ref().unwrap().start,
            (today + time::Duration::days(11)).to_string()
        );
        assert!(ga.renewals_due().is_empty());
    }

    /// 共同の権利の書面：下書き → 相手の署名 → 双方が取り込む（第2章 5.2）。
    #[test]
    fn co_rights_needs_both_signatures() {
        let (_ra, a, _rb, b) = two();
        let (ga, gb) = (Grants::new(&a), Grants::new(&b));
        let bid = b.current().unwrap();
        use base64::Engine as _;
        let b_party = crate::grants::GrantParty {
            handle: bid.handle.clone(),
            signing_cert: base64::engine::general_purpose::STANDARD.encode(&bid.signing_cert),
            root_cert: base64::engine::general_purpose::STANDARD.encode(&bid.root_cert),
            notice_code: bid.notice_code.display(),
            role: Some(Role::Photographer),
        };
        let draft = ga
            .co_rights_draft(
                &b_party,
                Scope {
                    all: true,
                    ..Default::default()
                },
                None,
                "半々",
            )
            .unwrap();
        assert_eq!(draft.signatures.len(), 1);
        let signed = gb.co_rights_countersign(&draft).unwrap();
        assert_eq!(signed.signatures.len(), 2);
        let bytes = serde_json::to_vec(&signed).unwrap();
        assert!(matches!(
            ga.import(&bytes).unwrap(),
            ImportResult::Imported(_)
        ));
        assert!(matches!(
            gb.import(&bytes).unwrap(),
            ImportResult::Imported(_)
        ));
        // 当事者でない第三者には宛てでない
        let rc = tempdir();
        let c = store_in(&rc);
        c.create(&normalized("C", &[])).unwrap();
        assert_eq!(
            Grants::new(&c).import(&bytes).unwrap(),
            ImportResult::NotForMe
        );
        // 相手でない者は署名を加えられない
        assert!(Grants::new(&c).co_rights_countersign(&draft).is_err());
    }
}

pub mod osauth_tests {
    use crate::osauth::{AuthOutcome, OsAuth};

    #[test]
    fn disabled_setting_skips_verification() {
        assert_eq!(
            OsAuth::os_user_verify(false, "test").unwrap(),
            AuthOutcome::Verified
        );
    }

    /// Linux：誤った合言葉では通らない（PAM の経路。環境に無ければ NotSupported）。
    #[cfg(target_os = "linux")]
    #[test]
    fn wrong_password_is_not_verified() {
        let r = OsAuth::verify_with_password("definitely-not-the-password-\u{1F600}").unwrap();
        assert_ne!(r, AuthOutcome::Verified);
    }

    /// 段1設計 6 の穴：Windows・macOS の確かめは未実装。
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn platform_verify_is_implemented() {
        OsAuth::os_user_verify(true, "test").unwrap();
    }
}
