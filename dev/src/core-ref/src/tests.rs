// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。tough の editor で TUF の置き場を作り、手元の HTTP で配る。

use std::path::PathBuf;
use std::sync::Arc;

use core_common::error::Category;
use core_net::sources::CheckKind;

use core_store::schema::Schema;

use url::Url;

use crate::bundle::{parse_front_matter, schema_id_of, Correction, RefBundle};
use crate::consent::ConsentState;
use crate::fetch::{BundleSource, Outcome};
use crate::store::Store;
use crate::testing::*;
use crate::writer::{BundleSigner, Writer};

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("ref")
}

use crate::testing::TestClient as App;

fn app(bases: &[Url], root: &[u8], consented: bool) -> App {
    app_in(tempdir(), bases, root, consented)
}

/// 同じ手元の置き場で、取得先だけを替えた app（決め26 の戻しの試験）。
fn app_in(data: PathBuf, bases: &[Url], root: &[u8], consented: bool) -> App {
    test_client(data, None, bases, root, consented)
}

fn is(e: &core_common::error::Event, n: u16) -> bool {
    e.category == Category::REF && e.number == n
}

fn rejected(o: Outcome) -> core_common::error::Event {
    match o {
        Outcome::Rejected(e) => e,
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[test]
fn schema_ids_and_front_matter() {
    assert_eq!(
        schema_id_of("platforms.json").as_deref(),
        Some("nrsd.ref.platforms/1")
    );
    assert_eq!(
        schema_id_of("minimum-version.json").as_deref(),
        Some("nrsd.ref.minimum_version/1")
    );
    assert_eq!(
        schema_id_of("rdap-bootstrap/dns.json").as_deref(),
        Some("nrsd.ref.rdap-bootstrap/1")
    );
    assert_eq!(schema_id_of("templates/dmca.en.md"), None);
    let d = parse_front_matter("---\nkind: dmca\nversion: \"2\"\n---\nbody line\n");
    assert_eq!(d.front.get("kind").map(String::as_str), Some("dmca"));
    assert_eq!(d.front.get("version").map(String::as_str), Some("2"));
    assert_eq!(d.body, "body line\n");
    assert_eq!(parse_front_matter("plain").body, "plain");
}

#[test]
fn refresh_updates_from_network_then_up_to_date() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let base = serve(repo.dir.clone());
    let a = app(&[base], &repo.root, true);
    assert_eq!(a.store.current_version(), 0);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let b = a.store.current().unwrap();
    assert_eq!(b.version(), 1);
    assert_eq!(b.platforms().len(), 1);
    assert_eq!(b.platform_rules()[0].hosts.len(), 2);
    assert_eq!(b.tsa()[0].id, "digicert", "order で並ぶ");
    // 第3章 4・第8章 3.4：`retired` は任意の欄（無ければ偽）。退役した行も消えずに残る。
    assert!(!b.tsa()[0].retired);
    assert_eq!(b.tsa()[1].id, "freetsa");
    assert!(b.tsa()[1].retired);
    assert_eq!(b.holidays()["JP"].len(), 2);
    assert_eq!(b.minimum_version().unwrap().app, "0.1.0");
    assert_eq!(b.terms().unwrap().version, "1");
    assert_eq!(b.clearurls().unwrap().providers[0].rules.len(), 3);
    assert!(b.rdap_bootstrap("dns").is_some());
    assert_eq!(b.vex().unwrap()["document"]["csaf_version"], "2.0");
    assert_eq!(b.template("dmca", "en").unwrap().front["kind"], "dmca");
    assert!(b.text("common", "ja").unwrap().body.contains("{handle}"));
    assert!(b.terms_text("ja").is_some());
    assert!(b
        .index
        .attestation
        .as_deref()
        .unwrap()
        .contains("CERTIFICATE"));
    assert!(
        a.data.join("reference/1/platforms.json.zst").exists(),
        "圧縮の原本も置く"
    );
    assert!(a.data.join("tuf/timestamp.json").exists() && a.data.join("tuf/1.root.json").exists());
    assert!(a.sources.last_checked(CheckKind::Ref).is_some());
    assert!(a.store.stale_check().is_none());
    assert!(!a.store.reference_expired());
    assert!(matches!(a.fetcher.refresh(), Outcome::UpToDate));
    // 最低限の版は参照情報と更新の案内の大きい方（第9章 4.2）
    let rel = a.fetcher.release_minimum_version();
    assert_eq!(
        rel.as_ref().map(ToString::to_string).as_deref(),
        Some("0.2.0")
    );
    assert_eq!(a.store.minimum_version(rel).unwrap().to_string(), "0.2.0");
}

#[test]
fn refresh_requires_consent_but_update_check_does_not() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let base = serve(repo.dir.clone());
    let a = app(&[base], &repo.root, false);
    assert!(matches!(a.fetcher.refresh(), Outcome::NotConsented));
    assert_eq!(a.store.current_version(), 0);
    let manifest = serde_json::json!({"version":"1.2.3","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}});
    let v = a
        .fetcher
        .verify_update_manifest(&serde_json::to_vec(&manifest).unwrap(), "linux-x86_64")
        .unwrap();
    assert_eq!(v.version.to_string(), "1.2.3");
    assert_eq!(v.sha256, crate::sha256_hex(b"binary"));
    assert_eq!(v.minimum_version.unwrap().to_string(), "0.2.0");
    assert!(a.sources.last_checked(CheckKind::Update).is_some());
    let wrong = serde_json::json!({"version":"9.9.9","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}});
    assert!(is(
        &a.fetcher
            .verify_update_manifest(&serde_json::to_vec(&wrong).unwrap(), "linux-x86_64")
            .unwrap_err(),
        8
    ));
    assert!(is(
        &a.fetcher
            .verify_update_manifest(&serde_json::to_vec(&manifest).unwrap(), "windows-x86_64")
            .unwrap_err(),
        8
    ));
    assert!(is(
        &a.fetcher
            .verify_update_manifest(b"{}", "linux-x86_64")
            .unwrap_err(),
        8
    ));
    // 拒否
    a.consent
        .consent(&ConsentState {
            version: Some("1".into()),
            at: None,
            declined: true,
            language: None,
        })
        .unwrap();
    assert!(matches!(a.fetcher.refresh(), Outcome::NotConsented));
    assert!(!a.consent.is_consented(&a.store));
}

#[test]
fn refresh_reports_stale_when_no_source_reachable() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(
        &[Url::parse("http://127.0.0.1:9/").unwrap()],
        &repo.root,
        true,
    );
    assert!(matches!(a.fetcher.refresh(), Outcome::Stale(None)));
    assert_eq!(a.sources.ordered()[0].failures, 1);
}

/// 読み取り専用（第9章 4.4）にする：同意の記録の移行を失敗させる（core-store の試験と同じ道）。
fn make_read_only(a: &App) {
    a.schema.register_migration(
        "nrsd.consent",
        1,
        2,
        Box::new(|v| Ok(serde_json::json!({"schema": "nrsd.consent/2", "broken": v}))),
    );
    let paths = core_store::paths::Paths::new(&a.data, &a.data.join("cache"), &a.data.join("logs"));
    let e = a.schema.migrate_all(&paths, "0.0.0").unwrap_err();
    assert_eq!((e.category, e.number), (Category::STO, 13));
}

/// 読み取り専用の間は同意も包みも書かない（第9章 4.4。段1設計 決め13・15）。
#[test]
fn read_only_refuses_consent_and_bundle_writes() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    make_read_only(&a);
    let e = a
        .consent
        .consent(&ConsentState {
            declined: true,
            ..Default::default()
        })
        .unwrap_err();
    assert_eq!((e.category, e.number), (Category::STO, 13), "{e:?}");
    let o = a.fetcher.refresh();
    assert!(
        !a.data.join("reference/1").exists(),
        "包みを書かない：{o:?}"
    );
    assert!(!a.data.join("reference/latest.json").exists());
    assert_eq!(a.store.current_version(), 0);
}

/// 今の `latest.json`（`schema` の欄が無い）も読め、書き直すと `nrsd.ref_latest/1` が付く（段1設計 決め14）。
#[test]
fn latest_without_schema_reads_and_gets_schema_on_write() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let p = a.data.join("reference/latest.json");
    let mut v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    v.as_object_mut().unwrap().remove("schema");
    std::fs::write(&p, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(a.store.current_version(), 1, "schema の無い今の形も読める");
    a.store.set_stale_check(Some("2026-12-10".into())).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["schema"], "nrsd.ref_latest/1");
    assert_eq!(v["stale_check"], "2026-12-10");
}

/// 委任の期限から30日を過ぎたら G-17 にも示す印（第8章 3.4 の表の5。段1設計 決め17）。
#[test]
fn reference_overdue_after_30_days() {
    let data = tempdir();
    let store = Store::open(&data, None, Arc::new(Schema::new()));
    let write = |days_ago: i64| {
        let t = jiff::Timestamp::now()
            .checked_sub(jiff::SignedDuration::from_hours(days_ago * 24))
            .unwrap();
        std::fs::create_dir_all(data.join("reference")).unwrap();
        std::fs::write(
            data.join("reference/latest.json"),
            serde_json::to_vec(&serde_json::json!({
                "schema": "nrsd.ref_latest/1",
                "version": 1,
                "index_sha256": "0".repeat(64),
                "reference_expiry": t.to_string(),
            }))
            .unwrap(),
        )
        .unwrap();
    };
    write(29);
    assert!(store.reference_expired());
    assert!(!store.reference_overdue(), "29日はまだ");
    write(31);
    assert!(store.reference_overdue(), "31日は過ぎた");
}

/// 途中で落ちた取り込みの残り（手元より新しい版のフォルダー、前の形の `<版>.tmp`）は次の取り込みで消える。
/// 手元の版のフォルダーは残す（作品が固定した版。第5章 4）（段1設計 決め15）。
#[test]
fn unfinished_install_leftovers_are_removed() {
    let key = gen_key();
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let v2 = build_repo(&tempdir(), &key, Opts::v(2));
    let a = app(&[serve(v1.dir.clone())], &v1.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    std::fs::create_dir_all(a.data.join("reference/9/x")).unwrap();
    std::fs::create_dir_all(a.data.join("reference/3.tmp")).unwrap();
    let zip = export_dir(&v2.dir, 2);
    assert!(matches!(a.fetcher.import_bundle(&zip), Outcome::Updated(2)));
    assert!(!a.data.join("reference/9").exists());
    assert!(!a.data.join("reference/3.tmp").exists());
    assert!(a.data.join("reference/1").exists(), "前の版は残す");
    assert_eq!(a.store.current_version(), 2);
}

#[test]
fn older_or_same_version_is_rejected() {
    let key = gen_key();
    let v2 = build_repo(&tempdir(), &key, Opts::v(2));
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(v2.dir.clone())], &v2.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(2)));
    // 古い版の包みをファイルから
    let zip = export_dir(&v1.dir, 1);
    assert!(is(&rejected(a.fetcher.import_bundle(&zip)), 4));
    assert_eq!(a.store.current_version(), 2);
    // 網の案内が古い版を返す
    let b = app(&[serve(v1.dir.clone())], &v1.root, true);
    assert!(matches!(b.fetcher.refresh(), Outcome::Updated(1)));
    let b2 = Store::open(&b.data, None, Arc::new(Schema::new()));
    assert_eq!(b2.current_version(), 1);
}

