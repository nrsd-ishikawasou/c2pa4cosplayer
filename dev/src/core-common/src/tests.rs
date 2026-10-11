// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。

use std::collections::BTreeMap;

use crate::error::Category;
use crate::ids::{base32, crc4, misc, DeviceId, NoticeCode, WorkId};
use crate::text::{fill, Filled};
use crate::url::{
    platforms, AppUrl, HostPattern, PathKind, PathPattern, PlatformId, PlatformRule, TrackingRules,
    UrlKind, UrlNormalizer,
};

pub mod ids {
    use super::*;

    /// 第1章 8.2 の例：値 0x1604F408204C92C5、検査 4、表示 P0KT0-G82CJ-B2M。
    #[test]
    fn work_id_display_matches_spec_example() {
        let id = WorkId::from_bits(0x1604F408204C92C5);
        assert_eq!(crc4::g704(id.to_bits()), 4);
        assert_eq!(id.display(), "P0KT0-G82CJ-B2M");
        assert_eq!(id.display_compact(), "P0KT0G82CJB2M");
        assert_eq!(WorkId::parse("P0KT0-G82CJ-B2M").unwrap(), id);
        assert_eq!(WorkId::parse("p0kt0g82cjb2m").unwrap(), id);
        assert_eq!(WorkId::parse("P0KTO-G82CJ-B2M").unwrap(), id); // O→0
    }

    #[test]
    fn work_id_round_trip_random() {
        for _ in 0..200 {
            let id = WorkId::random();
            assert!(id.to_bits() < (1 << 61));
            assert_eq!(WorkId::parse(&id.display()).unwrap(), id);
        }
    }

    /// 記録の JSON には第1章 8.2 の文字の形で入る。
    #[test]
    fn ids_serialize_as_text_forms() {
        let w = WorkId::from_bits(0x1604F408204C92C5);
        assert_eq!(serde_json::to_string(&w).unwrap(), "\"P0KT0G82CJB2M\"");
        assert_eq!(
            serde_json::from_str::<WorkId>("\"P0KT0-G82CJ-B2M\"").unwrap(),
            w
        );
        assert!(serde_json::from_str::<WorkId>("\"P0KT0-G82CJ-B2\"").is_err());
        let d = DeviceId::from_pubkey(&[7; 32]);
        let t = serde_json::to_string(&d).unwrap();
        assert_eq!(t.len(), 10);
        assert_eq!(serde_json::from_str::<DeviceId>(&t).unwrap(), d);
        let n = NoticeCode::from_spki_der(b"spki");
        let t = serde_json::to_string(&n).unwrap();
        assert!(t.starts_with("\"NRSD-"));
        assert_eq!(serde_json::from_str::<NoticeCode>(&t).unwrap(), n);
    }

    #[test]
    fn work_id_parse_rejects_wrong_length() {
        let e = WorkId::parse("P0KT0-G82CJ-B2").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 1));
    }

    #[test]
    fn work_id_parse_rejects_bad_crc() {
        let e = WorkId::parse("P0KT0-G82CJ-B2N").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 2));
    }

    #[test]
    fn base32_decode_rejects_invalid_char() {
        let e = base32::decode("ABCU").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 5));
        assert_eq!(base32::decode("il-o 1").unwrap(), vec![1, 1, 0, 1]);
    }

    #[test]
    fn notice_code_form_and_round_trip() {
        let code = NoticeCode::from_spki_der(b"test spki der");
        let s = code.display();
        assert_eq!(s.len(), 28);
        assert!(s.starts_with("NRSD-"));
        assert_eq!(NoticeCode::parse(&s).unwrap(), code);
        assert_eq!(NoticeCode::parse(&s.to_lowercase()).unwrap(), code);
    }

    #[test]
    fn notice_code_parse_rejects_wrong_form() {
        let e = NoticeCode::parse("ABCDE-FGHJK-MNPQR-STVWX-YZ012").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 3));
        let e = NoticeCode::parse("NRSD-ABCDE").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 3));
    }

    #[test]
    fn device_id_form_and_round_trip() {
        let id = DeviceId::from_pubkey(&[7u8; 32]);
        let s = id.display();
        assert_eq!(s.len(), 8);
        assert_eq!(DeviceId::parse(&s).unwrap(), id);
    }

    #[test]
    fn device_id_parse_rejects_wrong_form() {
        let e = DeviceId::parse("ABCDEFG").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 4));
    }

    #[test]
    fn case_id_and_filename() {
        assert!(misc::case_id().starts_with('C'));
        assert_eq!(
            misc::sanitize_filename("a/b:c*d?e\"f<g>h|i\tj"),
            "a_b_c_d_e_f_g_h_i_j"
        );
        // NFC：結合文字の「が」が1文字になる
        assert_eq!(misc::sanitize_filename("か\u{3099}"), "が");
    }
}

