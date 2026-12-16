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
    core_common::testing::tempdir("identity")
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
        // 中国語の名前（第13章 5.1 の判定。段1設計 決め46）：簡体字、繁体字、ラテンの読み、中黒、注音と漢字は受ける
        for ok in [
            "李华",
            "李华 Li Hua",
            "陳大文 Chan Tai Man",
            "王小明·Wang Xiaoming",
            "ㄨㄤˊ王",
        ] {
            assert!(Validator::normalize_handle(ok).is_ok(), "{ok}");
        }
        // 注音とかなの混在は、UTS #39 の HighlyRestrictive の組のどれにも入らない
        assert!(Validator::normalize_handle("ㄨ王あ").is_err());
        // 違う名前の skeleton は重ならない（簡体と繁体の別の字も別の名前）
        for (a, b) in [("李华", "李伟"), ("李华", "李華"), ("佐藤花子", "佐藤華子")]
        {
            assert_ne!(Validator::skeleton(a), Validator::skeleton(b), "{a} {b}");
        }
    }

    /// 段1設計 決め39：主な投稿先のホストで形の外の URL は INP-011 と例、知らないホストは受けて番号を返す。数の上限は
    /// 一覧の誤り（11個目の欄の誤りと分ける）。
    #[test]
    fn account_shape_example_and_unknown_hosts() {
        use crate::validator::{Field, FieldError};
        use core_common::error::Arg;
        let input = |accounts: Vec<String>| IdentityInput {
            handle: "ok".into(),
            role: Some(Role::Cosplayer),
            accounts,
        };
        let one = |u: &str| input(vec![u.to_string()]);
        let example_of = |e: &FieldError| match e.reason.args.first() {
            Some(Arg::Text(t)) => Some(t.clone()),
            _ => None,
        };
        // 道の種類が無い（`/*` に当たらない）
        let err = Validator::validate_input(
            &one("https://x.com/aya/status/1"),
            &WhatwgNormalizer,
            &rules(),
        )
        .unwrap_err();
        assert_eq!(err.len(), 1);
        assert_eq!(err[0].field, Field::Account(0));
        assert!(is(&err[0].reason, Category::INP, 11));
        assert_eq!(example_of(&err[0]).as_deref(), Some("https://x.com/…"));
        // 投稿の道（`post`）でも同じ
        let mut with_post = rules();
        with_post[0].paths.push(PathPattern {
            kind: PathKind::Post,
            glob: "/*/status/*".into(),
        });
        let err = Validator::validate_input(
            &one("https://x.com/aya/status/1"),
            &WhatwgNormalizer,
            &with_post,
        )
        .unwrap_err();
        assert_eq!(example_of(&err[0]).as_deref(), Some("https://x.com/…"));
        // 知らないホストは受けて、入力の並びの番号を返す
        let ok = input(vec![
            "https://x.com/aya".into(),
            "https://example.org/me/".into(),
        ]);
        assert!(Validator::validate_input(&ok, &WhatwgNormalizer, &rules()).is_ok());
        assert_eq!(
            Validator::unknown_hosts(&ok, &WhatwgNormalizer, &rules()),
            vec![1]
        );
        // 数の上限は一覧の誤り
        let many = input(
            (0..11)
                .map(|i| format!("https://example.org/{i}"))
                .collect(),
        );
        let err = Validator::validate_input(&many, &WhatwgNormalizer, &rules()).unwrap_err();
        assert!(err.iter().any(|e| e.field == Field::Accounts));
        assert!(!err.iter().any(|e| e.field == Field::Account(10)));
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
        let st = store_in(&root);
        let input = IdentityInput {
            handle: "途中".into(),
            role: None,
            accounts: vec!["https://x.com/a".into()],
        };
        st.draft_save(&input).unwrap();
        let file = st.chain().paths().data_dir().join("identity/draft.json");
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        Schema::new().validate(crate::draft::SCHEMA, &v).unwrap();
        assert_eq!(st.draft_load(), Some(input));
        st.draft_clear();
        assert!(st.draft_load().is_none());
        // 読めない下書きは `.bad` に退けて無いものとする（段1設計 決め13）
        std::fs::write(&file, b"{").unwrap();
        assert!(st.draft_load().is_none());
        assert!(file.with_file_name("draft.json.bad").exists());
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
        // 同じ鍵で延ばす：SKI（告知コード）と主体は変わらない（段1設計 決め28）
        let ext_root =
            CertBuilder::extend_root(&rk, &root, datetime!(2070-01-01 00:00 UTC)).unwrap();
        assert_eq!(
            certs::inspect(&ext_root).unwrap().ski,
            certs::inspect(&root).unwrap().ski
        );
        assert_eq!(
            certs::subject_cn_of(&ext_root).unwrap(),
            certs::subject_cn_of(&root).unwrap()
        );
        assert!(core_store::jws::same_root(&ext_root, &root));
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

    /// portal の秘密から導く字は、同じ秘密なら同じ・違う秘密なら違い、秘密そのものを含まない（段1設計 決め43）。
    #[test]
    fn portal_passphrase_is_stable_and_separates_secrets() {
        use crate::keystore::portal_passphrase;
        let a = portal_passphrase(b"secret-a");
        assert_eq!(*a, *portal_passphrase(b"secret-a"));
        assert_ne!(*a, *portal_passphrase(b"secret-b"));
        assert_eq!(a.len(), 64, "SHA-256 の16進");
        assert!(!a.contains("secret"));
    }

    /// 偽の `org.freedesktop.portal.Secret`（p2p の繋ぎ）：fd に秘密を書いて閉じ、返す handle の道に `Response` を送る。
    #[cfg(target_os = "linux")]
    fn fake_secret_portal(response: u32) -> zbus::blocking::Connection {
        use std::collections::HashMap;
        use std::os::unix::net::UnixStream;
        use zbus::zvariant::{OwnedFd, OwnedObjectPath, OwnedValue};
        struct FakeSecret {
            response: u32,
        }
        #[zbus::interface(name = "org.freedesktop.portal.Secret")]
        impl FakeSecret {
            async fn retrieve_secret(
                &self,
                #[zbus(connection)] conn: &zbus::Connection,
                fd: OwnedFd,
                options: HashMap<String, OwnedValue>,
            ) -> zbus::fdo::Result<OwnedObjectPath> {
                let token = options
                    .get("handle_token")
                    .and_then(|v| String::try_from(v.clone()).ok())
                    .unwrap_or_default();
                let handle = OwnedObjectPath::try_from(format!(
                    "/org/freedesktop/portal/desktop/request/peer/{token}"
                ))
                .unwrap();
                let mut f = std::fs::File::from(std::os::fd::OwnedFd::from(fd));
                std::io::Write::write_all(&mut f, b"app-master-secret").unwrap();
                drop(f);
                let results: HashMap<&str, zbus::zvariant::Value<'_>> =
                    [("token", zbus::zvariant::Value::from("t-1"))]
                        .into_iter()
                        .collect();
                conn.emit_signal(
                    None::<()>,
                    handle.as_str(),
                    "org.freedesktop.portal.Request",
                    "Response",
                    &(self.response, results),
                )
                .await
                .unwrap();
                Ok(handle)
            }
        }
        let (a, b) = UnixStream::pair().unwrap();
        let guid = zbus::Guid::generate();
        let server = std::thread::spawn(move || {
            zbus::blocking::connection::Builder::async_io_unix_stream(b)
                .server(guid)
                .unwrap()
                .p2p()
                .serve_at("/org/freedesktop/portal/desktop", FakeSecret { response })
                .unwrap()
                .build()
                .unwrap()
        });
        let client = zbus::blocking::connection::Builder::async_io_unix_stream(a)
            .p2p()
            .build()
            .unwrap();
        // 繋ぎの片方を試験の間だけ生かす（落とすと繋ぎが切れる）
        std::mem::forget(server.join().unwrap());
        client
    }

    /// Secret の portal の秘密は fd から読み、`results` の `token` も返す（段1設計 決め43）。答えが0でなければ AUT-002。
    #[cfg(target_os = "linux")]
    #[test]
    fn portal_secret_is_read_from_the_fd() {
        use std::time::Duration;
        let conn = fake_secret_portal(0);
        let (secret, token) =
            crate::portal_secret::retrieve(&conn, Some("t-0"), Duration::from_secs(5)).unwrap();
        assert_eq!(secret.as_slice(), b"app-master-secret");
        assert_eq!(token.as_deref(), Some("t-1"));
        let conn = fake_secret_portal(1);
        assert_eq!(
            crate::portal_secret::retrieve(&conn, None, Duration::from_secs(5)).unwrap_err(),
            crate::aut(2),
            "利用者が断った（答え1）"
        );
    }

    /// OS の鍵保管の口（keyring の Windows・macOS の店）で書く・読む・消す。Windows は保存の種類が Local（第2章 7.5）。
    /// 本物の鍵保管に触るので既定では流さず、CI の pixels の job の Windows・macOS の段で `--ignored` で流す（段1設計
    /// 決め44）。
    #[test]
    #[ignore = "OS の本物の鍵保管に触る（CI の Windows・macOS の段で流す）"]
    fn os_keystore_round_trip_on_this_os() {
        use crate::keystore::{OsStore, SecretStore};
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let service = format!(
            "jp.nrsd.c2pa4cosplayer.ci-{}",
            core_common::hash::hex(&nonce)
        );
        let store = OsStore::new(&service);
        assert!(OsStore::available(), "OS の鍵保管が使える");
        store.set("probe", b"value").unwrap();
        assert_eq!(
            store.get("probe").unwrap().as_deref().map(|v| v.as_slice()),
            Some(&b"value"[..])
        );
        #[cfg(windows)]
        {
            let m = std::collections::HashMap::from([("persistence", "Local")]);
            let e = keyring_core::Entry::new_with_modifiers(&service, "probe", &m).unwrap();
            let attrs = e.get_attributes().unwrap();
            assert_eq!(
                attrs.get("persistence").map(|p| p.to_ascii_lowercase()),
                Some("local".to_string()),
                "保存の種類は「この PC」"
            );
        }
        store.delete("probe").unwrap();
        assert!(store.get("probe").unwrap().is_none(), "消した後は無い");
    }

    /// OS の鍵保管の service は構成から受ける（段1設計 決め20）。本人のアプリの既定は今までの値のまま
    /// （名を変えると今ある鍵が読めなくなる）。OS の鍵保管そのものはこの機械の試験では開かない。
    #[test]
    fn os_store_uses_the_given_service() {
        use crate::keystore::OsStore;
        assert_eq!(crate::DEFAULT_KEYSTORE_SERVICE, "jp.nrsd.c2pa4cosplayer");
        let s = OsStore::new("jp.nrsd.c2pa4cosplayer.successor.ab12");
        assert_eq!(s.service(), "jp.nrsd.c2pa4cosplayer.successor.ab12");
    }

    /// 段1設計 決め40（(29a)。第2章 8 の1行目、7.5）：OS の鍵保管に書けない初回は、署名の情報を作る前に合言葉のファイルへ
    /// 替えられ、替えた後は合言葉の欄の道（`FileUnset` → `create`）で作れる。OS の鍵保管でない時は AUT-018。
    #[test]
    fn switch_to_file_after_the_os_store_fails() {
        /// 読めば空、書けば AUT-001 の OS の鍵保管の代わり（保管が錠のままで確かめの窓が出ない机）。
        struct Unwritable;
        impl crate::keystore::SecretStore for Unwritable {
            fn get(&self, _: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, Event> {
                Ok(None)
            }
            fn set(&self, _: &str, _: &[u8]) -> Result<(), Event> {
                Err(Event::new(Category::AUT, 1))
            }
            fn delete(&self, _: &str) -> Result<(), Event> {
                Ok(())
            }
            fn names(&self) -> Result<Vec<String>, Event> {
                Ok(vec![])
            }
        }
        let root = tempdir();
        let paths = paths_in(&root);
        let data = paths.data_dir().to_path_buf();
        let clock = Clock::open_for_test(&paths.state_dir());
        let ks = Arc::new(Keystore::with_store(
            Box::new(Unwritable),
            KeystoreStatus::Os,
        ));
        let id = IdentityStore::open(
            paths,
            ks.clone(),
            Arc::new(Schema::new()),
            ClockSource::Own(clock),
        )
        .unwrap();
        let n = normalized("あや", &["https://x.com/aya"]);
        assert!(is(&id.create(&n).unwrap_err(), Category::AUT, 1));
        assert_eq!(
            ks.switch_to_file(FileStore::new(&data)).unwrap(),
            KeystoreStatus::FileUnset
        );
        ks.create("correct horse battery staple!").unwrap();
        id.create(&n).unwrap();
        assert!(data.join("keystore/key.age").exists());
        // 2度目（今は合言葉のファイル）と記憶の鍵保管は替えない
        assert!(is(
            &ks.switch_to_file(FileStore::new(&data)).unwrap_err(),
            Category::AUT,
            18
        ));
        assert!(is(
            &Keystore::memory()
                .switch_to_file(FileStore::new(&tempdir()))
                .unwrap_err(),
            Category::AUT,
            18
        ));
    }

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

    /// 重なった一括（書き出しと事件の登録）：後の方の終わりで先の方の保持を消さない（第2章 7.6。段2設計 V4）。
    #[test]
    fn overlapping_batches_keep_the_first_hold() {
        let ks = Keystore::memory();
        ks.set_signing_key(b"a").unwrap();
        ks.begin_batch().unwrap();
        ks.set_signing_key(b"b").unwrap();
        ks.begin_batch().unwrap();
        ks.end_batch();
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"a");
        ks.end_batch();
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"b");
        ks.end_batch(); // 保持が無い時は何もしない
        assert_eq!(ks.with_signing_key(|k| Ok(k.to_vec())).unwrap(), b"b");
    }

    /// 合言葉のファイル（Secret Service の無い Linux。AUT-004）。
    #[test]
    fn file_store_refuses_excessive_work_as_unreadable() {
        // 解除の scrypt の強さの上限は決まった 2^22（段1設計 決め38。age の既定は作った時に測った速さに4を足した上限で、
        // 機械が混むと正しい合言葉でも断る）。上限を超える見出しは本アプリが書いた物でないので AUT-002（鍵保管から読めない）
        let root = tempdir();
        let ks = Keystore::file(FileStore::new(&root));
        ks.create("correct horse battery staple!").unwrap();
        ks.set_root_key(b"root").unwrap();
        let path = root.join("keystore/key.age");
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        let line = text
            .lines()
            .find(|l| l.starts_with("-> scrypt "))
            .expect("scrypt の見出し")
            .to_string();
        let mut parts: Vec<&str> = line.split(' ').collect();
        let last = parts.len() - 1;
        parts[last] = "30";
        let bytes = std::fs::read(&path).unwrap();
        let edited = {
            let s = bytes.clone();
            let at = s
                .windows(line.len())
                .position(|w| w == line.as_bytes())
                .unwrap();
            let mut out = s[..at].to_vec();
            out.extend_from_slice(parts.join(" ").as_bytes());
            out.extend_from_slice(&s[at + line.len()..]);
            out
        };
        std::fs::write(&path, edited).unwrap();
        let locked = Keystore::file(FileStore::new(&root));
        assert!(
            is(
                &locked.unlock("correct horse battery staple!").unwrap_err(),
                Category::AUT,
                2
            ),
            "強さが上限を超える鍵のファイルは読めない物"
        );
    }

    #[test]
    fn file_store_uses_age_and_rejects_wrong_passphrase() {
        let root = tempdir();
        let fs = FileStore::new(&root);
        assert!(is(&fs.unlock_err_probe(), Category::AUT, 4));
        let ks = Keystore::file(fs);
        // ファイルがまだ無い：初回は合言葉を決める（段1設計 決め17。G03 の `file_unset`）
        assert_eq!(ks.status(), KeystoreStatus::FileUnset);
        assert_eq!(
            serde_json::to_value(ks.status()).unwrap(),
            serde_json::json!("file_unset")
        );
        assert!(is(&ks.set_root_key(b"x").unwrap_err(), Category::AUT, 4));
        assert!(
            is(
                &ks.unlock("correct horse battery staple!").unwrap_err(),
                Category::AUT,
                2
            ),
            "無いファイルは解除できない（鍵がない）"
        );
        ks.create("correct horse battery staple!").unwrap();
        assert_eq!(ks.status(), KeystoreStatus::FileUnlocked);
        assert!(
            !root.join("keystore/key.age").exists(),
            "最初の鍵の書き込みまでファイルを作らない"
        );
        assert!(is(
            &Keystore::memory().unlock("x").unwrap_err(),
            Category::AUT,
            4
        ));
        ks.set_root_key(b"root-pkcs8").unwrap();
        // 鍵のファイルは控えに丸ごと入る `identity/` の外（段1設計 決め33。第8章 2.1）
        assert!(!root.join("identity/key.age").exists());
        let bytes = std::fs::read(root.join("keystore/key.age")).unwrap();
        assert!(bytes.starts_with(b"age-encryption.org/v1"));
        assert!(!bytes.windows(10).any(|w| w == b"root-pkcs8"));
        let again = FileStore::new(&root);
        assert_eq!(
            Keystore::file(FileStore::new(&root)).status(),
            KeystoreStatus::FileLocked
        );
        assert!(is(&again.unlock("wrong").unwrap_err(), Category::AUT, 4));
        // 有るファイルに `create` しても上書きしない（違う合言葉は AUT-004）
        assert!(is(
            &again.create("another passphrase!!").unwrap_err(),
            Category::AUT,
            4
        ));
        again.unlock("correct horse battery staple!").unwrap();
        assert_eq!(again.get_raw("root-key").unwrap().as_slice(), b"root-pkcs8");
        again.lock();
        assert!(is(&again.get_raw_err("root-key"), Category::AUT, 4));
    }

    const PP: &str = "correct horse battery staple!";

    /// 端末の番号は合言葉の前（初回の記憶の鍵）と施錠の時（公開鍵のファイル）にも取れ、解除の前後で同じ
    /// （段1設計 決め34〜36）。
    #[test]
    fn device_id_before_and_after_unlock() {
        let root = tempdir();
        let key_file = root.join("keystore/key.age");
        let pub_file = root.join("keystore/device.pub");
        let ks = Keystore::file(FileStore::new(&root));
        assert_eq!(ks.status(), KeystoreStatus::FileUnset);
        let first = ks.device_id().expect("合言葉の前でも端末の番号が取れる");
        assert_eq!(ks.device_id().unwrap(), first);
        assert!(
            !key_file.exists() && !pub_file.exists(),
            "合言葉の前は何も書かない"
        );
        ks.create(PP).unwrap();
        assert!(key_file.exists(), "合言葉を決めた時に端末の鍵を書く");
        let pk = std::fs::read(&pub_file).unwrap();
        assert_eq!(
            pk.as_slice(),
            ks.device_key()
                .unwrap()
                .verifying_key()
                .to_bytes()
                .as_slice()
        );
        assert_eq!(ks.device_id().unwrap(), first);
        // 次の起動（施錠）：公開鍵のファイルから同じ番号。解除の後も同じ
        let locked = Keystore::file(FileStore::new(&root));
        assert_eq!(locked.status(), KeystoreStatus::FileLocked);
        assert_eq!(locked.device_id().unwrap(), first);
        locked.unlock(PP).unwrap();
        assert_eq!(locked.device_id().unwrap(), first);
        // 公開鍵のファイルが無い施錠：解除まで分からない（AUT-004）。解除でファイルが書き直る
        std::fs::remove_file(&pub_file).unwrap();
        let bare = Keystore::file(FileStore::new(&root));
        assert!(is(&bare.device_id().unwrap_err(), Category::AUT, 4));
        bare.unlock(PP).unwrap();
        assert_eq!(bare.device_id().unwrap(), first);
        assert_eq!(std::fs::read(&pub_file).unwrap(), pk);
    }

    /// 公開鍵のファイルは形を確かめ、解除で秘密鍵に合わせて直す（決め34・35）。
    #[test]
    fn device_public_file_is_checked_and_healed() {
        let root = tempdir();
        let pub_file = root.join("keystore/device.pub");
        let ks = Keystore::file(FileStore::new(&root));
        let real = ks.device_id().unwrap();
        ks.create(PP).unwrap();
        let real_pk = std::fs::read(&pub_file).unwrap();
        // 別の正しい公開鍵：施錠ではその番号（確かめは解除の時）。解除で本当の番号に替わり、ファイルも直る
        let other = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32])
            .verifying_key()
            .to_bytes();
        std::fs::write(&pub_file, other).unwrap();
        let locked = Keystore::file(FileStore::new(&root));
        assert_eq!(
            locked.device_id().unwrap(),
            core_common::ids::DeviceId::from_pubkey(&other)
        );
        locked.unlock(PP).unwrap();
        assert_eq!(locked.device_id().unwrap(), real);
        assert_eq!(std::fs::read(&pub_file).unwrap(), real_pk);
        // 長さの違う物と、曲線の上に無い32バイトは、無い物と同じ（AUT-004）
        let off_curve = (0u8..=255)
            .map(|i| {
                let mut b = [0u8; 32];
                b[0] = i;
                b
            })
            .find(|b| ed25519_dalek::VerifyingKey::from_bytes(b).is_err())
            .expect("an encoding that is not on the curve");
        for bad in [real_pk[..31].to_vec(), off_curve.to_vec()] {
            std::fs::write(&pub_file, &bad).unwrap();
            let k = Keystore::file(FileStore::new(&root));
            assert!(is(&k.device_id().unwrap_err(), Category::AUT, 4));
        }
    }

    /// 消去は公開鍵のファイルと記憶の番号も消す（決め35 (e)）。
    #[test]
    fn wipe_removes_device_file() {
        let root = tempdir();
        let pub_file = root.join("keystore/device.pub");
        let ks = Keystore::file(FileStore::new(&root));
        let before = ks.device_id().unwrap();
        ks.create(PP).unwrap();
        assert!(pub_file.exists());
        ks.wipe_keys().unwrap();
        assert!(!pub_file.exists(), "消去で公開鍵のファイルも消す");
        assert_ne!(ks.device_id().unwrap(), before, "消去の後は新しい端末の鍵");
    }

    /// OS の鍵保管の道の代わり（試験に Secret Service が無い）：公開鍵のファイルの置き場を足すと、最初の
    /// `device_id` で書く（決め34）。
    #[test]
    fn memory_keystore_with_device_file_writes_it() {
        let root = tempdir();
        let p = crate::keystore::device_file(&root);
        assert_eq!(p, root.join("keystore/device.pub"));
        let ks = Keystore::memory().with_device_file(p.clone());
        let id = ks.device_id().unwrap();
        let pk: [u8; 32] = std::fs::read(&p).unwrap().as_slice().try_into().unwrap();
        assert_eq!(pk, ks.device_key().unwrap().verifying_key().to_bytes());
        assert_eq!(core_common::ids::DeviceId::from_pubkey(&pk), id);
    }

    /// 番号が取れない時、連鎖の署名の口は鍵保管の誤りを返し（決め37）、失敗を返せない口は今のままゼロ。
    #[test]
    fn signer_try_device_id_reports_keystore_error() {
        use core_store::jws::RecordSigner;
        let root = tempdir();
        let ks = Keystore::file(FileStore::new(&root));
        ks.device_id().unwrap();
        ks.create(PP).unwrap();
        std::fs::remove_file(root.join("keystore/device.pub")).unwrap();
        let locked = Arc::new(Keystore::file(FileStore::new(&root)));
        let signer = crate::signer::IdentitySigner::new(locked, Default::default());
        assert!(is(&signer.try_device_id().unwrap_err(), Category::AUT, 4));
        assert_eq!(
            signer.device_id(),
            core_common::ids::DeviceId::from_pubkey(&[0; 32])
        );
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
        st.draft_save(&IdentityInput::default()).unwrap();
        assert!(st.current().is_none());
        let id = st
            .create(&normalized("花子", &["https://x.com/hanako"]))
            .unwrap();
        assert_eq!(id.handle, "花子");
        assert!(id.notice_code.display().starts_with("NRSD-"));
        assert_eq!(id.notice_code.display().len(), 28);
        assert_eq!(id.accounts.len(), 1);
        assert!(st.draft_load().is_none());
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
        // 署名の時刻は今の時計の秒（段1設計 決め41。第1章 8.3 の `iat`）
        let now = core_common::clock::now().unix_timestamp();
        assert!((header.iat - now).abs() < 600, "{} {now}", header.iat);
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

    /// 決め19：作り直しの宣言（第2章 3.6）。古い鍵の連なりで本文を含む JWS、本文は前後のルート、端末の番号を
    /// 含まない。2回作り直すと全端末の履歴から2つ。
    #[test]
    fn rotate_root_writes_a_transition_statement_signed_by_the_old_key() {
        use base64::Engine as _;
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let b64s = base64::engine::general_purpose::STANDARD;
        let root = tempdir();
        let st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        assert!(st.root_transitions().is_empty());
        let b = st.rotate_root(RotateReason::TwentyYears).unwrap();
        let ts = st.root_transitions();
        assert_eq!(ts.len(), 1);
        let payload = url.decode(ts[0]["payload"].as_str().unwrap()).unwrap();
        let jws = core_store::jws::Jws {
            protected: ts[0]["protected"].as_str().unwrap().to_string(),
            signature: ts[0]["signature"].as_str().unwrap().to_string(),
        };
        let header = core_store::jws::verify(&jws, &payload).unwrap();
        let x5c = core_store::jws::x5c_der(&header).unwrap();
        assert_eq!(x5c[0], a.signing_cert, "古い署名用の証明書");
        assert_eq!(x5c[1], a.root_cert, "古いルート");
        let body: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        Schema::new()
            .validate(crate::identity::SCHEMA_ROOT_TRANSITION, &body)
            .unwrap();
        assert_eq!(
            payload,
            core_store::jcs::canonicalize(&body).unwrap(),
            "本文は JCS（第1章 8.3）"
        );
        assert_eq!(
            b64s.decode(body["before"].as_str().unwrap()).unwrap(),
            a.root_cert
        );
        assert_eq!(
            b64s.decode(body["after"].as_str().unwrap()).unwrap(),
            b.root_cert
        );
        assert_eq!(body["reason"], "twenty_years");
        let text = String::from_utf8(payload).unwrap();
        assert!(
            !text.contains(&st.signer().device_id().display()) && !text.contains("device"),
            "端末の番号を含まない（第13章 T-26）"
        );
        let c = st.rotate_root(RotateReason::SuspectedLeak).unwrap();
        let ts = st.root_transitions();
        assert_eq!(ts.len(), 2);
        let last: serde_json::Value =
            serde_json::from_slice(&url.decode(ts[1]["payload"].as_str().unwrap()).unwrap())
                .unwrap();
        assert_eq!(
            b64s.decode(last["before"].as_str().unwrap()).unwrap(),
            b.root_cert
        );
        assert_eq!(
            b64s.decode(last["after"].as_str().unwrap()).unwrap(),
            c.root_cert
        );
        assert_eq!(last["reason"], "suspected_leak");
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
        // 延ばしは `epoch` の行（利用者の変更の `cert` と分ける。段1設計 決め25）
        assert_eq!(st.history().unwrap().last().unwrap().field, "epoch");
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

    // 2026-12-09 の通しの段2設計（V1〜V6、T3、決め16〜18）。V1・V2・V3・T3・決め16 の5つは、直す前のコードで落ちることを確かめた。

    /// プロフィールが読めなくても、前の鍵・証明書が残っていれば作らない（AUT-012。段2設計 V2）。
    #[test]
    fn create_refuses_when_previous_identity_remains() {
        let root = tempdir();
        let st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        let d = st.chain().paths().data_dir().join("identity");
        std::fs::write(d.join("profile.json"), b"{").unwrap();
        assert!(st.current().is_none(), "読めないプロフィールは無いもの");
        assert!(d.join("profile.json.bad").exists());
        let e = st.create(&normalized("別の人", &[])).unwrap_err();
        assert!(is(&e, Category::AUT, 12), "{e:?}");
        assert_eq!(std::fs::read(d.join("root.der")).unwrap(), a.root_cert);
        let rk = st
            .signer()
            .keystore
            .get_secret(crate::ITEM_ROOT_KEY)
            .unwrap();
        assert!(rk.is_some(), "今の鍵を上書きも削除もしない");
    }

    /// 過去のルートが書けなければ作り直さない（第2章 3.6。段2設計 V3）。
    #[test]
    fn rotate_failure_on_past_roots_keeps_old_root() {
        let root = tempdir();
        let st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        let d = st.chain().paths().data_dir().join("identity");
        std::fs::remove_dir_all(d.join("past_roots")).unwrap();
        std::fs::write(d.join("past_roots"), b"not a dir").unwrap();
        let e = st.rotate_root(RotateReason::TwentyYears).unwrap_err();
        assert!(is(&e, Category::STO, 6), "{e:?}");
        assert_eq!(
            std::fs::read(d.join("root.der")).unwrap(),
            a.root_cert,
            "切り替わらない"
        );
        assert!(
            st.history().unwrap().iter().all(|c| c.field != "root"),
            "行は積まない"
        );
    }

    /// `fail` の間は端末の鍵の他の書き込みを AUT-001 で断る鍵保管。
    struct Flaky {
        inner: crate::keystore::MemoryStore,
        fail: Arc<std::sync::atomic::AtomicBool>,
    }
    impl crate::keystore::SecretStore for Flaky {
        fn get(&self, n: &str) -> Result<Option<zeroize::Zeroizing<Vec<u8>>>, Event> {
            self.inner.get(n)
        }
        fn set(&self, n: &str, v: &[u8]) -> Result<(), Event> {
            if self.fail.load(std::sync::atomic::Ordering::SeqCst) && n != crate::ITEM_DEVICE_KEY {
                return Err(Event::new(Category::AUT, 1));
            }
            self.inner.set(n, v)
        }
        fn delete(&self, n: &str) -> Result<(), Event> {
            self.inner.delete(n)
        }
        fn names(&self) -> Result<Vec<String>, Event> {
            self.inner.names()
        }
    }

    /// 鍵保管の書き込みを断る実体で開く。
    fn flaky_store(root: &Path) -> (IdentityStore, Arc<std::sync::atomic::AtomicBool>) {
        let paths = paths_in(root);
        let clock = Clock::open_for_test(&paths.state_dir());
        let fail = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let ks = Keystore::with_store(
            Box::new(Flaky {
                inner: Default::default(),
                fail: fail.clone(),
            }),
            KeystoreStatus::Memory,
        );
        let st = IdentityStore::open(
            paths,
            Arc::new(ks),
            Arc::new(Schema::new()),
            ClockSource::Own(clock),
        )
        .unwrap();
        (st, fail)
    }

    /// 鍵保管が断れば作り直しを前に戻し、`root` の行を積まない（段2設計 V3・内側5）。
    #[test]
    fn rotate_failure_on_keystore_rolls_back() {
        let root = tempdir();
        let (st, fail) = flaky_store(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let e = st.rotate_root(RotateReason::TwentyYears).unwrap_err();
        assert!(is(&e, Category::AUT, 1), "{e:?}");
        fail.store(false, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(st.current().unwrap().notice_code, a.notice_code);
        assert!(
            st.history().unwrap().iter().all(|c| c.field != "root"),
            "行は積まない"
        );
        assert!(st.past_roots().is_empty(), "書いた過去のルートは消す（T2）");
        // 戻した後も今の鍵と連なりで署名でき、作り直しもできる
        let jws = st.signer().sign(b"p").unwrap();
        core_store::jws::verify(&jws, b"p").unwrap();
        let b = st.rotate_root(RotateReason::TwentyYears).unwrap();
        assert_ne!(a.notice_code, b.notice_code);
    }

    /// 鍵保管に書けない初回は AUT-001。作りかけを消し、もう一度作れる（台帳 AUT-001。段2設計 内側4）。
    #[test]
    fn create_keystore_failure_is_aut_001_and_rolls_back() {
        let root = tempdir();
        let (st, fail) = flaky_store(&root);
        fail.store(true, std::sync::atomic::Ordering::SeqCst);
        let e = st.create(&normalized("花子", &[])).unwrap_err();
        assert!(is(&e, Category::AUT, 1), "{e:?}");
        fail.store(false, std::sync::atomic::Ordering::SeqCst);
        assert!(!st.signer().keystore.has_keys().unwrap());
        let d = st.chain().paths().data_dir().join("identity");
        assert!(!d.join("root.der").exists());
        // 証明書の書き込みの失敗（STO-006）でも鍵を消して戻す
        std::fs::remove_dir_all(&d).unwrap();
        std::fs::write(&d, b"not a dir").unwrap();
        let e = st.create(&normalized("花子", &[])).unwrap_err();
        assert!(is(&e, Category::STO, 6), "{e:?}");
        assert!(st
            .signer()
            .keystore
            .get_secret(crate::ITEM_ROOT_KEY)
            .unwrap()
            .is_none());
        std::fs::remove_file(&d).unwrap();
        st.create(&normalized("花子", &[])).unwrap();
    }

    /// 証明書の書き込みの失敗は STO-006 で、行は積まない（段2設計 V1・内側5）。
    #[test]
    fn der_write_failure_is_sto_006_without_rows() {
        let root = tempdir();
        let st = store_in(&root);
        st.create(&normalized("花子", &[])).unwrap();
        let d = st.chain().paths().data_dir().join("identity");
        std::fs::remove_file(d.join("signing.der")).unwrap();
        std::fs::create_dir(d.join("signing.der")).unwrap();
        let e = st.update_profile(&normalized("花子2", &[])).unwrap_err();
        assert!(is(&e, Category::STO, 6), "{e:?}");
        assert!(st.history().unwrap().is_empty(), "行は積まない");
    }

    /// epoch.json が読めなくても、個人のルートの notAfter の40年前から数える（段2設計 T3・内側13）。
    #[test]
    fn unreadable_epoch_counts_from_root() {
        let root = tempdir();
        let mut st = store_in(&root);
        st.create(&normalized("花子", &[])).unwrap();
        let file = st.chain().paths().data_dir().join("identity/epoch.json");
        std::fs::write(&file, b"{").unwrap();
        st.set_clock(at_20y);
        assert_eq!(st.expiry_status(), ExpiryStatus::Stop20);
        st.set_clock(at_19y);
        assert_eq!(st.expiry_status(), ExpiryStatus::Warn19);
        // 初めての時刻証明は epoch.json が無くても記録して延ばせる
        st.set_clock(OffsetDateTime::now_utc);
        st.set_epoch(date!(2026 - 12 - 01)).unwrap();
        assert_eq!(
            st.epoch_info().unwrap().first_timestamp_date.as_deref(),
            Some("2026-12-01")
        );
    }

    /// 読み取り専用（第9章 4.4）にする：記録の移行を失敗させる（core-store の試験と同じ道）。
    /// `identity/epoch.json`（`nrsd.epoch/1`）が要る。
    pub(super) fn make_read_only(st: &IdentityStore) {
        let schema = st.chain().schema();
        schema.register_migration(
            "nrsd.epoch",
            1,
            2,
            Box::new(|v| Ok(serde_json::json!({"schema": "nrsd.epoch/2", "broken": v}))),
        );
        let e = schema.migrate_all(st.chain().paths(), "0.0.0").unwrap_err();
        assert!(is(&e, Category::STO, 13), "{e:?}");
        assert!(!schema.writable());
    }
    /// フォルダーの下のファイルの名とバイト列（書かなかったことの確かめ）。
    pub(super) fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        let mut stack = vec![dir.to_path_buf()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else {
                    out.push((p.clone(), std::fs::read(&p).unwrap()));
                }
            }
        }
        out.sort();
        out
    }

    /// 読み取り専用の間は、作る・直す・作り直す・時刻証明の起点・過去のルート・下書きを STO-013 で断り、何も書かない
    /// （段1設計 決め16。第9章 4.4）。
    #[test]
    fn read_only_refuses_every_identity_write() {
        let root = tempdir();
        let st = store_in(&root);
        st.create(&normalized("花子", &[])).unwrap();
        make_read_only(&st);
        let data = st.chain().paths().data_dir().to_path_buf();
        let before = snapshot(&data);
        let sto13 = |r: Result<(), Event>| {
            let e = r.unwrap_err();
            assert!(is(&e, Category::STO, 13), "{e:?}");
        };
        sto13(st.update_profile(&normalized("花子2", &[])).map(|_| ()));
        sto13(st.rotate_root(RotateReason::TwentyYears).map(|_| ()));
        sto13(st.set_epoch(date!(2026 - 12 - 01)));
        sto13(st.draft_save(&IdentityInput::default()));
        use base64::Engine as _;
        sto13(st.add_past_root(&crate::identity::PastRoot {
            schema: crate::identity::SCHEMA_PAST_ROOT.into(),
            cert: base64::engine::general_purpose::STANDARD.encode(cert_without_ski()),
            notice_code: "NRSD-00000-00000-00000-00000".into(),
            period_start: "2026-01-01T00:00:00Z".into(),
            period_end: "2026-02-01T00:00:00Z".into(),
            reason: RotateReason::LostWithoutBackup,
            suspected_leak: false,
            unverifiable: true,
        }));
        assert_eq!(snapshot(&data), before, "何も書かない");
        // 初回の作成も（epoch.json だけを置いた別の場所で）
        let root2 = tempdir();
        let st2 = store_in(&root2);
        let d2 = st2.chain().paths().data_dir().join("identity");
        std::fs::write(
            d2.join("epoch.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema": "nrsd.epoch/1",
                "first_timestamp_date": null,
                "root_created_at": "2026-01-01T00:00:00Z"
            }))
            .unwrap(),
        )
        .unwrap();
        make_read_only(&st2);
        sto13(st2.create(&normalized("花子", &[])).map(|_| ()));
        assert!(!d2.join("root.der").exists());
        assert!(!st2.signer().keystore.has_keys().unwrap());
    }

    /// SKI の拡張の無い証明書（rcgen は `IsCa::NoCa` の時に SKI を書かない）。
    pub(super) fn cert_without_ski() -> Vec<u8> {
        let kp = rcgen::KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256).unwrap();
        let mut p = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        p.is_ca = rcgen::IsCa::NoCa;
        p.self_signed(&kp).unwrap().der().to_vec()
    }

    /// SKI の無い過去のルートは方法1の SKI を名にし、2つ入れても重ならない（段2設計 V6）。
    #[test]
    fn past_roots_without_ski_do_not_overwrite_each_other() {
        let root = tempdir();
        let st = store_in(&root);
        use base64::Engine as _;
        for i in 0..2 {
            let der = cert_without_ski();
            assert!(certs::inspect(&der).unwrap().ski.is_none());
            st.add_past_root(&crate::identity::PastRoot {
                schema: crate::identity::SCHEMA_PAST_ROOT.into(),
                cert: base64::engine::general_purpose::STANDARD.encode(&der),
                notice_code: "NRSD-00000-00000-00000-00000".into(),
                period_start: format!("2026-0{}-01T00:00:00Z", i + 1),
                period_end: "2026-03-01T00:00:00Z".into(),
                reason: RotateReason::LostWithoutBackup,
                suspected_leak: false,
                unverifiable: true,
            })
            .unwrap();
        }
        assert_eq!(st.past_roots().len(), 2);
    }

    /// 一括の間に作り直しても、連鎖の行は一括の始めの鍵と連なりで署名され検証に通る（第2章 7.6。段2設計 V4・T1）。
    #[test]
    fn batch_keeps_key_and_chain_across_rotation() {
        use base64::Engine as _;
        let root = tempdir();
        let st = store_in(&root);
        let a = st.create(&normalized("花子", &[])).unwrap();
        let ks = st.signer().keystore.clone();
        ks.begin_batch().unwrap();
        let b = st.rotate_root(RotateReason::TwentyYears).unwrap();
        let x5c_root = |jws: &core_store::jws::Jws| {
            let h = core_store::jws::verify(jws, b"p").unwrap();
            base64::engine::general_purpose::STANDARD
                .decode(&h.x5c[1])
                .unwrap()
        };
        assert_eq!(x5c_root(&st.signer().sign(b"p").unwrap()), a.root_cert);
        ks.end_batch();
        assert_eq!(x5c_root(&st.signer().sign(b"p").unwrap()), b.root_cert);
        // 作り直しの `root` の行は、切り替える前の鍵と連なり
        let stream = format!("identity/history/{}", st.signer().device_id().display());
        let row = st.chain().read(&stream).unwrap().rows.pop().unwrap();
        assert_eq!(row.body["field"], "root");
        let hdr = row.sig.header().unwrap();
        assert_eq!(
            base64::engine::general_purpose::STANDARD
                .decode(&hdr.x5c[1])
                .unwrap(),
            a.root_cert
        );
    }
}