#[test]
fn tampered_file_is_rejected() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let p = repo.dir.join("reference/1/platforms.json.zst");
    let mut b = std::fs::read(&p).unwrap();
    b.push(0);
    std::fs::write(&p, b).unwrap();
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 5));
    assert_eq!(a.store.current_version(), 0, "包み全体を使わない");
    assert_eq!(
        a.sources.ordered()[0].failures,
        1,
        "中身が通らない取得先は後ろに回す"
    );
}

#[test]
fn tampered_metadata_is_rejected() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    // snapshot を書き換える（署名が合わなくなる）
    let p = repo.dir.join("tuf/1.snapshot.json");
    let s = std::fs::read_to_string(&p)
        .unwrap()
        .replace("\"version\": 1", "\"version\": 2");
    std::fs::write(&p, s).unwrap();
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 3));
    // 別の鍵の root を信頼の起点にすると通らない
    let repo2 = build_repo(&tempdir(), &key, Opts::v(1));
    let other = build_repo(&tempdir(), &gen_key(), Opts::v(1));
    let b = app(&[serve(repo2.dir.clone())], &other.root, true);
    assert!(is(&rejected(b.fetcher.refresh()), 3));
}

#[test]
fn oversized_bundle_is_rejected() {
    let key = gen_key();
    let mut files = fixture_files("x");
    files.push(("big.json".into(), vec![b'0'; 1024 * 1024 + 1]));
    let signer: Arc<dyn BundleSigner> = Arc::new(SoftSigner(key));
    let e = Writer::write_bundle(
        &tempdir(),
        &files,
        &[],
        1,
        "2026-10-03T00:00:00Z",
        120,
        Vec::new(),
        signer,
        1,
    )
    .unwrap_err();
    assert!(is(&e, 2));
}