pub mod text {
    use super::*;

    #[test]
    fn fill_replaces_and_drops_lines() {
        let mut v: BTreeMap<String, Option<String>> = BTreeMap::new();
        v.insert("handle".into(), Some("ayaka".into()));
        v.insert("coholder".into(), None);
        let t = "撮影：{handle}\ncos：{coholder}\n{{literal}} {unknown}\n";
        let f = fill(t, &v);
        assert_eq!(
            f,
            Filled {
                text: "撮影：ayaka\n{literal} {unknown}\n".into(),
                dropped_lines: vec![1]
            }
        );
    }
}

pub mod url {
    use super::*;

    fn rules() -> TrackingRules {
        TrackingRules {
            providers: vec![crate::url::Provider {
                url_pattern: "^https?://(?:[a-z0-9-]+\\.)*?example\\.com".into(),
                rules: vec!["utm_(?:source|medium|campaign)".into(), "fbclid".into()],
                raw_rules: vec![],
                exceptions: vec![],
            }],
        }
    }

    #[test]
    fn normalize_account_strips_query_and_fragment() {
        let n = crate::algo::url_normalizer()
            .normalize("https://X.com/user?x=1#top", UrlKind::Account, &rules())
            .unwrap();
        assert_eq!(n.canonical, "https://x.com/user");
        assert_eq!(n.host_punycode, "x.com");
        assert!(!n.mixed_script);
    }

    #[test]
    fn normalize_repost_applies_clearurls_and_keeps_entered() {
        let input = "https://www.example.com/p/1?utm_source=a&id=9&FBCLID=z";
        let n = crate::algo::url_normalizer()
            .normalize(input, UrlKind::Repost, &rules())
            .unwrap();
        assert_eq!(n.canonical, "https://www.example.com/p/1?id=9");
        assert_eq!(n.as_entered, input);
        assert_eq!(n.path, "/p/1");
    }

    #[test]
    fn normalize_idna_and_mixed_script() {
        let n = crate::algo::url_normalizer()
            .normalize("https://日本.example/", UrlKind::Venue, &rules())
            .unwrap();
        assert_eq!(n.host_punycode, "xn--wgv71a.example");
        assert_eq!(n.host_unicode, "日本.example");
        let m = crate::algo::url_normalizer()
            .normalize("https://pаypal.com/", UrlKind::Venue, &rules())
            .unwrap(); // キリルの а
        assert!(m.mixed_script);
    }