pub mod grants_tests {
    use super::*;

    /// 発行者・撮影の名前・撮影日に合い、取り消されていない承認書（`fits` と `is_revoked` を組んだ物。
    /// app-client の選べる承認書と前の確かめと同じ組み。段2設計 2026-12-10 の実装の監査 KA4）。
    trait ActiveFor {
        fn active_for(
            &self,
            issuer: &str,
            shoot: &str,
            shot: Option<time::Date>,
        ) -> Vec<crate::grants::Document>;
    }
    impl ActiveFor for Grants<'_> {
        fn active_for(
            &self,
            issuer: &str,
            shoot: &str,
            shot: Option<time::Date>,
        ) -> Vec<crate::grants::Document> {
            self.list()
                .into_iter()
                .filter(|d| !self.is_revoked(&d.id) && self.fits(&d.id, issuer, shoot, shot))
                .collect()
        }
    }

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
    /// 個人のルートの指紋の16進（`fits` の発行者。段1設計 決め23）。
    fn root_fp(st: &IdentityStore) -> String {
        core_common::hash::hex(
            &core_store::jws::root_fingerprint(&st.current().unwrap().root_cert).unwrap(),
        )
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
        let r = gb.import(&bytes).unwrap();
        assert!(matches!(r, ImportResult::Imported(_)), "{r:?}");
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
        // 承認書の今日は端末の地方時の暦の日（段2設計 JB4。UTC の日では日本の0時〜9時に既定の期限の始まりの前になる）
        let today = core_common::clock::local_today();
        assert_eq!(
            gb.active_for(&root_fp(&a), "  summer shoot ", Some(today))
                .len(),
            1
        );
        assert!(gb
            .active_for(&root_fp(&a), "Winter", Some(today))
            .is_empty());
        assert!(gb
            .active_for(&root_fp(&b), "Summer Shoot", Some(today))
            .is_empty());
        // 発行者が後で延ばしても（同じ鍵、別の証明書）同じ発行者として合う（段1設計 決め23）
        let before_ext = a.current().unwrap().root_cert;
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        assert_ne!(a.current().unwrap().root_cert, before_ext);
        assert_eq!(
            gb.active_for(&root_fp(&a), "Summer Shoot", Some(today))
                .len(),
            1,
            "active_for_matches_extended_issuer_roots"
        );
        // 取り消し：取り込むと以後は使えない
        let rev = ga.create_revoke(&doc.id, "終わり").unwrap();
        assert!(matches!(
            gb.import(&serde_json::to_vec(&rev).unwrap()).unwrap(),
            ImportResult::Imported(_)
        ));
        assert!(gb.is_revoked(&doc.id));
        assert!(gb
            .active_for(&root_fp(&a), "Summer Shoot", Some(today))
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
        core_common::hash::hex(&core_common::hash::sha256(bytes))
    }

    /// 発行した側と取り込んだ側の書類のファイルは同じバイト列で、どちらもハッシュから引ける（第2章 5.1 の承認書の
    /// ハッシュ。段1設計 決め18）。
    #[test]
    fn issued_and_imported_files_are_the_same_bytes() {
        let (ra, a, rb, b) = two();
        let all = Scope {
            all: true,
            ..Default::default()
        };
        let doc = Grants::new(&a)
            .create_grant(&to(&b), all, None, "文", None)
            .unwrap();
        let name = format!("grant-{}.nrsdgrant", doc.id);
        let issued = std::fs::read(ra.join("data/approvals/docs").join(&name)).unwrap();
        let r = Grants::new(&b).import(&issued).unwrap();
        assert!(matches!(r, ImportResult::Imported(_)), "{r:?}");
        let imported = std::fs::read(rb.join("data/approvals/docs").join(&name)).unwrap();
        assert_eq!(issued, imported);
        let h = core_hash_hex(&issued);
        assert_eq!(Grants::new(&a).by_hash(&h).unwrap().id, doc.id);
        assert_eq!(Grants::new(&b).by_hash(&h).unwrap().id, doc.id);
    }

    /// 読み取り専用の間は書類を作らず取り込まず、何も書かない（段1設計 決め16）。
    #[test]
    fn read_only_refuses_grant_writes() {
        let (ra, a, _rb, b) = two();
        let all = || Scope {
            all: true,
            ..Default::default()
        };
        let from_b = Grants::new(&b)
            .create_grant(&to(&a), all(), None, "文", None)
            .unwrap();
        let bytes = serde_json::to_vec(&from_b).unwrap();
        super::identity_tests::make_read_only(&a);
        let data = ra.join("data");
        let before = super::identity_tests::snapshot(&data);
        let ga = Grants::new(&a);
        let e = ga
            .create_grant(&to(&b), all(), None, "x", None)
            .unwrap_err();
        assert!(is(&e, Category::STO, 13), "{e:?}");
        let e = ga.import(&bytes).unwrap_err();
        assert!(is(&e, Category::STO, 13), "{e:?}");
        assert_eq!(super::identity_tests::snapshot(&data), before);
    }

    /// 期限の30日前に更新の書類を自動で作る（第2章 5.1）。
    #[test]
    fn renew_creates_one_renewal_once() {
        let (_ra, a, _rb, b) = two();
        let ga = Grants::new(&a);
        // 承認書の今日は地方時の暦の日（段2設計 JB4）
        let today = core_common::clock::local_today();
        let term = Term {
            start: (today - time::Duration::days(80)).to_string(),
            end: (today + time::Duration::days(10)).to_string(),
        };
        let all = Scope {
            all: true,
            ..Default::default()
        };
        let doc = ga
            .create_grant(&to(&b), all.clone(), Some(term), "更新前", None)
            .unwrap();
        // 窓の外（期限の30日前より前）
        let far = ga
            .create_grant(
                &to(&b),
                all,
                Some(Term {
                    start: today.to_string(),
                    end: (today + time::Duration::days(80)).to_string(),
                }),
                "まだ先",
                None,
            )
            .unwrap();
        assert_eq!(ga.renewals_due().len(), 1);
        let renewed = ga.renew(&doc.id).unwrap();
        assert_eq!(renewed.renews.as_deref(), Some(doc.id.as_str()));
        assert_eq!(renewed.text, "更新前");
        assert_eq!(
            renewed.term.as_ref().unwrap().start,
            (today + time::Duration::days(11)).to_string()
        );
        assert!(ga.renewals_due().is_empty());
        // 2度目（更新済み）と窓の外は AUT-017
        assert!(is(&ga.renew(&doc.id).unwrap_err(), Category::AUT, 17));
        assert!(is(&ga.renew(&far.id).unwrap_err(), Category::AUT, 17));
        assert!(is(&ga.renew("no-such").unwrap_err(), Category::AUT, 17));
    }

    /// 決め30 (b)：EXIF の形と作業の形の撮影日を読み、読めない物は無し。
    #[test]
    fn shot_day_reads_exif_and_iso() {
        use crate::grants::shot_day;
        assert_eq!(shot_day("2026:05:01 10:00:00"), Some(date!(2026 - 05 - 01)));
        assert_eq!(shot_day("2026-05-01"), Some(date!(2026 - 05 - 01)));
        assert_eq!(shot_day("0000:00:00 00:00:00"), None);
        assert_eq!(shot_day(""), None);
        assert_eq!(shot_day("2026:13:01 00:00:00"), None);
        assert_eq!(shot_day("あいうえお"), None);
    }

    /// 決め30 (a)：取り消しを取り込んだ後も `fits` は合い（途中の取り消しは次の書き出しから。第2章 5.4）、
    /// `active_for` は取り消された物を除く。
    #[test]
    fn fits_ignores_revocation_and_active_for_excludes_it() {
        let (_ra, a, _rb, b) = two();
        let (ga, gb) = (Grants::new(&a), Grants::new(&b));
        let doc = ga
            .create_grant(
                &to(&b),
                Scope {
                    all: true,
                    ..Default::default()
                },
                None,
                "全作品",
                None,
            )
            .unwrap();
        gb.import(&serde_json::to_vec(&doc).unwrap()).unwrap();
        let today = core_common::clock::local_today();
        assert!(gb.fits(&doc.id, &root_fp(&a), "どれでも", Some(today)));
        let rev = ga.create_revoke(&doc.id, "終わり").unwrap();
        gb.import(&serde_json::to_vec(&rev).unwrap()).unwrap();
        assert!(gb.fits(&doc.id, &root_fp(&a), "どれでも", Some(today)));
        assert!(gb
            .active_for(&root_fp(&a), "どれでも", Some(today))
            .is_empty());
        // 発行者の違う指紋・見つからない書類は合わない
        assert!(!gb.fits(&doc.id, &root_fp(&b), "どれでも", Some(today)));
        assert!(!gb.fits("no-such", &root_fp(&a), "どれでも", Some(today)));
    }

    /// 決め30 (a)(c)：撮影日の無い写真は承認書の今日（地方時の暦の日）と比べる（第2章 5.3、第13章 H-51）。
    #[test]
    fn fits_without_shot_date_uses_local_today() {
        let (_ra, a, _rb, b) = two();
        let (ga, gb) = (Grants::new(&a), Grants::new(&b));
        let today = core_common::clock::local_today();
        let make = |end: time::Date| {
            let d = ga
                .create_grant(
                    &to(&b),
                    Scope {
                        all: true,
                        ..Default::default()
                    },
                    Some(Term {
                        start: (today - time::Duration::days(60)).to_string(),
                        end: end.to_string(),
                    }),
                    "期限",
                    None,
                )
                .unwrap();
            gb.import(&serde_json::to_vec(&d).unwrap()).unwrap();
            d
        };
        let ends_today = make(today);
        let ended = make(today - time::Duration::days(1));
        assert!(gb.fits(&ends_today.id, &root_fp(&a), "x", None));
        assert!(!gb.fits(&ended.id, &root_fp(&a), "x", None));
        assert_eq!(
            gb.fits(&ended.id, &root_fp(&a), "x", None),
            gb.fits(&ended.id, &root_fp(&a), "x", Some(today))
        );
    }

    /// 決め31 (b)：書類のファイルの名は `<kind>-<id>.nrsdgrant`（第2章 5.3）。
    #[test]
    fn file_name_is_kind_and_id() {
        let (_ra, a, _rb, b) = two();
        let ga = Grants::new(&a);
        let g = ga
            .create_grant(&to(&b), Scope::default(), None, "名", None)
            .unwrap();
        assert_eq!(
            crate::grants::file_name(&g),
            format!("grant-{}.nrsdgrant", g.id)
        );
        let r = ga.create_revoke(&g.id, "").unwrap();
        assert_eq!(
            crate::grants::file_name(&r),
            format!("revoke-{}.nrsdgrant", r.id)
        );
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

    /// Linux：PAM に渡す利用者は工程の実の uid の利用者で、環境変数 USER・LOGNAME に従わない（段1設計 決め49）。工程の値
    /// の環境変数を試験の中で変えず、別の名を持たせた子の工程で確かめる。子の名の取り違えで0本が走って通る形を断つため、
    /// 子の要約の行に「1 passed」がある事も見る。
    #[cfg(target_os = "linux")]
    #[test]
    fn pam_user_is_the_process_user() {
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::osauth_tests::pam_user_child",
                "--ignored",
                "--test-threads=1",
            ])
            .env("USER", "nrsd-not-a-user")
            .env("LOGNAME", "nrsd-not-a-user")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.contains("1 passed"),
            "子が工程の利用者の名を得る: {:?}\n{stdout}\n{}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// 上の試験の子（直には流さない）。`id -un` の名（実の uid の passwd の名）と比べる。
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn pam_user_child() {
        let id = std::process::Command::new("id")
            .arg("-un")
            .output()
            .unwrap();
        let want = String::from_utf8(id.stdout).unwrap().trim().to_string();
        assert!(!want.is_empty());
        assert_eq!(OsAuth::pam_user().as_deref(), Some(want.as_str()));
    }

    /// 空の理由は OS を呼ばずに断られた（macOS は空の理由で例外。段1設計 決め29 の IA1）。
    #[test]
    fn blank_reason_is_denied() {
        assert_eq!(
            OsAuth::os_user_verify(true, " \n").unwrap(),
            AuthOutcome::Denied
        );
    }

    /// polkit の答え（段1設計 決め29）：閉じた → 断られた、agent が居ない → PAM の道。
    #[test]
    fn judge_polkit_answers() {
        use crate::osauth::judge::polkit;
        assert_eq!(polkit(true, false, false), AuthOutcome::Verified);
        assert_eq!(polkit(false, false, true), AuthOutcome::Denied);
        assert_eq!(polkit(false, true, false), AuthOutcome::NeedsPassword);
        assert_eq!(polkit(false, false, false), AuthOutcome::Denied);
    }

    /// PAM の戻り：合言葉の誤りは断られた、仕組みの誤りは対応しない（閉じ込めない）。
    #[test]
    fn judge_pam_codes() {
        use crate::osauth::judge::pam;
        assert_eq!(pam(0), AuthOutcome::Verified);
        for rc in [6, 7, 11] {
            assert_eq!(pam(rc), AuthOutcome::Denied, "{rc}");
        }
        for rc in [1, 2, 3, 4, 5, 8, 9, 10, 19, 26] {
            assert_eq!(pam(rc), AuthOutcome::NotSupported, "{rc}");
        }
    }

    /// macOS の LAError：パスワードが無い・対話できない時は対応しない。取り消しと失敗は断られた。
    #[test]
    fn judge_macos_codes() {
        use crate::osauth::judge::macos;
        assert_eq!(macos(None), AuthOutcome::Verified);
        for c in [-5, -1004] {
            assert_eq!(macos(Some(c)), AuthOutcome::NotSupported, "{c}");
        }
        for c in [-1, -2, -4, -9, 0] {
            assert_eq!(macos(Some(c)), AuthOutcome::Denied, "{c}");
        }
    }

    /// Windows Hello の可否と結果。
    #[test]
    fn judge_windows_codes() {
        use crate::osauth::judge::{windows_availability, windows_result};
        assert_eq!(windows_availability(0), None);
        assert_eq!(windows_availability(4), None);
        for v in [1, 2, 3, 9] {
            assert_eq!(
                windows_availability(v),
                Some(AuthOutcome::NotSupported),
                "{v}"
            );
        }
        assert_eq!(windows_result(0), AuthOutcome::Verified);
        for v in [4, 5, 6] {
            assert_eq!(windows_result(v), AuthOutcome::Denied, "{v}");
        }
        for v in [1, 2, 3, 9] {
            assert_eq!(windows_result(v), AuthOutcome::NotSupported, "{v}");
        }
    }

    /// Flatpak の砂箱の印（`/.flatpak-info`）。
    #[test]
    fn flatpak_marker() {
        let root = super::tempdir();
        assert!(!crate::osauth::judge::in_flatpak(&root));
        std::fs::write(root.join(".flatpak-info"), "[Application]\n").unwrap();
        assert!(crate::osauth::judge::in_flatpak(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 可否の問い（窓を出さない。Windows・macOS は OS の API、Linux は砂箱の印）が戻る。確かめそのものは窓を出すので
    /// 試験で呼ばない（段2設計の決め29 の 7）。Windows・macOS の口は CI の pixels の段で流し、60秒の内に戻らなければ赤
    /// （画面の無い runner で OS の問いが返らない形を知らせる。答えの真偽は runner の作りに依るので見ない。段1設計 決め45）。
    #[test]
    fn probe_answers_without_a_dialog() {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(OsAuth::probe());
        });
        rx.recv_timeout(std::time::Duration::from_secs(60))
            .expect("OS の本人の確かめの可否の問いが60秒の内に戻る");
    }
}

/// 自分の別の端末・控えから受けた身元（段1設計 決め21〜28）。
pub mod adopt_tests {
    use super::*;
    use crate::identity::AdoptOutcome;
    use der::Encode;

    /// A の身元を新しい端末 B に入れる（リンク。`adopt_initial`）。
    fn linked(a: &IdentityStore) -> IdentityStore {
        let b = store_in(&tempdir());
        b.adopt_initial(
            &a.export_received().unwrap(),
            &a.current().unwrap().root_cert,
        )
        .unwrap();
        b
    }

    /// 変更の履歴の行を `from` から `to` へ揃える（core-sync が身元の名乗り合いの前に行う。監査 DJ3）。
    fn sync_rows(from: &IdentityStore, to: &IdentityStore) {
        for s in core_store::chain::all_streams(from.chain().paths().data_dir()) {
            if s.starts_with("identity/history/") {
                let rows = from.chain().read(&s).unwrap().rows;
                to.chain().merge_rows(&s, rows).unwrap();
            }
        }
    }

    fn serial(st: &IdentityStore) -> String {
        st.current().unwrap().signing_serial
    }

    fn compare_with(me: &IdentityStore, other: &IdentityStore) -> AdoptOutcome {
        let o = other.current().unwrap();
        me.compare(&o.root_cert, &o.signing_serial, &other.root_transitions())
            .unwrap()
    }

    fn history_fields(st: &IdentityStore) -> Vec<String> {
        st.history().unwrap().into_iter().map(|c| c.field).collect()
    }

    #[test]
    fn adopt_newer_cert_from_other_device() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        assert_eq!(compare_with(&b, &a), AdoptOutcome::Same);
        a.update_profile(&normalized("太郎", &[])).unwrap();
        sync_rows(&a, &b);
        assert_eq!(
            compare_with(&b, &a),
            AdoptOutcome::Newer {
                root_changed: false
            }
        );
        assert_eq!(
            b.adopt(&a.export_received().unwrap()).unwrap(),
            AdoptOutcome::Adopted {
                root_changed: false
            }
        );
        assert_eq!(serial(&b), serial(&a));
        assert_eq!(b.current().unwrap().handle, "太郎");
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Same);
    }

    #[test]
    fn adopt_rotation_follows_transitions() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        let old_root = a.current().unwrap().root_cert;
        a.rotate_root(RotateReason::TwentyYears).unwrap();
        sync_rows(&a, &b);
        assert_eq!(
            compare_with(&b, &a),
            AdoptOutcome::Newer { root_changed: true }
        );
        assert_eq!(
            b.adopt(&a.export_received().unwrap()).unwrap(),
            AdoptOutcome::Adopted { root_changed: true }
        );
        assert_eq!(
            b.current().unwrap().root_cert,
            a.current().unwrap().root_cert
        );
        let (start, end) = b.is_own_root(&old_root).unwrap();
        assert!(!start.is_empty() && !end.is_empty());
        // 前の期間の終わりは宣言の日時（作り直した端末の過去のルートと同じ）
        assert_eq!(a.is_own_root(&old_root).unwrap().1, end);
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Same);
    }

    /// AUT-013：受けた鍵が証明書に合わない、署名用の証明書が別のルートから出ている。
    #[test]
    fn adopt_refuses_mismatched_keys() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        let before = b.current().unwrap();
        let mut r = a.export_received().unwrap();
        r.signing_pkcs8 = Keys::generate().pkcs8.clone();
        assert!(is(&b.adopt(&r).unwrap_err(), Category::AUT, 13));
        let other = store_in(&tempdir());
        other.create(&normalized("次郎", &[])).unwrap();
        let mut r = a.export_received().unwrap();
        r.root_cert = other.current().unwrap().root_cert;
        assert!(is(&b.adopt(&r).unwrap_err(), Category::AUT, 13));
        assert_eq!(b.current().unwrap(), before);
    }

    /// AUT-014：漏れの疑いの作り直しは自動で入れない（第2章 3.6）。
    #[test]
    fn adopt_refuses_suspected_leak() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        let before = b.current().unwrap();
        a.rotate_root(RotateReason::SuspectedLeak).unwrap();
        sync_rows(&a, &b);
        assert!(is(
            &b.adopt(&a.export_received().unwrap()).unwrap_err(),
            Category::AUT,
            14
        ));
        assert_eq!(b.current().unwrap(), before);
    }

    #[test]
    fn adopt_reports_mine_newer_and_diverged() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        a.update_profile(&normalized("太郎", &[])).unwrap();
        sync_rows(&a, &b);
        assert_eq!(compare_with(&a, &b), AdoptOutcome::MineNewer);
        assert_eq!(
            a.adopt(&b.export_received().unwrap()).unwrap(),
            AdoptOutcome::MineNewer
        );
        // B が A の変更を入れずに別に直す
        b.update_profile(&normalized("次郎", &[])).unwrap();
        sync_rows(&b, &a);
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Diverged);
        assert_eq!(compare_with(&b, &a), AdoptOutcome::Diverged);
    }

    /// AUT-015 と、リンクの時のルートの照らし（AUT-013）。
    #[test]
    fn adopt_initial_requires_no_identity_and_matching_root() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let root = a.current().unwrap().root_cert;
        let r = a.export_received().unwrap();
        assert!(is(
            &a.adopt_initial(&r, &root).unwrap_err(),
            Category::AUT,
            15
        ));
        let other = store_in(&tempdir());
        other.create(&normalized("次郎", &[])).unwrap();
        let c = store_in(&tempdir());
        assert!(is(
            &c.adopt_initial(&r, &other.current().unwrap().root_cert)
                .unwrap_err(),
            Category::AUT,
            13
        ));
        assert!(c.current().is_none());
        c.adopt_initial(&r, &root).unwrap();
        assert_eq!(
            c.current().unwrap().notice_code,
            a.current().unwrap().notice_code
        );
    }

    /// RK2 の再現：延ばす前のルート（その時に署名した画像・行）を、延ばした後も自分の今のルートと判る。
    #[test]
    fn is_own_root_matches_the_extended_root() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let provisional = a.current().unwrap().root_cert;
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        assert_ne!(a.current().unwrap().root_cert, provisional);
        assert_eq!(
            a.is_own_root(&provisional),
            Some((String::new(), String::new()))
        );
    }

    fn issuer_der(cert: &[u8]) -> Vec<u8> {
        Certificate::from_der(cert)
            .unwrap()
            .tbs_certificate()
            .issuer()
            .to_der()
            .unwrap()
    }
    fn subject_der(cert: &[u8]) -> Vec<u8> {
        Certificate::from_der(cert)
            .unwrap()
            .tbs_certificate()
            .subject()
            .to_der()
            .unwrap()
    }

    /// RK7 の再現（第2章 3.5 の表の「発行者：個人のルートの主体」）。
    #[test]
    fn signing_issuer_is_the_root_subject_after_a_handle_change() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        a.update_profile(&normalized("太郎", &[])).unwrap();
        let id = a.current().unwrap();
        assert_eq!(certs::subject_cn_of(&id.signing_cert).unwrap(), "太郎");
        assert_eq!(issuer_der(&id.signing_cert), subject_der(&id.root_cert));
        assert!(core_store::jws::cert_signed_by(&id.signing_cert, &id.root_cert).is_ok());
    }

    /// 第2章 3.1 の「notAfter だけを延ばして」：主体は前のルートのまま（ハンドルネームを直した後でも）。
    #[test]
    fn extension_keeps_the_root_subject() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        a.update_profile(&normalized("太郎", &[])).unwrap();
        let before = a.current().unwrap().root_cert;
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        let id = a.current().unwrap();
        assert_ne!(id.root_cert, before);
        assert_eq!(subject_der(&id.root_cert), subject_der(&before));
        assert_eq!(issuer_der(&id.signing_cert), subject_der(&id.root_cert));
        assert_eq!(certs::subject_cn_of(&id.signing_cert).unwrap(), "太郎");
    }

    #[test]
    fn set_epoch_writes_an_epoch_row() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let s1 = serial(&a);
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        let last = a.history().unwrap().pop().unwrap();
        assert_eq!(last.field, "epoch");
        assert_eq!(last.before, serde_json::json!(s1));
        assert_eq!(last.after, serde_json::json!(serial(&a)));
    }

    /// 決め24 の錠：並んだ2つの延ばしは1度だけ延ばす（1台の中で通し番号の木が分かれない）。
    #[test]
    fn concurrent_set_epoch_extends_once() {
        let a = Arc::new(store_in(&tempdir()));
        a.create(&normalized("花子", &[])).unwrap();
        let hs: Vec<_> = (0..4)
            .map(|_| {
                let a = a.clone();
                std::thread::spawn(move || a.set_epoch(date!(2026 - 12 - 01)).unwrap())
            })
            .collect();
        for h in hs {
            h.join().unwrap();
        }
        assert_eq!(
            history_fields(&a)
                .iter()
                .filter(|f| f.as_str() == "epoch")
                .count(),
            1
        );
    }

    /// 両方が延ばしただけ（決め25）：番号の小さい方に揃い、日は早い方。
    #[test]
    fn extension_race_converges() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        b.set_epoch(date!(2026 - 11 - 20)).unwrap();
        sync_rows(&a, &b);
        sync_rows(&b, &a);
        let (oa, ob) = (compare_with(&a, &b), compare_with(&b, &a));
        let newer = AdoptOutcome::Newer {
            root_changed: false,
        };
        let (adopter, source) = if serial(&b) < serial(&a) {
            assert_eq!((oa, ob), (newer, AdoptOutcome::MineNewer));
            (&a, &b)
        } else {
            assert_eq!((oa, ob), (AdoptOutcome::MineNewer, newer));
            (&b, &a)
        };
        assert_eq!(
            adopter.adopt(&source.export_received().unwrap()).unwrap(),
            AdoptOutcome::Adopted {
                root_changed: false
            }
        );
        assert_eq!(serial(&a), serial(&b));
        assert_eq!(
            adopter
                .epoch_info()
                .unwrap()
                .first_timestamp_date
                .as_deref(),
            Some("2026-11-20")
        );
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Same);
    }

    /// 片方が延ばし、片方が直す（決め25）：延ばした側が直しを入れて延ばし直し、直した側がそれを入れる。輪にならない。
    #[test]
    fn extension_and_profile_change_converge() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        b.update_profile(&normalized("太郎", &[])).unwrap();
        let sb = serial(&b);
        sync_rows(&a, &b);
        sync_rows(&b, &a);
        assert_eq!(compare_with(&b, &a), AdoptOutcome::MineNewer);
        assert_eq!(
            a.adopt(&b.export_received().unwrap()).unwrap(),
            AdoptOutcome::Adopted {
                root_changed: false
            }
        );
        let id = a.current().unwrap();
        assert_eq!(id.handle, "太郎");
        assert_ne!(id.signing_serial, sb, "延ばし直した");
        assert_eq!(
            a.epoch_info().unwrap().first_timestamp_date.as_deref(),
            Some("2026-12-01")
        );
        let last = a.history().unwrap().pop().unwrap();
        assert_eq!(
            (last.field.as_str(), last.before),
            ("epoch", serde_json::json!(sb))
        );
        sync_rows(&a, &b);
        assert_eq!(
            compare_with(&b, &a),
            AdoptOutcome::Newer {
                root_changed: false
            }
        );
        assert_eq!(compare_with(&a, &b), AdoptOutcome::MineNewer);
        b.adopt(&a.export_received().unwrap()).unwrap();
        assert_eq!(serial(&b), serial(&a));
        assert_eq!(
            b.epoch_info().unwrap().first_timestamp_date.as_deref(),
            Some("2026-12-01")
        );
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Same);
        assert_eq!(compare_with(&b, &a), AdoptOutcome::Same);
    }

    #[test]
    fn profile_change_after_extension_wins() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        a.update_profile(&normalized("太郎", &[])).unwrap();
        b.set_epoch(date!(2026 - 12 - 02)).unwrap();
        sync_rows(&a, &b);
        sync_rows(&b, &a);
        assert_eq!(
            compare_with(&b, &a),
            AdoptOutcome::Newer {
                root_changed: false
            }
        );
        assert_eq!(compare_with(&a, &b), AdoptOutcome::MineNewer);
    }

    #[test]
    fn changes_on_both_sides_diverge() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let b = linked(&a);
        a.set_epoch(date!(2026 - 12 - 01)).unwrap();
        a.update_profile(&normalized("太郎", &[])).unwrap();
        b.update_profile(&normalized("次郎", &[])).unwrap();
        sync_rows(&a, &b);
        sync_rows(&b, &a);
        assert_eq!(compare_with(&a, &b), AdoptOutcome::Diverged);
        assert_eq!(compare_with(&b, &a), AdoptOutcome::Diverged);
        assert_eq!(
            b.adopt(&a.export_received().unwrap()).unwrap(),
            AdoptOutcome::Diverged
        );
    }

    /// 決め27：署名用の証明書の番号の期間（作った時、替えた時、今か）。
    #[test]
    fn serial_period_reports_from_and_to() {
        let a = store_in(&tempdir());
        a.create(&normalized("花子", &[])).unwrap();
        let root = a.current().unwrap().root_cert;
        let s1 = serial(&a);
        a.update_profile(&normalized("太郎", &[])).unwrap();
        let s2 = serial(&a);
        let changed_at = a.history().unwrap().pop().unwrap().at;
        let p1 = a.serial_period(&s1, &root).unwrap();
        assert!(!p1.current && !p1.from.is_empty());
        assert_eq!(p1.to.as_deref(), Some(changed_at.as_str()));
        let p2 = a.serial_period(&s2, &root).unwrap();
        assert!(p2.current && p2.to.is_none());
        assert_eq!(p2.from, changed_at);
        assert_eq!(a.serial_period("00", &root), None);
    }
}