#[test]
fn expired_timestamp_fails_from_network_but_imports_with_stale_mark() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.timestamp_days = -1;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 9));
    assert_eq!(a.store.current_version(), 0);
    let zip = export_dir(&repo.dir, 1);
    assert!(matches!(a.fetcher.import_bundle(&zip), Outcome::Updated(1)));
    assert!(a.store.stale_check().is_some(), "確かめの日付が古い印");
    // 受けた時の UTC の RFC 3339（第1章 10.7。段1設計 決め23）
    let mark = a.store.stale_check().unwrap();
    assert!(
        time::OffsetDateTime::parse(&mark, &time::format_description::well_known::Rfc3339).is_ok(),
        "{mark}"
    );
    // 網から取れた時に印は消える（同じ版なら UpToDate で消す）
    let good = build_repo(&tempdir(), &key, Opts::v(1));
    let b = app(&[serve(good.dir.clone())], &good.root, true);
    assert!(matches!(b.fetcher.import_bundle(&zip), Outcome::Updated(1)));
    assert!(b.store.stale_check().is_some());
    assert!(matches!(b.fetcher.refresh(), Outcome::UpToDate));
    assert!(b.store.stale_check().is_none());
}

#[test]
fn expired_reference_role_is_marked_not_rejected() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.reference_days = -1;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    // 落ちた時に返った値（Stale か Rejected と誤りの番号）を出す（2026-12-27 の CI の回で1度だけ落ちた。訳を読むため）
    let got = a.fetcher.refresh();
    assert!(matches!(got, Outcome::Updated(1)), "{got:?}");
    assert!(a.store.reference_expired(), "REF-006 は印だけ");
    assert!(a.store.reference_expiry().is_some());
}