    #[test]
    fn normalize_rejects_unparsable() {
        let e = crate::algo::url_normalizer()
            .normalize("not a url", UrlKind::Account, &rules())
            .unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 6));
    }

    fn table() -> Vec<PlatformRule> {
        vec![PlatformRule {
            id: PlatformId("x".into()),
            hosts: vec![
                HostPattern("x.com".into()),
                HostPattern("*.twitter.com".into()),
            ],
            paths: vec![
                PathPattern {
                    kind: PathKind::Post,
                    glob: "/*/status/*".into(),
                },
                PathPattern {
                    kind: PathKind::Profile,
                    glob: "/*".into(),
                },
            ],
        }]
    }

    #[test]
    fn detect_platform_by_host_and_path() {
        let norm = |u: &str| {
            crate::algo::url_normalizer()
                .normalize(u, UrlKind::Repost, &TrackingRules::default())
                .unwrap()
        };
        assert_eq!(
            platforms::detect(&norm("https://x.com/abc/status/123"), &table()),
            Some((PlatformId("x".into()), Some(PathKind::Post)))
        );
        assert_eq!(
            platforms::detect(&norm("https://mobile.twitter.com/abc"), &table()),
            Some((PlatformId("x".into()), Some(PathKind::Profile)))
        );
        assert_eq!(
            platforms::detect(&norm("https://x.com/a/b/c/d"), &table()),
            Some((PlatformId("x".into()), None))
        );
        assert_eq!(
            platforms::detect(&norm("https://example.org/abc"), &table()),
            None
        );
    }

    #[test]
    fn app_url_round_trip() {
        let code = NoticeCode::from_spki_der(b"k");
        let c = AppUrl::Contact {
            code: code.clone(),
            root_sha256: [1u8; 32],
            device_pubkey: [2u8; 32],
        };
        assert_eq!(AppUrl::parse(&c.to_url()).unwrap(), c);
        let l = AppUrl::Link {
            device_pubkey: [3u8; 32],
            nonce: [4u8; 16],
        };
        assert_eq!(AppUrl::parse(&l.to_url()).unwrap(), l);
        let r = AppUrl::Recovery {
            age_secret_key: zeroize::Zeroizing::new(
                "AGE-SECRET-KEY-1QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L".into(),
            ),
        };
        assert_eq!(AppUrl::parse(&r.to_url()).unwrap(), r);
        assert_eq!(format!("{r:?}"), "Recovery(***)");
        let i = AppUrl::Import {
            path: "/home/u/Downloads/a.wacz".into(),
        };
        assert_eq!(AppUrl::parse(&i.to_url()).unwrap(), i);
    }

    #[test]
    fn app_url_parse_rejects_bad_form() {
        for bad in [
            "https://x.com/",
            "c2pa4cosplayer://unknown?x=1",
            "c2pa4cosplayer://link?dev=AAAA&nonce=AAAA",
            "c2pa4cosplayer://recovery?key=AGE-SECRET-KEY-1BIO",
            "c2pa4cosplayer://contact?code=NRSD-X",
        ] {
            let e = AppUrl::parse(bad).unwrap_err();
            assert_eq!((e.category, e.number), (Category::INP, 7), "{bad}");
        }
    }
}

pub mod qr {
    use super::*;
    use crate::qr::{self, Pixels8};

    fn render(code: &crate::qr::QrCode, scale: u32) -> Pixels8 {
        let quiet = 4;
        let size = (code.width + quiet * 2) * scale;
        let mut rgb = vec![255u8; (size * size * 3) as usize];
        for y in 0..code.width {
            for x in 0..code.width {
                if code.modules[(y * code.width + x) as usize] {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            let px = (x + quiet) * scale + dx;
                            let py = (y + quiet) * scale + dy;
                            let i = ((py * size + px) * 3) as usize;
                            rgb[i..i + 3].copy_from_slice(&[0, 0, 0]);
                        }
                    }
                }
            }
        }
        Pixels8 {
            width: size,
            height: size,
            rgb,
        }
    }

    #[test]
    fn encode_then_decode_round_trip() {
        let l = AppUrl::Link {
            device_pubkey: [9u8; 32],
            nonce: [1u8; 16],
        };
        let code = qr::encode(&l).unwrap();
        assert!(code.to_svg().starts_with("<svg"));
        let decoded = qr::decode(&render(&code, 6)).unwrap();
        assert_eq!(decoded, l);
    }

    #[test]
    fn encode_rejects_import() {
        let e = qr::encode(&AppUrl::Import { path: "/x".into() }).unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 9));
    }

    #[test]
    fn decode_rejects_no_qr() {
        let blank = Pixels8 {
            width: 64,
            height: 64,
            rgb: vec![255u8; 64 * 64 * 3],
        };
        let e = qr::decode(&blank).unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 8));
    }
}

