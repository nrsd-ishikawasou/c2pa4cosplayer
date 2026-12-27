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
        assert_eq!(crc4::check61(id.to_bits()), 4);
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

    /// 段1設計 決め43：Base32 の表に無い字は INP-005 のまま（台帳の見つけ方。`WorkId::parse` と同じ）。U は表に無い。
    #[test]
    fn notice_and_device_ids_keep_inp005() {
        let e = NoticeCode::parse("NRSD-UUUUU-UUUUU-UUUUU-UUUUU").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 5));
        let e = DeviceId::parse("UUUUUUUU").unwrap_err();
        assert_eq!((e.category, e.number), (Category::INP, 5));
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

pub mod vectors {
    use super::*;

    fn hex_decode(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// 試験ベクトル dev/schemas/vectors/notice-code.json の全件（試験の設計書 第4章 D-4）。
    /// 第2章 2.4 の見本の値（RFC 6979 付録 A.2.5 の P-256 の試験の鍵）の行を含む（段1設計 23）。
    #[test]
    fn notice_code_vectors_match_file() {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../schemas/vectors/notice-code.json");
        let rows: Vec<serde_json::Value> =
            serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        let mut saw_spec_sample = false;
        for row in &rows {
            let der = hex_decode(row["spki_der"].as_str().unwrap());
            let want = row["notice_code"].as_str().unwrap();
            assert_eq!(
                NoticeCode::from_spki_der(&der).display(),
                want,
                "{}",
                row["name"]
            );
            saw_spec_sample |= want == "NRSD-B9X7H-K54M3-T21PD-WCAXP";
        }
        assert!(saw_spec_sample, "第2章 2.4 の見本の値の行が無い");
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
    /// 段1設計 決め45 (a)（(30)。第1章 10.7「保持したずれで補正した『推定の時刻』」）：記録の時刻の推定は壁の時計＋学んだずれ。
    /// ずれを学んでいなければ推定は無い。
    #[test]
    fn stamp_estimate_adds_the_learned_skew() {
        let wall = time::OffsetDateTime::parse(
            "2026-12-12T03:00:00Z",
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        let mut s = crate::clock::ClockStamp {
            wall,
            skew: Some(time::Duration::seconds(2)),
            mono: 1,
            estimated: true,
            jumped: false,
        };
        assert_eq!(s.estimated_at(), Some(wall + time::Duration::seconds(2)));
        s.skew = None;
        assert_eq!(s.estimated_at(), None);
        // 線の上の形は (秒, ナノ秒) の組（画面の型も同じ。決め45 (b)）
        s.skew = Some(time::Duration::milliseconds(-1500));
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["skew"], serde_json::json!([-1, -500_000_000]));
    }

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

    /// 名前の日時の時差（core-backup の段1設計 決め38）：その時点の時差（夏時間を含む）。
    #[test]
    fn local_offset_follows_the_zone_and_dst() {
        use jiff::tz::{Offset, TimeZone};
        use time::format_description::well_known::Rfc3339;
        let at = |s: &str| time::OffsetDateTime::parse(s, &Rfc3339).unwrap();
        let tokyo = TimeZone::fixed(Offset::constant(9));
        assert_eq!(
            crate::clock::local_offset_in(at("2026-12-10T23:30:00Z"), &tokyo),
            time::UtcOffset::from_hms(9, 0, 0).unwrap()
        );
        let eastern = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(
            crate::clock::local_offset_in(at("2026-07-01T12:00:00Z"), &eastern),
            time::UtcOffset::from_hms(-4, 0, 0).unwrap()
        );
        assert_eq!(
            crate::clock::local_offset_in(at("2026-01-15T12:00:00Z"), &eastern),
            time::UtcOffset::from_hms(-5, 0, 0).unwrap()
        );
    }

    /// 段1設計 決め38（2026-12-10）：暦の日は地方時の日。UTC の夜は東の帯で翌日、UTC の朝は西の帯で前日、
    /// 夏時間はその時点の時差で数える。
    #[test]
    fn local_date_follows_the_zone_offset_and_dst() {
        use jiff::tz::{Offset, TimeZone};
        use time::format_description::well_known::Rfc3339;
        let at = |s: &str| time::OffsetDateTime::parse(s, &Rfc3339).unwrap();
        let day = |y: i32, m: time::Month, d: u8| time::Date::from_calendar_date(y, m, d).unwrap();
        let tokyo = TimeZone::fixed(Offset::constant(9));
        let new_york_winter = TimeZone::fixed(Offset::constant(-5));
        let t = at("2026-12-10T23:30:00Z");
        assert_eq!(
            crate::clock::local_date_in(t, &tokyo),
            day(2026, time::Month::December, 11)
        );
        assert_eq!(
            crate::clock::local_date_in(t, &new_york_winter),
            day(2026, time::Month::December, 10)
        );
        assert_eq!(
            crate::clock::local_date_in(at("2026-12-11T03:00:00Z"), &new_york_winter),
            day(2026, time::Month::December, 10)
        );
        let eastern = TimeZone::posix("EST5EDT,M3.2.0,M11.1.0").unwrap();
        assert_eq!(
            crate::clock::local_date_in(at("2026-07-01T03:30:00Z"), &eastern),
            day(2026, time::Month::June, 30)
        );
        assert_eq!(
            crate::clock::local_date_in(at("2026-07-01T04:30:00Z"), &eastern),
            day(2026, time::Month::July, 1)
        );
        assert_eq!(
            crate::clock::local_date_in(at("2026-01-15T04:30:00Z"), &eastern),
            day(2026, time::Month::January, 14)
        );
        assert_eq!(
            crate::clock::local_today(),
            crate::clock::local_date(crate::clock::now())
        );
    }

    use std::sync::{Arc, Mutex};

    use crate::clock::{
        Clock, Jump, MonotonicSource, OsMonotonic, Round, SkewEstimator, TsaTime, WallAnomaly,
        CLOCK_FILE_VERSION,
    };
    use crate::error::{Category, Event};
    use crate::record_check::RecordCheck;
    use time::{Duration, OffsetDateTime};

    /// 差し込みの単調な時計（段2設計：休止と飛びを試験で作る）。
    #[derive(Clone)]
    struct FakeMono(Arc<Mutex<Duration>>);
    impl FakeMono {
        fn new() -> FakeMono {
            FakeMono(Arc::new(Mutex::new(Duration::hours(1))))
        }
        fn add(&self, d: Duration) {
            *self.0.lock().unwrap() += d;
        }
    }
    impl MonotonicSource for FakeMono {
        fn now(&self) -> Option<Duration> {
            Some(*self.0.lock().unwrap())
        }
    }

    /// 形を全部拒む受け口（読まない・書かないの道）。
    struct RejectAll;
    impl RecordCheck for RejectAll {
        fn validate(&self, _: &str, _: &serde_json::Value) -> Result<(), Event> {
            Err(Event::new(Category::STO, 2))
        }
        fn latest(&self, _: &str) -> Option<u32> {
            Some(CLOCK_FILE_VERSION)
        }
        fn writable(&self) -> bool {
            true
        }
    }

    /// `nrsd.clock` を知らない受け口（設定の誤り。段2設計 M1）。
    struct UnknownName;
    impl RecordCheck for UnknownName {
        fn validate(&self, _: &str, _: &serde_json::Value) -> Result<(), Event> {
            Ok(())
        }
        fn latest(&self, _: &str) -> Option<u32> {
            None
        }
        fn writable(&self) -> bool {
            true
        }
    }

    fn open_with(dir: &std::path::Path, mono: FakeMono) -> Clock {
        Clock::open(
            dir,
            Arc::new(crate::record_check::TestCheck::default()),
            Box::new(mono),
        )
    }

    fn resp(tsa: &str, gen: OffsetDateTime, acc_ms: Option<i64>) -> TsaTime {
        TsaTime {
            tsa: tsa.into(),
            gen_time: gen,
            accuracy: acc_ms.map(Duration::milliseconds),
        }
    }

    fn one_round(req: OffsetDateTime, gen_offset: Duration) -> Round {
        Round {
            requested_at: req,
            received_at: req + Duration::milliseconds(100),
            responses: vec![resp("a", req + gen_offset, Some(0))],
        }
    }

    #[test]
    fn seq_is_monotonic_and_persisted() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        let a = c.monotonic_seq().unwrap();
        let b = c.monotonic_seq().unwrap();
        assert!(b > a);
        let c2 = Clock::open_for_test(&dir);
        assert!(c2.monotonic_seq().unwrap() > b);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 3つの TSA のうち1つの時計が狂っている：RFC 5905 11.2.1 の選択で捨て、残りの genTime の中央値 − 要求の時刻。
    #[test]
    fn skew_round_majority() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        let req = OffsetDateTime::now_utc();
        c.record_round(&Round {
            requested_at: req,
            received_at: req + Duration::milliseconds(300),
            responses: vec![
                resp("a", req + Duration::seconds(5), Some(1000)),
                resp("b", req + Duration::milliseconds(5200), Some(1000)),
                resp("c", req + Duration::seconds(600), Some(1000)),
            ],
        });
        // 区間 a [3.7, 6]・b [3.9, 6.2]・c [598.7, 601]。偽1つで交わり [3.9, 6]、残るのは a・b、中央値 5.1 秒。
        assert_eq!(c.stamp().unwrap().skew, Some(Duration::milliseconds(5100)));
        let f = std::fs::read_to_string(dir.join("clock.json")).unwrap();
        assert!(f.contains("nrsd.clock/2"), "{f}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 2つの TSA が交わらない：過半が無く、その回のずれは無い。
    #[test]
    fn skew_round_no_majority() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        let req = OffsetDateTime::now_utc();
        c.record_round(&Round {
            requested_at: req,
            received_at: req + Duration::milliseconds(100),
            responses: vec![
                resp("a", req + Duration::seconds(5), Some(1000)),
                resp("b", req + Duration::seconds(60), Some(1000)),
            ],
        });
        assert_eq!(c.stamp().unwrap().skew, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 使うのは値の有る最新の回のずれ（第1章 10.7）。値の無い回はその前を残す。読み直しても同じ。
    #[test]
    fn skew_uses_latest_round() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        let req = OffsetDateTime::now_utc();
        c.record_round(&one_round(req, Duration::seconds(-3600)));
        c.record_round(&one_round(req, Duration::seconds(2)));
        assert_eq!(c.stamp().unwrap().skew, Some(Duration::seconds(2)));
        c.record_round(&Round {
            requested_at: req,
            received_at: req + Duration::milliseconds(100),
            responses: vec![
                resp("a", req, Some(0)),
                resp("b", req + Duration::seconds(9), Some(0)),
            ],
        });
        assert_eq!(c.stamp().unwrap().skew, Some(Duration::seconds(2)));
        let c2 = Clock::open_for_test(&dir);
        assert_eq!(c2.stamp().unwrap().skew, Some(Duration::seconds(2)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// accuracy の無い応答は1秒（RFC 3161 2.4.2、RFC 3628）。0.4 秒ずれた2つは、0 なら交わらず、1秒なら交わる。
    #[test]
    fn accuracy_absent_is_one_second() {
        let est = crate::algo::NtpSelection;
        let req = OffsetDateTime::now_utc();
        let mk = |acc: Option<i64>| Round {
            requested_at: req,
            received_at: req + Duration::milliseconds(10),
            responses: vec![
                resp("a", req + Duration::seconds(10), acc),
                resp("b", req + Duration::milliseconds(10400), acc),
            ],
        };
        assert_eq!(est.estimate(&mk(Some(0))), None);
        assert_eq!(est.estimate(&mk(None)), Some(Duration::milliseconds(10200)));
    }

    /// 版1→2の移行の関数：標本は回に移さない（受け取りの時刻が無い）。版1の形でなければ STO-002（段1設計 32）。
    #[test]
    fn migrate_clock_1_to_2_drops_samples() {
        use crate::clock::migrate_clock_1_to_2;
        use serde_json::json;
        let v1 = json!({"schema": "nrsd.clock/1", "samples": [
            {"requested_at": "2026-01-01T00:00:00Z", "gen_time": "2026-01-01T00:00:05Z", "tsa": "a"}
        ]});
        assert_eq!(
            migrate_clock_1_to_2(v1).unwrap(),
            json!({"schema": "nrsd.clock/2", "rounds": []})
        );
        for bad in [
            json!({"schema": "nrsd.clock/2", "rounds": []}),
            json!({"schema": "nrsd.clock/1"}),
            json!({"schema": "nrsd.clock/1", "samples": {}}),
        ] {
            assert_eq!(
                migrate_clock_1_to_2(bad).unwrap_err().number_text(),
                "STO-002"
            );
        }
    }

    /// 版1は移行（第9章 4.4）が済むまで書き換えない。古い版の印を出し、ずれは記憶の上で学ぶ（段1設計 32）。
    #[test]
    fn clock_file_v1_is_kept_until_migrated() {
        let dir = tempdir();
        let v1 = r#"{"schema":"nrsd.clock/1","samples":[]}"#;
        std::fs::write(dir.join("clock.json"), v1).unwrap();
        let c = Clock::open_for_test(&dir);
        assert!(c.report().older_clock_file);
        assert!(!c.report().newer_clock_file);
        assert_eq!(c.stamp().unwrap().skew, None);
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        assert_eq!(std::fs::read_to_string(dir.join("clock.json")).unwrap(), v1);
        assert!(c.stamp().unwrap().skew.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 知らない新しい版は読むだけで書き換えず、報告で知らせる（第1章 8.3）。覚えたずれは記憶にはある。
    #[test]
    fn clock_file_newer_is_read_only() {
        let dir = tempdir();
        let newer = r#"{"schema":"nrsd.clock/3","rounds":[],"future":1}"#;
        std::fs::write(dir.join("clock.json"), newer).unwrap();
        let c = Clock::open_for_test(&dir);
        assert!(c.report().newer_clock_file);
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        assert_eq!(
            std::fs::read_to_string(dir.join("clock.json")).unwrap(),
            newer
        );
        assert!(c.stamp().unwrap().skew.is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 受け口が形を拒む：`clock.json.bad` に退けて空から（第1章 8.3。段1設計 35）。自分の出力も拒まれれば書かない
    /// （異常検出は記録に）。
    #[test]
    fn clock_file_invalid_is_set_aside() {
        let dir = tempdir();
        let text = r#"{"schema":"nrsd.clock/2","rounds":[{"requested_at":"2026-01-01T00:00:00Z","received_at":"2026-01-01T00:00:01Z","responses":[],"skew_ms":5000}]}"#;
        std::fs::write(dir.join("clock.json"), text).unwrap();
        let c = Clock::open(&dir, Arc::new(RejectAll), Box::new(OsMonotonic));
        assert_eq!(c.stamp().unwrap().skew, None);
        assert_eq!(
            std::fs::read_to_string(dir.join("clock.json.bad")).unwrap(),
            text
        );
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        assert!(!dir.join("clock.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// JSON でない clock.json も退け、次の回から版2を書き直す。
    #[test]
    fn clock_file_not_json_is_set_aside_then_rewritten() {
        let dir = tempdir();
        std::fs::write(dir.join("clock.json"), "{not json").unwrap();
        let c = Clock::open_for_test(&dir);
        assert_eq!(
            std::fs::read_to_string(dir.join("clock.json.bad")).unwrap(),
            "{not json"
        );
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        let f = std::fs::read_to_string(dir.join("clock.json")).unwrap();
        assert!(f.contains("nrsd.clock/2"), "{f}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 移行の失敗の後の読み取り専用：番号を出さず（STO-013）、`state/seq` も `clock.json` も書かない。
    /// 下限とずれは記憶の上だけで進める（段1設計 33）。
    #[test]
    fn not_writable_blocks_seq_and_clock_file() {
        let dir = tempdir();
        let check = crate::record_check::TestCheck {
            writable: false,
            ..Default::default()
        };
        let c = Clock::open(&dir, Arc::new(check), Box::new(OsMonotonic));
        assert_eq!(c.stamp().unwrap_err().number_text(), "STO-013");
        assert_eq!(c.monotonic_seq().unwrap_err().number_text(), "STO-013");
        c.raise_floor(7, None);
        assert!(!dir.join("seq").exists());
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        assert!(!dir.join("clock.json").exists());
        assert!(c.now_estimated().estimated);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 受け口が nrsd.clock を知らない：設定の誤りとして書かない（段2設計 M1）。
    #[test]
    fn clock_check_without_name_is_read_only() {
        let dir = tempdir();
        let c = Clock::open(&dir, Arc::new(UnknownName), Box::new(OsMonotonic));
        c.record_round(&one_round(OffsetDateTime::now_utc(), Duration::seconds(1)));
        assert!(!dir.join("clock.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 休止：壁と休止を含む単調な時計が同じだけ進む → 飛びでない（段1設計 21）。
    #[test]
    fn jump_suspend_is_not_jump() {
        let dir = tempdir();
        let mono = FakeMono::new();
        let c = open_with(&dir, mono.clone());
        let t0 = OffsetDateTime::now_utc();
        std::thread::sleep(std::time::Duration::from_millis(30));
        mono.add(OffsetDateTime::now_utc() - t0);
        assert_eq!(c.detect_jump(), None);
        assert!(!c.stamp().unwrap().jumped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 単調な時計が1秒進んだのに壁はほぼ進まない（壁が1秒戻った）→ 巻き戻り。以後の stamp にも印。
    #[test]
    fn jump_backward_step() {
        let dir = tempdir();
        let mono = FakeMono::new();
        let c = open_with(&dir, mono.clone());
        mono.add(Duration::seconds(1));
        assert!(
            matches!(c.detect_jump(), Some(Jump::Backward(d)) if d > Duration::milliseconds(900))
        );
        assert!(c.stamp().unwrap().jumped);
        assert!(c.stamp().unwrap().jumped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 壁が1秒先へ飛んだ（差し込みの単調な時計を1秒戻して作る）→ 前への飛び。
    #[test]
    fn jump_forward_step() {
        let dir = tempdir();
        let mono = FakeMono::new();
        let c = open_with(&dir, mono.clone());
        mono.add(Duration::seconds(-1));
        assert!(
            matches!(c.detect_jump(), Some(Jump::Forward(d)) if d > Duration::milliseconds(900))
        );
        assert!(c.stamp().unwrap().jumped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// STEPT（125 ms）と PHI の内の差は飛びでない。
    #[test]
    fn jump_within_phi_is_not_jump() {
        let dir = tempdir();
        let mono = FakeMono::new();
        let c = open_with(&dir, mono.clone());
        mono.add(Duration::milliseconds(100));
        assert_eq!(c.detect_jump(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 番号を残せなければ STO-006 で、記憶の番号は進まない（段1設計 22）。
    #[test]
    fn stamp_fails_when_seq_unwritable() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        let a = c.monotonic_seq().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(c.stamp().unwrap_err().number_text(), "STO-006");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(c.monotonic_seq().unwrap(), a + 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 下限は上げるだけで下げない。`state/seq` にも残る（段1設計 22）。
    #[test]
    fn raise_floor_never_lowers() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        c.raise_floor(100, None);
        assert_eq!(c.monotonic_seq().unwrap(), 101);
        c.raise_floor(5, None);
        assert_eq!(c.monotonic_seq().unwrap(), 102);
        let c2 = Clock::open_for_test(&dir);
        assert_eq!(c2.monotonic_seq().unwrap(), 103);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 前回の記録（raise_floor で受けた連鎖の最新）より前の壁の時計：以後の stamp に「時計が変わった」（第1章 10.7）。
    #[test]
    fn anomaly_before_last_wall() {
        let dir = tempdir();
        let c = Clock::open_for_test(&dir);
        assert!(!c.stamp().unwrap().jumped);
        c.raise_floor(0, Some(OffsetDateTime::now_utc() + Duration::days(1000)));
        assert!(c.stamp().unwrap().jumped);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// ビルドの日時より前、前回の記録より前の判定（第1章 10.7）。
    #[test]
    fn anomaly_kinds_before_build_and_last() {
        use crate::clock::wall_anomaly;
        let build = OffsetDateTime::now_utc();
        assert_eq!(
            wall_anomaly(build - Duration::days(1), None, build),
            Some(WallAnomaly::BeforeBuild)
        );
        assert_eq!(
            wall_anomaly(
                build + Duration::days(1),
                Some(build + Duration::days(2)),
                build
            ),
            Some(WallAnomaly::BeforeLastRecord)
        );
        assert_eq!(
            wall_anomaly(build + Duration::days(1), Some(build), build),
            None
        );
    }

    pub(super) fn tempdir() -> std::path::PathBuf {
        crate::testing::tempdir("test")
    }
}

pub mod atomic {
    /// 同じファイルへ複数のスレッドが同時に書いても全部通り、最後は丸ごとどれかの中身になる（一時の名前が書き手ごとに別。2026-10-10 の core-sync の赤）。
    #[test]
    fn replace_file_survives_concurrent_writers() {
        // 隣の試験と別のフォルダー（同じ名前だと向こうの掃除で消える）
        let d = super::clock::tempdir();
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

    /// 上書きしない置き換え：置く先があれば AlreadyExists で、元も置く先も変わらない（段1設計 35）。
    #[test]
    fn rename_noreplace_refuses_existing() {
        let dir = super::clock::tempdir();
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, b"new").unwrap();
        std::fs::write(&to, b"old").unwrap();
        let e = crate::atomic::rename_noreplace(&from, &to).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&from).unwrap(), b"new");
        assert_eq!(std::fs::read(&to).unwrap(), b"old");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rename_noreplace_moves() {
        let dir = super::clock::tempdir();
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::write(&from, b"new").unwrap();
        crate::atomic::rename_noreplace(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 300字を超える道（日本語の名を含む）に置き換えで2度書いて読み戻す。Windows は本ブロックの `MoveFileExW` が接頭を
    /// 付ける道を通る（第3章 10.1、段1設計 決め53。CI の pixels の job の Windows・macOS の段でも流す）。
    #[test]
    fn long_path_replace_on_this_os() {
        let dir = super::clock::tempdir();
        let mut deep = dir.clone();
        while deep.as_os_str().len() < 300 {
            deep = deep.join("長いフォルダーの名前_0123456789");
        }
        std::fs::create_dir_all(&deep).unwrap();
        let p = deep.join("記録.json");
        crate::atomic::replace_file(&p, b"one").unwrap();
        crate::atomic::replace_file(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 長いパスの接頭（第3章 10.1。段1設計 36）：ドライブ・UNC・既に接頭つき・機器のパス。
    #[test]
    fn verbatim_prefix() {
        let v = |s: &str| {
            String::from_utf16(&crate::atomic::verbatim_wide(
                &s.encode_utf16().collect::<Vec<u16>>(),
            ))
            .unwrap()
        };
        assert_eq!(v(r"C:\Users\a\b.json"), r"\\?\C:\Users\a\b.json");
        assert_eq!(v(r"\\server\share\x.jpg"), r"\\?\UNC\server\share\x.jpg");
        assert_eq!(v(r"\\?\C:\x"), r"\\?\C:\x");
        assert_eq!(v(r"\\.\pipe\x"), r"\\.\pipe\x");
    }

    /// 読めない記録を退ける：`.bad`、次は `.bad.2`。中身は元のまま（第1章 8.3）。
    #[test]
    fn set_aside_numbers() {
        let dir = super::clock::tempdir();
        let p = dir.join("settings.json");
        std::fs::write(&p, b"{broken 1").unwrap();
        assert_eq!(
            crate::atomic::set_aside(&p).unwrap(),
            dir.join("settings.json.bad")
        );
        std::fs::write(&p, b"{broken 2").unwrap();
        assert_eq!(
            crate::atomic::set_aside(&p).unwrap(),
            dir.join("settings.json.bad.2")
        );
        assert!(!p.exists());
        assert_eq!(
            std::fs::read(dir.join("settings.json.bad")).unwrap(),
            b"{broken 1"
        );
        assert_eq!(
            std::fs::read(dir.join("settings.json.bad.2")).unwrap(),
            b"{broken 2"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 段1設計 決め44：退けた先の道を工程の中に残し、置き場の下の物だけを `take_set_aside_under` で取り出す（知らせは
    /// app-client）。ほかの置き場の物は残る。
    #[test]
    fn set_aside_paths_are_kept_for_notice() {
        let dir = super::clock::tempdir();
        let other = super::clock::tempdir();
        let p = dir.join("works.json");
        let q = other.join("works.json");
        std::fs::write(&p, b"{broken").unwrap();
        std::fs::write(&q, b"{broken").unwrap();
        let to = crate::atomic::set_aside(&p).unwrap();
        let to_other = crate::atomic::set_aside(&q).unwrap();
        assert_eq!(crate::atomic::take_set_aside_under(&dir), vec![to]);
        assert!(
            crate::atomic::take_set_aside_under(&dir).is_empty(),
            "取り出すと空"
        );
        assert_eq!(crate::atomic::take_set_aside_under(&other), vec![to_other]);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&other);
    }
}

pub mod record_check {
    use crate::error::{Category, Event};
    use crate::record_check::{read_lower, write_lower, LowerRead, RecordCheck};
    use serde_json::{json, Value};

    /// 形として `ok: true` を求める受け口（core-store より下の記録の読み口・書き口の試験。段1設計 37）。
    struct NeedsOk {
        writable: bool,
    }
    impl RecordCheck for NeedsOk {
        fn validate(&self, schema_id: &str, json: &Value) -> Result<(), Event> {
            if json.get("schema").and_then(Value::as_str) == Some(schema_id)
                && json.get("ok") == Some(&json!(true))
            {
                Ok(())
            } else {
                Err(Event::new(Category::STO, 2))
            }
        }
        fn latest(&self, name: &str) -> Option<u32> {
            (name == "nrsd.x").then_some(2)
        }
        fn writable(&self) -> bool {
            self.writable
        }
    }

    /// 読み口：無い、今の版、新しい版・古い版（値は返すが書かない）、形に合わない・名が違う → `.bad`、
    /// 書けない間は退けない、受け口が今の版を知らない。
    #[test]
    fn read_lower_cases() {
        let dir = super::clock::tempdir();
        let p = dir.join("x.json");
        let ok = NeedsOk { writable: true };
        assert_eq!(read_lower(&p, "nrsd.x", 2, &ok), LowerRead::default());
        std::fs::write(&p, br#"{"schema":"nrsd.x/2","ok":true}"#).unwrap();
        let r = read_lower(&p, "nrsd.x", 2, &ok);
        assert!(r.value.is_some() && !r.read_only);
        std::fs::write(&p, br#"{"schema":"nrsd.x/3"}"#).unwrap();
        let r = read_lower(&p, "nrsd.x", 2, &ok);
        assert!(r.newer && r.read_only && r.value.is_some());
        std::fs::write(&p, br#"{"schema":"nrsd.x/1"}"#).unwrap();
        let r = read_lower(&p, "nrsd.x", 2, &ok);
        assert!(r.older && r.read_only && r.value.is_some());
        std::fs::write(&p, br#"{"schema":"nrsd.x/2","ok":false}"#).unwrap();
        assert_eq!(read_lower(&p, "nrsd.x", 2, &ok), LowerRead::default());
        assert!(dir.join("x.json.bad").exists() && !p.exists());
        std::fs::write(&p, br#"{"schema":"nrsd.y/2","ok":true}"#).unwrap();
        assert_eq!(read_lower(&p, "nrsd.x", 2, &ok), LowerRead::default());
        assert!(dir.join("x.json.bad.2").exists());
        std::fs::write(&p, b"{broken").unwrap();
        let r = read_lower(&p, "nrsd.x", 2, &NeedsOk { writable: false });
        assert!(r.read_only && r.value.is_none() && p.exists());
        let r = read_lower(&p, "nrsd.x", 3, &ok);
        assert!(r.read_only && r.value.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 書き口：書けない → STO-013、自分の出力が形に合わない → STO-002、置く先が新しい版 → STO-005 で中身はそのまま、
    /// JSON でない置く先は退けてから書く。
    #[test]
    fn write_lower_cases() {
        let dir = super::clock::tempdir();
        let p = dir.join("x.json");
        let good = json!({"schema":"nrsd.x/2","ok":true});
        let ro = NeedsOk { writable: false };
        assert_eq!(
            write_lower(&p, "nrsd.x/2", &good, &ro)
                .unwrap_err()
                .number_text(),
            "STO-013"
        );
        let ok = NeedsOk { writable: true };
        assert_eq!(
            write_lower(&p, "nrsd.x/2", &json!({"schema":"nrsd.x/2"}), &ok)
                .unwrap_err()
                .number_text(),
            "STO-002"
        );
        std::fs::write(&p, br#"{"schema":"nrsd.x/3"}"#).unwrap();
        assert_eq!(
            write_lower(&p, "nrsd.x/2", &good, &ok)
                .unwrap_err()
                .number_text(),
            "STO-005"
        );
        assert_eq!(std::fs::read(&p).unwrap(), br#"{"schema":"nrsd.x/3"}"#);
        std::fs::write(&p, b"{broken").unwrap();
        write_lower(&p, "nrsd.x/2", &good, &ok).unwrap();
        assert_eq!(std::fs::read(dir.join("x.json.bad")).unwrap(), b"{broken");
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&p).unwrap()).unwrap(),
            good
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub mod hash {
    use crate::hash::{hex, sha256, sha256_file};

    /// FIPS 180-2 の付録の例（`abc`、448ビットの文）と空の文字列。
    #[test]
    fn sha256_known_vectors() {
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    /// 64 KiB の区切りをまたぐ大きさで、流し読みとまとめての値が同じ。無いファイルは NotFound。
    #[test]
    fn sha256_file_matches_bytes() {
        let dir = super::clock::tempdir();
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let p = dir.join("evidence.bin");
        std::fs::write(&p, &bytes).unwrap();
        assert_eq!(sha256_file(&p).unwrap(), sha256(&bytes));
        assert_eq!(
            sha256_file(&dir.join("none")).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 流しの SHA-256 は、どう区切って足してもまとめての値と同じ。
    #[test]
    fn sha256_stream_matches_bytes() {
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut s = crate::hash::Sha256Stream::new();
        for c in bytes.chunks(7_777) {
            s.update(c);
        }
        assert_eq!(s.finish(), sha256(&bytes));
        assert_eq!(crate::hash::Sha256Stream::new().finish(), sha256(b""));
    }

    #[test]
    fn hex_lowercase() {
        assert_eq!(hex(&[0x00, 0x0f, 0xab, 0xff]), "000fabff");
        assert_eq!(hex(&[]), "");
    }
}

pub mod sandbox {
    /// Flatpak の砂箱の印（`<root>/.flatpak-info`。flatpak-metadata(5)。core-case の段1設計 決め59）。
    #[test]
    fn in_flatpak_reads_the_sandbox_marker() {
        let root = super::clock::tempdir();
        assert!(!crate::sandbox::in_flatpak(&root));
        std::fs::write(root.join(".flatpak-info"), "[Application]\n").unwrap();
        assert!(crate::sandbox::in_flatpak(&root));
        let _ = std::fs::remove_dir_all(&root);
    }
}

pub mod logging {
    /// 段1設計 決め46（(31)）：記録の初めは工程に1度で、2度目の呼びは別の置き場に記録のファイルを作らない（app-client の
    /// 試験は工程に1つの記録の置き場を先に始める。app-client の段1設計 決め110 (a)）。
    #[test]
    fn init_logging_twice_keeps_the_first_dir() {
        let a = super::clock::tempdir();
        let b = super::clock::tempdir();
        crate::logging::init_logging(&a, "test");
        crate::logging::init_logging(&b, "test");
        assert!(!b.join(crate::logging::FILE_NAME).exists());
        assert_eq!(crate::logging::RECENT_ERRORS, 10, "第1章 10.4 の初期値");
    }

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

    /// T-14 の確かめの道具（試験の設計書 T-L1-17）：ログのファイルだけを行ごとに探す。
    #[test]
    fn find_in_logs_hits() {
        let dir = super::clock::tempdir();
        std::fs::write(
            dir.join("app.log"),
            "{\"a\":1}\n{\"msg\":\"CANARY-HANDLE\"}\n",
        )
        .unwrap();
        std::fs::write(dir.join("app.log.1"), "nothing\n").unwrap();
        std::fs::write(dir.join("other.txt"), "CANARY-HANDLE\n").unwrap();
        let hits = crate::logging::find_in_logs(&dir, &["CANARY-HANDLE", "CANARY-PASS"]);
        assert_eq!(hits.len(), 1, "{hits:?}");
        assert_eq!(hits[0].line, 2);
        assert_eq!(hits[0].needle, "CANARY-HANDLE");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

pub mod crash {
    /// 試験の子（`live_dump_writes_a_minidump` が起こす）の環境の値。
    const CHILD_SOCKET: &str = "NRSD_TEST_CRASH_SOCKET";
    const CHILD_DIR: &str = "NRSD_TEST_CRASH_DIR";

    /// 試験の実行物を落ちた時の報告の子として動かす（`--exact tests::crash::crash_child --ignored` で起こす。値が無ければ
    /// 何もしない。段1設計 決め51 CR6）。
    #[test]
    #[ignore = "live_dump_writes_a_minidump が子として起こす"]
    fn crash_child() {
        if let (Some(s), Some(d)) = (std::env::var_os(CHILD_SOCKET), std::env::var_os(CHILD_DIR)) {
            crate::crash::CrashReport::serve(&s.to_string_lossy(), std::path::Path::new(&d));
        }
    }

    /// 異常検出の頼みで、本物の子が生きている親（この試験の実行物）の minidump を書き終え、頼みはそれを待つ（第1章 10.3
    /// 「エラー」、段1設計 決め51。3つの OS。Windows・macOS は CI の pixels の job で流す）。
    #[test]
    fn live_dump_writes_a_minidump() {
        use crate::crash::{CrashExtra, CrashReport, EXTRA_FILE, MINIDUMP_FILE};
        use std::time::{Duration, Instant};
        // 落ちた時も子を残さず、ソケットの道を消す（子は `exit` で終わり、Server の後始末が走らない）
        struct Kill(std::process::Child, std::path::PathBuf);
        impl Drop for Kill {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
                let _ = std::fs::remove_file(&self.1);
            }
        }
        let crashes = super::clock::tempdir();
        // ソケットの道は短く（macOS は103バイトまで。決め41）
        #[cfg(unix)]
        let base = std::path::PathBuf::from("/tmp");
        #[cfg(windows)]
        let base = std::env::temp_dir();
        let sock = base.join(format!(
            "nrsd-crash-{}-{}.sock",
            std::process::id(),
            uuid::Uuid::now_v7().simple()
        ));
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::crash::crash_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_SOCKET, &sock)
            .env(CHILD_DIR, &crashes)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut child = Kill(child, sock.clone());
        // SAFETY: この試験の実行物を子が ptrace で読めるようにする（本番の `set_ptracer` と同じ。Yama の ptrace_scope=1）
        #[cfg(target_os = "linux")]
        unsafe {
            libc::prctl(
                libc::PR_SET_PTRACER,
                libc::c_ulong::from(child.0.id()),
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        };
        let cr = CrashReport::new(None, &crashes, "1.0");
        assert!(cr.connect(&sock), "子の待ち受けに繋がる");
        let started = Instant::now();
        let dir = cr.request(Some("TST-000"));
        let err = std::fs::read_to_string(dir.join("minidump.err")).ok();
        let md = std::fs::read(dir.join(MINIDUMP_FILE)).unwrap_or_else(|e| {
            // 頼みの待ちが切れた時だけ、遅れて書かれるかを15秒まで見て訳を分ける（段1設計 決め56）
            let waited = started.elapsed();
            let late = Instant::now();
            let mut seen = None;
            while late.elapsed() < Duration::from_secs(15) {
                if dir.join(MINIDUMP_FILE).exists() || dir.join("minidump.err").exists() {
                    seen = Some(late.elapsed());
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            panic!("minidump: {e}; minidump.err: {err:?}; {waited:?}; late: {seen:?}")
        });
        assert_eq!(md.get(..4), Some(&b"MDMP"[..]), "minidump の印");
        assert_eq!(err, None);
        assert!(
            !dir.join("minidump.dmp.part").exists(),
            "書きかけは残らない"
        );
        let extra: CrashExtra =
            serde_json::from_str(&std::fs::read_to_string(dir.join(EXTRA_FILE)).unwrap()).unwrap();
        assert_eq!(extra.error_number.as_deref(), Some("TST-000"));
        // 繋ぎを落とすと子は終わる（受けが0。決め51 CS4）
        drop(cr);
        let until = Instant::now() + Duration::from_secs(10);
        while child.0.try_wait().unwrap().is_none() {
            assert!(Instant::now() < until, "子が終わらない");
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(child);
        let _ = std::fs::remove_dir_all(&crashes);
    }

    const CRASHER_SOCKET: &str = "NRSD_TEST_CRASHER_SOCKET";
    const CRASHER_DIR: &str = "NRSD_TEST_CRASHER_DIR";
    const CRASHER_SKIP_SEND: &str = "NRSD_TEST_CRASHER_SKIP_SEND";
    /// `1` なら落ちる前に、minidump-writer の写しの読みを誤らせる ELF を写す（Linux。段1設計 決め57）。
    const CRASHER_MISLEADING: &str = "NRSD_TEST_CRASHER_MISLEADING";

    /// わざと落ちる役（`os_crash_writes_a_minidump` が起こす）：本物の子を起こして `CrashReport::init` で繋ぎ、繋がって
    /// から不正な番地へ書いて落ちる。値が無ければ何もしない（段1設計 決め54）。`CRASHER_SKIP_SEND` が `1` なら落ちた時に
    /// 付随の情報を送らない（macOS の子の順を写す。決め55）。直前の操作を置いた後、子が受け終えるのを待ってから落ちる。
    #[test]
    #[ignore = "os_crash_writes_a_minidump が起こす"]
    fn crasher() {
        use std::time::{Duration, Instant};
        let (Some(sock), Some(dir)) = (
            std::env::var_os(CRASHER_SOCKET),
            std::env::var_os(CRASHER_DIR),
        ) else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::crash::crash_child",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD_SOCKET, &sock)
            .env(CHILD_DIR, &dir)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::fs::write(dir.join("child.pid"), child.id().to_string()).unwrap();
        crate::crash::CrashReport::init(child, &sock.to_string_lossy(), &dir, "1.0");
        let cr = crate::crash::CrashReport::global();
        let until = Instant::now() + Duration::from_secs(10);
        while !cr.connected() {
            assert!(Instant::now() < until, "子に繋がらない");
            std::thread::sleep(Duration::from_millis(50));
        }
        if std::env::var(CRASHER_SKIP_SEND).as_deref() == Ok("1") {
            crate::crash::SKIP_CRASH_SEND.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        cr.set_last_operation("crash-test");
        assert!(cr.sync(), "子が知らせを受ける");
        #[cfg(target_os = "linux")]
        if std::env::var(CRASHER_MISLEADING).as_deref() == Ok("1") {
            map_misleading_modules(&dir);
        }
        // SAFETY: わざと落ちる（OS の例外を起こす）。番地 16 はどの OS でも読み書きできない最初の頁
        unsafe { std::ptr::without_provenance_mut::<u8>(16).write_volatile(1) };
        unreachable!("落ちなかった");
    }

    /// 本当に落ちた時（OS の例外）の報告：落ちる役が終わり、報告の置き場に `MDMP` で始まる minidump と、直前の操作の名の
    /// 入った付随の情報があり、子が終わる（第1章 10.3、段1設計 決め54。3つの OS。Windows・macOS は CI の pixels の
    /// job で流す）。落ちた時に送る形と、送らない形（macOS の子の順。付随の情報は落ちる前に子に置いた物。決め55）の2度。
    #[test]
    fn os_crash_writes_a_minidump() {
        crash_once(false, false);
        crash_once(true, false);
    }

    /// 写しの読みを誤らせる物を持つ工程が落ちても、報告の子は書き終え、落ちた工程は終わる（段1設計 決め57）。
    /// minidump-writer 0.13.0 は対象の記憶から取った長さ（節の頭の sh_size、DT_STRSZ）をそのまま確保して abort し、
    /// ptrace で止めていた落ちる役が SIGSTOP のまま残っていた（ubuntu:24.04 の容器の AppImage で2度）。
    #[cfg(target_os = "linux")]
    #[test]
    fn os_crash_with_misleading_modules_ends() {
        crash_once(false, true);
    }

    /// minidump-writer の写しの読みを誤らせる ELF（8192バイト。段2設計 決め57 の7）。どちらも PT_NOTE に0でない
    /// build id を持つ（読む値打ちのある写しになる）。`dynamic` が偽なら PT_DYNAMIC が無く、節の頭に大きな sh_size の
    /// SHT_DYNAMIC（節の頭の道）。真なら PT_DYNAMIC の DT_STRSZ が大きい（program header の道）。長さ 1<<50 は利用者の
    /// 番地の広さ（47ビット）を超え、overcommit の設定に依らず確保は取れない。
    #[cfg(target_os = "linux")]
    fn misleading_module(dynamic: bool) -> Vec<u8> {
        const HUGE: u64 = 1 << 50;
        fn put(b: &mut [u8], at: usize, bytes: &[u8]) {
            b[at..at + bytes.len()].copy_from_slice(bytes);
        }
        /// Elf64_Phdr（56バイト）。位置と番地は同じ。
        fn ph(b: &mut [u8], at: usize, p_type: u32, off: u64, size: u64, align: u64) {
            put(b, at, &p_type.to_le_bytes());
            put(b, at + 4, &4u32.to_le_bytes()); // PF_R
            put(b, at + 8, &off.to_le_bytes()); // p_offset
            put(b, at + 16, &off.to_le_bytes()); // p_vaddr
            put(b, at + 24, &off.to_le_bytes()); // p_paddr
            put(b, at + 32, &size.to_le_bytes()); // p_filesz
            put(b, at + 40, &size.to_le_bytes()); // p_memsz
            put(b, at + 48, &align.to_le_bytes()); // p_align
        }
        /// Elf64_Shdr（64バイト）を 0x1000 からの i 番目に。
        fn sh(b: &mut [u8], i: usize, sh_type: u32, addr: u64, size: u64, link: u32) {
            let at = 0x1000 + i * 64;
            put(b, at + 4, &sh_type.to_le_bytes());
            put(b, at + 16, &addr.to_le_bytes()); // sh_addr
            put(b, at + 24, &addr.to_le_bytes()); // sh_offset
            put(b, at + 32, &size.to_le_bytes()); // sh_size
            put(b, at + 40, &link.to_le_bytes()); // sh_link
        }
        #[cfg(target_arch = "x86_64")]
        let machine: u16 = 62;
        #[cfg(target_arch = "aarch64")]
        let machine: u16 = 183;
        let mut b = vec![0u8; 8192];
        // Elf64_Ehdr：ELFCLASS64・ELFDATA2LSB・EV_CURRENT、ET_DYN
        let (shoff, phnum, shnum, shstrndx): (u64, u16, u16, u16) = if dynamic {
            (0, 2, 0, 0)
        } else {
            (0x1000, 1, 3, 2)
        };
        put(&mut b, 0, &[0x7f, b'E', b'L', b'F', 2, 1, 1, 0]);
        put(&mut b, 16, &3u16.to_le_bytes());
        put(&mut b, 18, &machine.to_le_bytes());
        put(&mut b, 20, &1u32.to_le_bytes());
        put(&mut b, 32, &64u64.to_le_bytes()); // e_phoff
        put(&mut b, 40, &shoff.to_le_bytes()); // e_shoff
        put(&mut b, 52, &64u16.to_le_bytes()); // e_ehsize
        put(&mut b, 54, &56u16.to_le_bytes()); // e_phentsize
        put(&mut b, 56, &phnum.to_le_bytes()); // e_phnum
        put(&mut b, 58, &64u16.to_le_bytes()); // e_shentsize
        put(&mut b, 60, &shnum.to_le_bytes()); // e_shnum
        put(&mut b, 62, &shstrndx.to_le_bytes()); // e_shstrndx

        // PT_NOTE：NT_GNU_BUILD_ID（名 "GNU\0"、型 3、20バイト）
        ph(&mut b, 64, 4, 0x200, 0x28, 4);
        put(&mut b, 0x200, &4u32.to_le_bytes());
        put(&mut b, 0x204, &20u32.to_le_bytes());
        put(&mut b, 0x208, &3u32.to_le_bytes());
        put(&mut b, 0x20c, b"GNU\0");
        put(&mut b, 0x210, &[0x5a; 20]);
        if dynamic {
            // PT_DYNAMIC：DT_STRTAB 0x400、DT_STRSZ 1<<50、DT_SONAME 1、DT_NULL
            ph(&mut b, 64 + 56, 2, 0x300, 64, 8);
            for (i, (tag, val)) in [(5u64, 0x400u64), (10, HUGE), (14, 1), (0, 0)]
                .into_iter()
                .enumerate()
            {
                put(&mut b, 0x300 + i * 16, &tag.to_le_bytes());
                put(&mut b, 0x308 + i * 16, &val.to_le_bytes());
            }
        } else {
            // 節0 は SHT_NULL、節1 SHT_DYNAMIC（sh_link 2）、節2 SHT_STRTAB
            sh(&mut b, 1, 6, 0x300, HUGE, 2);
            sh(&mut b, 2, 3, 0x400, 16, 0);
        }
        b
    }

    /// 2つの誤らせる ELF を `dir` に書き、読むだけで位置0から写したままにする（落ちる役は落ちて終わる）。
    #[cfg(target_os = "linux")]
    fn map_misleading_modules(dir: &std::path::Path) {
        use std::os::fd::AsRawFd;
        for (name, dynamic) in [
            ("misleading-sections.so", false),
            ("misleading-dynamic.so", true),
        ] {
            let path = dir.join(name);
            std::fs::write(&path, misleading_module(dynamic)).unwrap();
            let f = std::fs::File::open(&path).unwrap();
            // SAFETY: 開いたファイルを読むだけで写す。写しは工程が終わるまで外さない
            let p = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    8192,
                    libc::PROT_READ,
                    libc::MAP_PRIVATE,
                    f.as_raw_fd(),
                    0,
                )
            };
            assert_ne!(p, libc::MAP_FAILED, "{name} を写せない");
        }
    }

    fn crash_once(skip_send: bool, misleading: bool) {
        use crate::crash::{CrashExtra, EXTRA_FILE, MINIDUMP_FILE};
        use std::time::{Duration, Instant};
        let crashes = super::clock::tempdir();
        #[cfg(unix)]
        let base = std::path::PathBuf::from("/tmp");
        #[cfg(windows)]
        let base = std::env::temp_dir();
        let sock = base.join(format!(
            "nrsd-crasher-{}-{}.sock",
            std::process::id(),
            uuid::Uuid::now_v7().simple()
        ));
        let mut crasher = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::crash::crasher",
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CRASHER_SOCKET, &sock)
            .env(CRASHER_DIR, &crashes)
            .env(CRASHER_SKIP_SEND, if skip_send { "1" } else { "0" })
            .env(CRASHER_MISLEADING, if misleading { "1" } else { "0" })
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let until = Instant::now() + Duration::from_secs(60);
        let status = loop {
            if let Some(s) = crasher.try_wait().unwrap() {
                break s;
            }
            if Instant::now() > until {
                let _ = crasher.kill();
                panic!("落ちる役が終わらない");
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        assert!(!status.success(), "落ちて終わる: {status:?}");
        let dumps: Vec<std::path::PathBuf> = std::fs::read_dir(&crashes)
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.join(MINIDUMP_FILE).exists())
            .collect();
        assert_eq!(dumps.len(), 1, "報告のフォルダー: {dumps:?}");
        let md = std::fs::read(dumps[0].join(MINIDUMP_FILE)).unwrap();
        assert_eq!(md.get(..4), Some(&b"MDMP"[..]), "minidump の印");
        let extra = std::fs::read_to_string(dumps[0].join(EXTRA_FILE))
            .unwrap_or_else(|e| panic!("付随の情報（落ちた時に送る: {}）: {e}", !skip_send));
        let extra: CrashExtra = serde_json::from_str(&extra).unwrap();
        assert_eq!(extra.last_operation_kind, "crash-test");
        assert_eq!(extra.error_number, None);
        // 子は書いた後に終わる（macOS は minidumper が繋ぎの数の合図を送らないので、書いた後の受けが終わらせる。決め54）
        #[cfg(unix)]
        {
            let pid: i32 = std::fs::read_to_string(crashes.join("child.pid"))
                .unwrap()
                .trim()
                .parse()
                .unwrap();
            let until = Instant::now() + Duration::from_secs(10);
            // SAFETY: 信号0は工程の有無だけを問う
            while unsafe { libc::kill(pid, 0) } == 0 {
                if Instant::now() > until {
                    // SAFETY: 残った子を片づける
                    unsafe { libc::kill(pid, libc::SIGKILL) };
                    panic!("報告の子が落ちた後も終わらない");
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        let _ = std::fs::remove_file(&sock);
        let _ = std::fs::remove_dir_all(&crashes);
    }

    /// 同じ番号の異常検出は1日に1度だけ報告を作り、2度目からは前の報告のフォルダーを返す（一括の処理の品物ごとに
    /// 報告と書き終わりの待ちが積み上がらない。段1設計 決め52）。別の番号は別の報告。
    #[test]
    fn repeated_fault_reports_once_a_day() {
        use crate::crash::CrashReport;
        let crashes = super::clock::tempdir();
        let cr = CrashReport::new(None, &crashes, "1.0");
        let first = cr.request(Some("IMG-007"));
        let again = cr.request(Some("IMG-007"));
        assert_eq!(first, again, "同じ番号は前の報告のフォルダー");
        let other = cr.request(Some("IMG-008"));
        assert_ne!(first, other, "別の番号は別の報告");
        let dirs = std::fs::read_dir(&crashes).unwrap().count();
        assert_eq!(dirs, 2, "報告のフォルダーは番号ごとに1つ");
        let _ = std::fs::remove_dir_all(&crashes);
    }

    /// macOS の頼みの欄から報告のフォルダーを組む（印・欄・親が作ったフォルダーの3つを見る。段1設計 決め51 CR3）。
    #[test]
    fn live_dir_reads_the_report_folder() {
        use crate::crash::{live_dir, live_port_name, LIVE_KIND};
        let crashes = super::clock::tempdir();
        let id = uuid::Uuid::now_v7();
        let (hi, lo) = id.as_u64_pair();
        assert_eq!(
            live_dir(&crashes, LIVE_KIND, hi, Some(lo)),
            None,
            "親が作っていないフォルダーには書かない"
        );
        std::fs::create_dir_all(crashes.join(id.to_string())).unwrap();
        assert_eq!(
            live_dir(&crashes, LIVE_KIND, hi, Some(lo)),
            Some(crashes.join(id.to_string()))
        );
        assert_eq!(live_dir(&crashes, 0, hi, Some(lo)), None, "印が違う");
        assert_eq!(
            live_dir(&crashes, LIVE_KIND, hi, None),
            None,
            "下の64ビットが無い"
        );
        assert_eq!(
            live_port_name(std::path::Path::new("/tmp/a.sock"))
                .unwrap()
                .to_str()
                .unwrap(),
            "/tmp/a.sock.live"
        );
        let _ = std::fs::remove_dir_all(&crashes);
    }

    /// 落ちた時の中身は前もって組んで箱に置き、読むだけで送れる（段2設計 A17・M5）。
    #[test]
    fn crash_extra_prebuilt() {
        use crate::crash::{crash_message, Prebuilt, PREBUILT_CAP};
        let dir = std::path::Path::new("/tmp/x");
        let p = Prebuilt::new();
        assert!(p.read().is_empty());
        let a = crash_message("1.0", "export", dir);
        assert!(p.write(&a));
        assert_eq!(p.read(), &a[..]);
        let v: serde_json::Value = serde_json::from_slice(p.read()).unwrap();
        assert_eq!(v["extra"]["last_operation_kind"], "export");
        assert_eq!(v["extra"]["app_version"], "1.0");
        let b = crash_message("1.0", "import", dir);
        assert!(p.write(&b));
        assert_eq!(p.read(), &b[..]);
        let long = "x".repeat(PREBUILT_CAP * 2);
        assert!(crash_message("1.0", &long, dir).len() <= PREBUILT_CAP);
        assert!(!p.write(&vec![0u8; PREBUILT_CAP + 1]));
        assert_eq!(p.read(), &b[..], "入らない物は書かず、前の中身を残す");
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

    /// 落ちた時の報告の子のソケットの道（段1設計 決め41 (a)）：Linux は実行時の置き場（Flatpak はその下の
    /// `app/<識別子>`）、無いか長すぎればキャッシュ、どれも長すぎれば無し（Linux の `sun_path` は108バイト）。
    #[cfg(target_os = "linux")]
    #[test]
    fn crash_socket_path_prefers_the_runtime_dir() {
        use crate::crash::socket_path;
        use std::path::{Path, PathBuf};
        let cache = Path::new("/home/u/.cache/jp.nrsd.c2pa4cosplayer");
        let id = "jp.nrsd.c2pa4cosplayer";
        let run = Path::new("/run/user/1000");
        let name = "jp.nrsd.c2pa4cosplayer.crash.sock";
        assert_eq!(
            socket_path(cache, id, Some(run), None),
            Some(run.join(name))
        );
        assert_eq!(
            socket_path(cache, id, Some(run), Some(id)),
            Some(run.join("app").join(id).join(name))
        );
        assert_eq!(
            socket_path(cache, id, None, None),
            Some(cache.join("crash.sock"))
        );
        let long_run = PathBuf::from(format!("/{}", "r".repeat(100)));
        assert_eq!(
            socket_path(cache, id, Some(&long_run), None),
            Some(cache.join("crash.sock"))
        );
        // 終わりの NUL を除いて107バイトまで使う（`/` + 95字 + `/crash.sock` = 107）
        let fits = PathBuf::from(format!("/{}", "c".repeat(95)));
        assert_eq!(
            socket_path(&fits, id, None, None),
            Some(fits.join("crash.sock"))
        );
        let over = PathBuf::from(format!("/{}", "c".repeat(96)));
        assert_eq!(socket_path(&over, id, Some(&long_run), None), None);
    }

    /// 本体は子の待ち受けが遅れても繋がる（決め41 (b)）。待ち受けの前の一度だけの繋ぎ（今の `init` の形）は繋がらない。
    #[test]
    fn crash_client_waits_for_a_late_server() {
        use minidumper::{
            Client, Error, LoopAction, MinidumpBinary, Server, ServerHandler, SocketName,
        };
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::time::Duration;
        struct Noop;
        impl ServerHandler for Noop {
            fn create_minidump_file(
                &self,
            ) -> Result<(std::fs::File, std::path::PathBuf), std::io::Error> {
                Err(std::io::Error::other("not in this test"))
            }
            fn on_minidump_created(&self, _r: Result<MinidumpBinary, Error>) -> LoopAction {
                LoopAction::Continue
            }
            fn on_message(&self, _kind: u32, _buffer: Vec<u8>) {}
        }
        let dir = super::clock::tempdir();
        let sock = dir.join("c.sock");
        assert!(
            Client::with_name(SocketName::Path(&sock)).is_err(),
            "待ち受けの前は繋がらない"
        );
        let shutdown = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                let mut server = Server::with_name(SocketName::Path(&sock)).unwrap();
                let _ = server.run(Box::new(Noop), &shutdown, None);
            });
            let c = crate::crash::connect_retry(&sock, 50, Duration::from_millis(100));
            shutdown.store(true, Ordering::SeqCst);
            assert!(c.is_some(), "遅れて立った待ち受けに繋がる");
        });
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

/// 段1設計 決め47（(33b-3)）：文言の置き場を受けて1つの鍵を当てるだけの口。工程全体の文言の置き場（`init`）を触らない
/// （App の組み立ての前の窓が使い、試験は1つの工程で並んで走る）。
pub mod text_in_tests {
    use crate::text::{text, text_in, Lang};
    use std::collections::BTreeMap;

    #[test]
    fn text_in_reads_one_file_without_touching_the_store() {
        let dir = crate::testing::tempdir("text-in");
        std::fs::write(
            dir.join("ja.json"),
            r#"{"core.x.hello": "こんにちは {name}"}"#,
        )
        .unwrap();
        let args = BTreeMap::from([("name".to_string(), "あや".to_string())]);
        let before = text("core.x.hello", &args, Lang::Ja);
        assert_eq!(
            text_in(&dir, "core.x.hello", &args, Lang::Ja).as_deref(),
            Some("こんにちは あや")
        );
        assert_eq!(text_in(&dir, "core.x.other", &args, Lang::Ja), None);
        // en.json が無い・置き場が無い
        assert_eq!(text_in(&dir, "core.x.hello", &args, Lang::En), None);
        assert_eq!(
            text_in(&dir.join("none"), "core.x.hello", &args, Lang::Ja),
            None
        );
        // 工程全体の置き場は変わらない（その置き場に無い鍵は鍵のまま）
        assert_eq!(before, "core.x.hello");
        assert_eq!(text("core.x.hello", &args, Lang::Ja), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// L1 の作業の場所の後始末（試験の設計書 04。段1設計 決め42、段2設計 決め42 の 4）。
pub mod testing {
    use crate::testing::{sweep_dirs, sweep_stale_test_dirs};
    use std::time::{Duration, SystemTime};

    /// 境より前のフォルダーだけを前置きで選んで消し、ファイル・別の前置き・記号のリンクとその先は残す。門は前置きごとに1回。
    #[test]
    fn sweep_removes_only_old_dirs_once() {
        let root = super::clock::tempdir();
        let p = "c2pa4cosplayer-sweep-";
        let dir = root.join(format!("{p}a"));
        std::fs::create_dir_all(dir.join("inner")).unwrap();
        std::fs::write(dir.join("inner/x.json"), b"{}").unwrap();
        // 本番の取り込みの zip の形（前置きの合うファイル）
        let file = root.join(format!("{p}import.zip"));
        std::fs::write(&file, b"PK").unwrap();
        let other = root.join("c2pa4cosplayer-other-b");
        std::fs::create_dir(&other).unwrap();
        #[cfg(unix)]
        let (link, target) = {
            let target = root.join("target-of-link");
            std::fs::create_dir(&target).unwrap();
            let link = root.join(format!("{p}link"));
            std::os::unix::fs::symlink(&target, &link).unwrap();
            (link, target)
        };
        let hour = Duration::from_secs(60 * 60);

        // 境が1時間前なら、どれも新しいので残る
        sweep_dirs(&root, p, SystemTime::now() - hour);
        assert!(
            dir.join("inner/x.json").is_file(),
            "新しいフォルダーを消した"
        );

        // 境が1時間先なら、前置きの合うフォルダーだけが消える
        sweep_dirs(&root, p, SystemTime::now() + hour);
        assert!(!dir.exists(), "古いフォルダーが残った");
        assert!(file.is_file(), "前置きの合うファイルを消した");
        assert!(other.is_dir(), "別の前置きのフォルダーを消した");
        #[cfg(unix)]
        {
            assert!(
                std::fs::symlink_metadata(&link).is_ok(),
                "前置きの合う記号のリンクを消した"
            );
            assert!(target.is_dir(), "記号のリンクの先を消した");
        }

        // 門：同じ前置きで1度目は掃き、2度目は掃かない
        let q = format!("c2pa4cosplayer-sweep-once-{}-", uuid::Uuid::now_v7());
        assert!(sweep_stale_test_dirs(&q), "1度目に掃かなかった");
        assert!(!sweep_stale_test_dirs(&q), "2度目も掃いた");
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// 記録の既定の絞り（段1設計 決め49・50）：ONNX Runtime の内部の INFO（`ort::logging`）と、DHT の部品の受けの口の警告
/// （`mainline::rpc::socket`。Windows では受けの時間切れのたびに書く）は書かず、それらの警告・誤りとほかの INFO は書く。
#[test]
fn default_filter_drops_onnx_runtime_info() {
    #[derive(Clone, Default)]
    struct Buf(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);
    impl std::io::Write for Buf {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(b);
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let buf = Buf::default();
    let w = buf.clone();
    let sub = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new(
            crate::logging::DEFAULT_FILTER,
        ))
        .with_writer(move || w.clone())
        .with_ansi(false)
        .finish();
    // その糸の間だけの subscriber（並んで走る試験の大域の記録に触らない）
    tracing::subscriber::with_default(sub, || {
        tracing::info!(target: "ort::logging", "graph transformer noise");
        tracing::warn!(target: "ort::logging", "gpu discovery warning");
        tracing::info!(target: "core_mark::onnx", "onnx model loaded");
        tracing::warn!(target: "mainline::rpc::socket", "udp read timed out");
        tracing::warn!(target: "mainline::rpc", "rpc warning kept");
        tracing::error!(target: "mainline::rpc", "bootstrap error kept");
    });
    let out = String::from_utf8(buf.0.lock().unwrap().clone()).unwrap();
    assert!(!out.contains("graph transformer noise"), "{out}");
    assert!(out.contains("gpu discovery warning"), "{out}");
    assert!(out.contains("onnx model loaded"), "{out}");
    assert!(!out.contains("udp read timed out"), "{out}");
    assert!(out.contains("rpc warning kept"), "{out}");
    assert!(out.contains("bootstrap error kept"), "{out}");
}

/// 決め58：一時のフォルダーの下の名は、同じ工程で並んだ呼び手でも重ならない（名を時刻だけで作ると、片方の後始末が
/// もう片方の物を消す）。
#[test]
fn unique_temp_path_never_repeats_across_threads() {
    use crate::atomic::unique_temp_path;
    let handles: Vec<_> = (0..8)
        .map(|_| {
            std::thread::spawn(|| {
                (0..500)
                    .map(|_| unique_temp_path("c2pa4cosplayer-uniq-"))
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    let all: Vec<std::path::PathBuf> = handles
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let distinct: std::collections::BTreeSet<_> = all.iter().collect();
    assert_eq!(distinct.len(), 8 * 500);
    for p in &all {
        assert_eq!(p.parent(), Some(std::env::temp_dir().as_path()));
        let name = p.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("c2pa4cosplayer-uniq-"), "{name}");
        assert!(!name.contains('.'), "拡張子は呼び手が足す：{name}");
    }
}