/// 決め25：網から取った更新の確かめで委任 `release` が切れていれば、timestamp の切れと同じ REF-009（第9章 4.3）。
/// 期限を見ない読み方（持ち出しキット・ファイル）は受け入れ、参照情報の取得は委任 `release` に依らない。
#[test]
fn expired_release_role_fails_update_check_from_network_only() {
    use crate::tuf::{BundleVerifier, Tough};
    let key = gen_key();
    let mut o = Opts::v(1);
    o.release_days = -1;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    let manifest = serde_json::to_vec(&serde_json::json!({"version":"1.2.3","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}})).unwrap();
    assert!(is(
        &a.fetcher
            .verify_update_manifest(&manifest, "linux-x86_64")
            .unwrap_err(),
        9
    ));
    // 参照情報の取得は委任 release を使わない
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    // 期限を見ない読み方では受け入れる
    let loaded = Tough.verify(&repo.root, &a.store.tuf_set(), false).unwrap();
    let v =
        crate::update::verify_manifest(&Schema::new(), &loaded, &manifest, "linux-x86_64").unwrap();
    assert_eq!(v.version.to_string(), "1.2.3");
}

fn update_manifest_bytes() -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({"version":"1.2.3","notes":"n","pub_date":"2026-10-03T00:00:00Z","platforms":{"linux-x86_64":{"signature":"sig","url":"https://example.org/dist/app.AppImage"}}})).unwrap()
}

/// 決め26 (a)：網から取った組の版が、前に網で検証した版より小さければ REF-003（戻し。第9章 4.3）。
#[test]
fn network_rollback_is_refused() {
    let key = gen_key();
    let new = build_repo(&tempdir(), &key, Opts::v(2));
    let old = build_repo(&tempdir(), &key, Opts::v(1));
    let m = update_manifest_bytes();
    let a = app(&[serve(new.dir.clone())], &new.root, false);
    a.fetcher
        .verify_update_manifest(&m, "linux-x86_64")
        .unwrap();
    let seen = a.store.tuf_seen().expect("網で検証した版の記録");
    assert_eq!((seen.timestamp_version, seen.snapshot_version), (2, 2));
    // 同じ手元で、古い組（版1。署名は正しく期限の内）を出す取得先だけにする（取得先の状態の記録は前の取得先を
    // 並びに残すので消す。core-net の Sources::open）
    std::fs::remove_file(a.data.join("state").join("fetch-state.json")).unwrap();
    let b = app_in(a.data.clone(), &[serve(old.dir.clone())], &new.root, false);
    assert!(is(
        &b.fetcher
            .verify_update_manifest(&m, "linux-x86_64")
            .unwrap_err(),
        3
    ));
    assert_eq!(
        b.store.tuf_seen().unwrap().snapshot_version,
        2,
        "記録は戻らない"
    );
}

/// 決め28 (2)：root が進み timestamp・snapshot の鍵が替われば、前の版を捨てて小さい版を受ける（TUF の仕様 5.3.11）。
/// root が進まなければ鍵が違っても REF-003（入れ替えの前の組の出し直し）。欄の無い前の記録は決め26 のとおり。
#[test]
fn seen_record_resets_only_when_the_root_advances_with_new_online_keys() {
    use crate::fetch::{next_seen, SeenNow};
    use crate::store::TufSeen;
    let k = |s: &str| vec![s.to_string()];
    let now = |ts: u64, root: u64, key: &str| SeenNow {
        timestamp_version: ts,
        snapshot_version: ts,
        root_version: root,
        timestamp_keyids: k(key),
        snapshot_keyids: k(key),
        release_minimum: None,
        checked_at: "2026-12-17T00:00:00Z".into(),
    };
    let seen = |ts: u64, root: Option<u64>, key: Option<&str>| TufSeen {
        schema: None,
        timestamp_version: ts,
        snapshot_version: ts,
        release_minimum: None,
        checked_at: "2026-12-16T00:00:00Z".into(),
        root_version: root,
        timestamp_keyids: key.map(k),
        snapshot_keyids: key.map(k),
    };
    // 漏れた鍵で 999 まで進められた記録。root 3 で鍵 bb に替えた組（版6）を受け、記録は今の値になる
    let prev = seen(999, Some(2), Some("aa"));
    let next = next_seen(Some(&prev), &now(6, 3, "bb")).unwrap();
    assert_eq!((next.timestamp_version, next.root_version), (6, Some(3)));
    assert_eq!(next.timestamp_keyids, Some(k("bb")));
    // root が進まなければ、鍵が違っても小さい版は断る
    assert!(is(
        &next_seen(Some(&prev), &now(6, 2, "bb")).unwrap_err(),
        3
    ));
    // root が進んでも鍵が同じなら比べる
    assert!(is(
        &next_seen(Some(&prev), &now(6, 3, "aa")).unwrap_err(),
        3
    ));
    // snapshot の鍵だけが替わっても捨てる
    let mut only_snapshot = now(6, 3, "aa");
    only_snapshot.snapshot_keyids = k("bb");
    assert!(next_seen(Some(&prev), &only_snapshot).is_ok());
    // root の版と鍵の番号の無い前の記録は決め26 のとおり比べ、書く時に足す
    let old = seen(5, None, None);
    assert!(is(&next_seen(Some(&old), &now(4, 3, "bb")).unwrap_err(), 3));
    let next = next_seen(Some(&old), &now(7, 3, "bb")).unwrap();
    assert_eq!((next.timestamp_version, next.root_version), (7, Some(3)));
    // 網の root が記録より古い時は、記録の root の版と鍵の番号を戻さない
    let next = next_seen(Some(&seen(5, Some(4), Some("cc"))), &now(6, 3, "bb")).unwrap();
    assert_eq!(
        (next.root_version, next.timestamp_keyids),
        (Some(4), Some(k("cc")))
    );
}

/// 決め28 (3)：網の確かめの後に、組の root の連なり（起点より新しい版）が手元の `tuf/` に書かれ（TUF の仕様 5.3.8）、
/// 記録に root の版と鍵の番号が残る。
#[test]
fn network_check_persists_the_root_chain() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    add_root(&repo.dir, &key, 2);
    let a = app(&[serve(repo.dir.clone())], &repo.root, false);
    a.fetcher
        .verify_update_manifest(&update_manifest_bytes(), "linux-x86_64")
        .unwrap();
    assert!(
        a.data.join("tuf/2.root.json").exists(),
        "root 2 が手元に無い"
    );
    assert!(
        !a.data.join("tuf/1.root.json").exists(),
        "起点の版は書かない"
    );
    let seen = a.store.tuf_seen().unwrap();
    assert_eq!(seen.root_version, Some(2));
    assert_eq!(seen.timestamp_keyids.map(|k| k.len()), Some(1));
}