pub mod clock {
    /// 第17稿 2.5（2026-10-11）：全 crate の `now()` が読む時計はプロセスで1つで、試験の進みに従う。
    #[test]
    fn now_follows_test_advance() {
        let before = crate::clock::now();
        crate::clock::advance_for_test(time::Duration::hours(25));
        let after = crate::clock::now();
        assert!(after - before >= time::Duration::hours(25));
        assert!(after - before < time::Duration::hours(26));
        // 元に戻す（同じ実行物の他の試験のため）
        crate::clock::advance_for_test(time::Duration::hours(-25));
    }

    use crate::clock::{Clock, Jump};
    use time::{Duration, OffsetDateTime};

    #[test]
    fn seq_is_monotonic_and_persisted() {
        let dir = tempdir();
        let c = Clock::open(&dir);
        let a = c.monotonic_seq();
        let b = c.monotonic_seq();
        assert!(b > a);
        let c2 = Clock::open(&dir);
        assert!(c2.monotonic_seq() > b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn skew_median_ignores_outlier_and_persists() {
        let dir = tempdir();
        let c = Clock::open(&dir);
        let t0 = OffsetDateTime::now_utc();
        for s in [2, 3, 2, 300, 3] {
            c.set_skew(t0, t0 + Duration::seconds(s), "tsa");
        }
        let e = c.now_estimated();
        assert!(e.estimated);
        let skew = c.stamp().skew.unwrap();
        assert!(
            skew >= Duration::seconds(2) && skew <= Duration::seconds(3),
            "{skew}"
        );
        assert!(std::fs::read_to_string(dir.join("clock.json"))
            .unwrap()
            .contains("nrsd.clock/1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_wall_before_build_or_record() {
        let dir = tempdir();
        let c = Clock::open(&dir);
        assert_eq!(
            c.check_wall(OffsetDateTime::now_utc() - Duration::days(1)),
            None
        );
        assert!(c
            .check_wall(OffsetDateTime::now_utc() + Duration::days(1))
            .is_some());
        assert!(c.detect_jump().is_none() || matches!(c.detect_jump(), Some(Jump::Forward(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    pub(super) fn tempdir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("c2pa4cosplayer-test-{}", uuid::Uuid::now_v7()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }
}

pub mod atomic {
    /// 同じファイルへ複数のスレッドが同時に書いても全部通り、最後は丸ごとどれかの中身になる（一時の名前が書き手ごとに別。2026-10-10 の core-sync の赤）。
    #[test]
    fn replace_file_survives_concurrent_writers() {
        // 隣の試験と別のフォルダー（同じ名前だと向こうの掃除で消える）
        let d = std::env::temp_dir().join(format!(
            "c2pa4cosplayer-atomic-concurrent-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("peers.json");
        let handles: Vec<_> = (0..8u8)
            .map(|i| {
                let p = p.clone();
                std::thread::spawn(move || {
                    for _ in 0..200 {
                        crate::atomic::replace_file(&p, &[i; 64]).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
        let b = std::fs::read(&p).unwrap();
        assert_eq!(b.len(), 64);
        assert!(b.iter().all(|x| *x == b[0]));
        let left: Vec<String> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(
            left,
            vec!["peers.json".to_string()],
            "一時のファイルが残らない"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn replace_file_writes_whole_content_and_leaves_no_temp() {
        let dir = super::clock::tempdir();
        let p = dir.join("a.json");
        crate::atomic::replace_file(&p, b"one").unwrap();
        crate::atomic::replace_file(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub mod logging {
    #[test]
    fn path_and_url_for_log_hide_details() {
        assert_eq!(
            crate::logging::path_for_log(std::path::Path::new("/home/u/本名/IMG_1.jpg")),
            "IMG_1.jpg"
        );
        assert_eq!(
            crate::logging::url_for_log("https://x.com/a?token=1#f"),
            "https://x.com/a"
        );
        assert_eq!(crate::logging::url_for_log("garbage?x=1"), "garbage");
    }
}

pub mod crash {
    /// 穴：Linux 以外の生きているプロセスの書き手は未実装（段2設計 crash）。
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn live_dump_is_implemented() {
        panic!("dump_live is not implemented on this OS");
    }

    #[test]
    fn pending_keep_discard_on_filesystem() {
        use crate::crash::{CrashExtra, EXTRA_FILE};
        let dir = super::clock::tempdir();
        let id = uuid::Uuid::now_v7();
        let d = dir.join(id.to_string());
        std::fs::create_dir_all(&d).unwrap();
        let extra = CrashExtra {
            app_version: "0".into(),
            os: "linux".into(),
            error_number: Some("STO-000".into()),
            last_operation_kind: "export".into(),
        };
        std::fs::write(d.join(EXTRA_FILE), serde_json::to_vec(&extra).unwrap()).unwrap();
        assert_eq!(
            serde_json::from_slice::<CrashExtra>(&std::fs::read(d.join(EXTRA_FILE)).unwrap())
                .unwrap(),
            extra
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 第11章 4.2 の［要実測］：中心が組む定型の文（`core.*`）を Rust（formatjs_icu_messageformat）で組み、
/// JavaScript（intl-messageformat。ui/scripts/i18n-crosscheck.mjs）と同じ出力であることを CI で比べる（tools/i18n_crosscheck.py）。
/// `NRSD_I18N_OUT` が有ればそこに JSON（言語 → 鍵 → 文）を書く。引数の規則は両側で同じ：`{名前}` の名前が n・count・total・days・remaining・matched・items なら 3、他は x。
pub mod i18n_crosscheck {
    use super::*;
    use crate::text::{init, text, Lang};
    use std::path::Path;

    fn sample_args(msg: &str) -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        let mut rest = msg;
        while let Some(i) = rest.find('{') {
            let after = &rest[i + 1..];
            let name: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                let v = if [
                    "n",
                    "count",
                    "total",
                    "days",
                    "remaining",
                    "matched",
                    "items",
                ]
                .contains(&name.as_str())
                {
                    "3"
                } else {
                    "x"
                };
                m.insert(name, v.to_string());
            }
            rest = after;
        }
        m
    }

    #[test]
    fn i18n_crosscheck_dump() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n");
        init(&dir);
        let mut out = serde_json::Map::new();
        for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
            let raw: BTreeMap<String, serde_json::Value> = serde_json::from_str(
                &std::fs::read_to_string(dir.join(format!("{}.json", lang.file_stem()))).unwrap(),
            )
            .unwrap();
            let mut per = serde_json::Map::new();
            for (k, v) in &raw {
                if !k.starts_with("core.") {
                    continue;
                }
                let msg = v.as_str().unwrap();
                let rendered = text(k, &sample_args(msg), lang);
                assert_ne!(rendered, *k, "{} {k}: 鍵がそのまま返った", lang.tag());
                per.insert(k.clone(), serde_json::Value::String(rendered));
            }
            assert!(per.len() >= 20, "core.* の鍵が少ない");
            out.insert(lang.file_stem().to_string(), serde_json::Value::Object(per));
        }
        if let Some(p) = std::env::var_os("NRSD_I18N_OUT") {
            std::fs::write(&p, serde_json::to_string_pretty(&out).unwrap()).unwrap();
        }
    }
}