/// 決め28 (4)：root の鍵を両方失った後の新しい連なり（第1章 18.3 の4）。手元に前の連なりの root 1・2 があっても、
/// 同梱の組の root 3（前の最新の次の版、別の鍵）を起点にして網の組を確かめられる。前の版のアプリは確かめられない。
#[test]
fn bundled_new_chain_anchors_over_the_stored_old_chain() {
    let m = update_manifest_bytes();
    let old_key = gen_key();
    let old = build_repo(&tempdir(), &old_key, Opts::v(1));
    let old2 = add_root(&old.dir, &old_key, 2);
    let new_key = gen_key();
    let new = build_repo(
        &tempdir(),
        &new_key,
        Opts {
            root_version: 3,
            ..Opts::v(1)
        },
    );
    let data = tempdir();
    let tuf = data.join("tuf");
    std::fs::create_dir_all(&tuf).unwrap();
    std::fs::write(tuf.join("1.root.json"), &old.root).unwrap();
    std::fs::write(tuf.join("2.root.json"), &old2).unwrap();
    // 新しい版のアプリ：同梱は新しい連なりの置き場、埋め込みの root は前の連なりの版1（bundle_assets.py の形）
    let a = test_client(
        data,
        Some(&new.dir),
        &[serve(new.dir.clone())],
        &old.root,
        false,
    );
    a.fetcher
        .verify_update_manifest(&m, "linux-x86_64")
        .unwrap();
    // 前の版のアプリ（同梱は前の連なり）は新しい連なりの組を確かめられない
    let b = test_client(
        tempdir(),
        Some(&old.dir),
        &[serve(new.dir.clone())],
        &old.root,
        false,
    );
    assert!(is(
        &b.fetcher
            .verify_update_manifest(&m, "linux-x86_64")
            .unwrap_err(),
        3
    ));
}

/// 決め26 (b)：同意せず参照情報を取らない利用者にも、網の更新の確かめで検証した委任 release の最低限の版が残り、
/// 起動の確かめ（`release_minimum_version`）が読む（第9章 4.2）。
#[test]
fn update_check_keeps_the_release_minimum() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(repo.dir.clone())], &repo.root, false);
    assert_eq!(a.fetcher.release_minimum_version(), None, "手元の組が無い");
    a.fetcher
        .verify_update_manifest(&update_manifest_bytes(), "linux-x86_64")
        .unwrap();
    assert_eq!(
        a.fetcher
            .release_minimum_version()
            .map(|v| v.to_string())
            .as_deref(),
        Some("0.2.0")
    );
}

#[test]
fn file_not_matching_schema_is_rejected() {
    let key = gen_key();
    let mut o = Opts::v(1);
    o.files.retain(|(p, _)| p != "platforms.json");
    o.files.push((
        "platforms.json".into(),
        br#"{"schema":"nrsd.ref.platforms/1","rows":[{"id":"x"}]}"#.to_vec(),
    ));
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(is(&rejected(a.fetcher.refresh()), 10));
    assert_eq!(a.store.current_version(), 0);
}

/// 段1設計 決め21（2026-12-11）：VEX は勧告がある時だけ置く。勧告0件、または製品の木の無い vex.json の包みは
/// 形 `nrsd.ref.vex/1`（OASIS CSAF 2.0 の 4.5）に合わず取り込まない。vex.json の無い包みは取り込めて `vex()` が無い。
#[test]
fn vex_without_advisories_is_rejected_and_absent_vex_is_fine() {
    let key = gen_key();
    let mut empty = vex_doc("0.1.0");
    empty["vulnerabilities"] = serde_json::json!([]);
    let mut no_tree = vex_doc("0.1.0");
    no_tree.as_object_mut().unwrap().remove("product_tree");
    for bad in [empty, no_tree] {
        let mut o = Opts::v(1);
        o.files.retain(|(p, _)| p != "vex.json");
        o.files
            .push(("vex.json".into(), serde_json::to_vec(&bad).unwrap()));
        let repo = build_repo(&tempdir(), &key, o);
        let a = app(&[serve(repo.dir.clone())], &repo.root, true);
        assert!(is(&rejected(a.fetcher.refresh()), 10), "{bad}");
        assert_eq!(a.store.current_version(), 0);
    }
    let mut o = Opts::v(1);
    o.files.retain(|(p, _)| p != "vex.json");
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    assert!(a.store.current().unwrap().vex().is_none());
}

#[test]
fn export_import_roundtrip_and_bad_zip() {
    let key = gen_key();
    let repo = build_repo(&tempdir(), &key, Opts::v(3));
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(3)));
    let zip = a.fetcher.export_bundle().unwrap();
    let b = app(
        &[Url::parse("http://127.0.0.1:9/").unwrap()],
        &repo.root,
        true,
    );
    assert!(matches!(b.fetcher.import_bundle(&zip), Outcome::Updated(3)));
    assert_eq!(b.store.current().unwrap().platforms().len(), 1);
    assert!(
        b.store.stale_check().is_none(),
        "timestamp が有効なら印は無い"
    );
    assert!(is(&rejected(b.fetcher.import_bundle(b"not a zip")), 11));
    // BundleSource（同期）から届く包みは網より新しければそれを使う
    struct Mem(Vec<u8>);
    impl BundleSource for Mem {
        fn latest(&self) -> Option<(u32, Vec<u8>)> {
            Some((3, self.0.clone()))
        }
    }
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let mut c = app(&[serve(v1.dir.clone())], &repo.root, true);
    c.fetcher.add_source(Box::new(Mem(zip)));
    assert!(matches!(c.fetcher.refresh(), Outcome::Updated(3)));
}

/// 段1設計 決め19（2026-12-10）：期限の表の行の任意の欄（第22条の印・通知の種類）は、あっても無くても
/// 取り込みの形の確かめを通り、無い行は既定（偽・両方）で読める。
#[test]
fn deadline_rows_with_and_without_conditions_install_and_read() {
    let key = gen_key();
    let mut o = Opts::v(1);
    let mut files = fixture_files("x");
    let rows = serde_json::json!({"schema":"nrsd.ref.deadlines/1","rows":[
        {"id":"jp7","country":"JP","venue_kind":"platform","trigger":"filed","days":7,"unit":"calendar",
         "basis":"b","text":{"ja":"7日","zh":"7天","en":"7 days"},"jp_art22":true},
        {"id":"us10","country":"US","venue_kind":"*","trigger":"counter_notice","days":10,"unit":"business",
         "basis":"b","text":{"ja":"10","zh":"10","en":"10"},"notice":"copyright"},
        {"id":"jp_inq","country":"JP","venue_kind":"*","trigger":"response","days":7,"unit":"calendar",
         "basis":"b","text":{"ja":"照会","zh":"询问","en":"inquiry"}}]});
    for f in files.iter_mut() {
        if f.0 == "deadlines.json" {
            f.1 = serde_json::to_vec_pretty(&rows).unwrap();
        }
    }
    o.files = files;
    let repo = build_repo(&tempdir(), &key, o);
    let a = app(&[serve(repo.dir.clone())], &repo.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let d = a.store.current().unwrap().deadlines();
    assert_eq!(d.len(), 3);
    assert!(d[0].jp_art22 && d[0].notice.is_none());
    assert!(!d[1].jp_art22 && d[1].notice.as_deref() == Some("copyright"));
    assert!(!d[2].jp_art22 && d[2].notice.is_none());
}

#[test]
fn store_pinned_corrections_and_bundled() {
    let key = gen_key();
    let v1 = build_repo(&tempdir(), &key, Opts::v(1));
    let a = app(&[serve(v1.dir.clone())], &v1.root, true);
    assert!(matches!(a.fetcher.refresh(), Outcome::Updated(1)));
    let mut o = Opts::v(2);
    o.files = fixture_files("changed");
    let v2dir = tempdir();
    let v2 = build_repo(&v2dir, &key, o);
    // 訂正の印を目録に付けてから配る形（M-01）
    let idx = RefBundle::open(&v2.dir.join("reference/2")).unwrap().index;
    let marked = Writer::mark_errata(
        idx,
        vec![Correction {
            file: "notices.json".into(),
            since: 1,
            fixed: 2,
            reason: text3("誤り"),
        }],
    );
    assert_eq!(marked.corrections.len(), 1);
    // 決め20：同じファイルの別の訂正（別の `fixed`）は残し、同じ `fixed` は置き換える（mark_errata_keeps_rows_of_other_fixed）
    let again = Writer::mark_errata(
        marked.clone(),
        vec![
            Correction {
                file: "notices.json".into(),
                since: 2,
                fixed: 3,
                reason: text3("2度目の誤り"),
            },
            Correction {
                file: "notices.json".into(),
                since: 1,
                fixed: 2,
                reason: text3("理由を直した"),
            },
        ],
    );
    assert_eq!(again.corrections.len(), 2);
    assert!(again
        .corrections
        .iter()
        .any(|c| c.fixed == 2 && c.reason == text3("理由を直した")));
    assert!(again.corrections.iter().any(|c| c.fixed == 3));
    let warns = Writer::budget_check(&marked);
    assert!(warns.is_empty());
    let diff = Writer::diff_bundle(
        &a.store.current().unwrap(),
        &RefBundle::open(&v2.dir.join("reference/2")).unwrap(),
    );
    assert_eq!(diff.changed, vec!["notices.json".to_string()]);
    assert!(diff.added.is_empty() && diff.removed.is_empty());
    let fetched = serde_json::json!({"services":[[["jp"],["https://rdap.jprs.jp/"]],[["xyz"],["https://x/"]]]});
    let current =
        serde_json::json!({"services":[[["jp"],["https://old/"]],[["com"],["https://c/"]]]});
    let d = Writer::iana_bootstrap_diff(&fetched, &current);
    assert_eq!(
        (d.added, d.removed, d.changed),
        (
            vec!["xyz".to_string()],
            vec!["com".to_string()],
            vec!["jp".to_string()]
        )
    );
    // 同梱の包み（P-8）：手元に無ければ同梱を読む。pinned は版で引く
    let schema = Arc::new(Schema::new());
    let fresh = Store::open(&tempdir(), Some(&v2.dir), schema);
    assert_eq!(fresh.bundled_version(), 2);
    assert_eq!(fresh.current_version(), 2);
    assert_eq!(fresh.pinned(2).unwrap().version(), 2);
    assert!(fresh.pinned(5).is_none());
    assert!(a.store.pinned(1).is_some());
    // 同意：規約の版が変わった
    assert!(a.consent.terms_changed_since("1", &a.store).is_none());
    assert_eq!(
        a.consent
            .terms_changed_since("0", &a.store)
            .unwrap()
            .current,
        "1"
    );
}

/// 決め24：プレビュー版の見分けと案内の置き場（第9章 5.1）。アプリの引く道・運営者ツールの書く道・委任 release の流れが使う。
#[test]
fn preview_mark_and_manifest_path() {
    use crate::update::{is_preview, manifest_path, MANIFEST_PATH, PREVIEW_MANIFEST_PATH};
    let v = |s: &str| semver::Version::parse(s).unwrap();
    assert_eq!(MANIFEST_PATH, "update/latest.json");
    assert_eq!(PREVIEW_MANIFEST_PATH, "update/preview/latest.json");
    assert!(!is_preview(&v("2026.12.1")));
    assert!(is_preview(&v("2026.12.1-preview.3")));
    assert!(!is_preview(&v("2026.12.1-beta.1")));
    // build の印は先行の版でない
    assert!(!is_preview(&v("2026.12.1+preview")));
    assert_eq!(manifest_path(&v("2026.12.1")), MANIFEST_PATH);
    assert_eq!(
        manifest_path(&v("2026.12.1-preview.3")),
        PREVIEW_MANIFEST_PATH
    );
}
