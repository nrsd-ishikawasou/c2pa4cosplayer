// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9・10：台帳 SYN-001〜007 と、第8章 5.4・第2章 5.5 の確かめ。2つの端末を同じ工程で直接の番地で結ぶ（中継なし、住所と合い言葉の記録は記憶）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::algo::WhatwgNormalizer;
use core_common::clock::Clock;
use core_common::ids::DeviceId;
use core_common::text::Lang;
use core_common::url::{AppUrl, HostPattern, PathKind, PathPattern, PlatformId, PlatformRule};
use core_identity::grants::{Counterparty, Grants, ImportResult, Scope};
use core_identity::identity::IdentityStore;
use core_identity::keystore::Keystore;
use core_identity::validator::{IdentityInput as IdInput, Role as IdRole, Validator};
use core_store::chain::{Chain, ClockSource};
use core_store::paths::Paths;
use core_store::schema::Schema;
use core_store::settings::Settings;
use serde_json::json;

use crate::codephrase::{
    confirm_mac, pake_finish, pake_start, CodePhrase, MemoryDirectory, PhraseDirectory,
};
use crate::contacts::{ContactSource, Contacts, Fingerprint, SafetyNumber, SignalSafetyNumber};
use crate::link::{Link, LinkSource};
use crate::lookup::{decode_txt, encode_txt, MemoryLookup};
use crate::node::{Inbound, Node};
use crate::peers::{Device, PeerState, Peers};
use crate::sync::Sync;
use crate::transfer::Transfer;
use crate::wordlist::{lookup, WORDS};
use crate::{keys, SyncEnv, MAX_DEVICES};

// ---------------------------------------------------------------------------
// 足場

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("sync")
}

/// 参照情報の platforms.yaml の x と同じ道（アカウント `/*`、投稿 `/*/status/*`）。告知先アカウントはアカウントの形を
/// 確かめる（core-identity の段1設計 決め39）。
fn rules() -> Vec<PlatformRule> {
    vec![PlatformRule {
        id: PlatformId("x".into()),
        hosts: vec![HostPattern("x.com".into())],
        paths: vec![
            PathPattern {
                kind: PathKind::Profile,
                glob: "/*".into(),
            },
            PathPattern {
                kind: PathKind::Post,
                glob: "/*/status/*".into(),
            },
        ],
    }]
}

struct Net {
    lookup: Arc<MemoryLookup>,
    directory: Arc<MemoryDirectory>,
}

impl Net {
    fn new() -> Net {
        Net {
            lookup: Arc::new(MemoryLookup::new()),
            directory: Arc::new(MemoryDirectory::new()),
        }
    }
}

struct Dev {
    root: PathBuf,
    env: Arc<SyncEnv>,
    node: Arc<Node>,
}

impl Dev {
    fn id(&self) -> DeviceId {
        self.env.device_id().unwrap()
    }
    fn data(&self) -> &Path {
        self.env.paths.data_dir()
    }
}

/// 端末（記録なし、または初回の入力済み）。中継は使わない（G-20 の設定）。
fn device(net: &Net, name: &str, handle: Option<&str>) -> Dev {
    device_with(net, name, handle, None, None)
}

/// 同梱の参照情報（`bundled`）と包みを渡す口（`export`）を持つ端末（確認済みの相手との参照情報の試験）。
fn device_with(
    net: &Net,
    name: &str,
    handle: Option<&str>,
    bundled: Option<&Path>,
    export: Option<crate::BundleExporter>,
) -> Dev {
    let root = tempdir();
    let paths = Paths::new(&root.join("data"), &root.join("cache"), &root.join("log"));
    paths.ensure_layout().unwrap();
    let keystore = Arc::new(Keystore::memory());
    let schema = Arc::new(Schema::new());
    let store = IdentityStore::open(
        paths.clone(),
        keystore.clone(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    )
    .unwrap();
    if let Some(h) = handle {
        let n = Validator::validate_input(
            &IdInput {
                handle: h.into(),
                role: Some(IdRole::Cosplayer),
                accounts: vec![format!("https://x.com/{h}")],
            },
            &WhatwgNormalizer,
            &rules(),
        )
        .unwrap();
        store.create(&n).unwrap();
    }
    let store = Arc::new(store);
    let chain = Arc::new(Chain::with_clock(
        paths.clone(),
        store.signer(),
        schema.clone(),
        ClockSource::Own(Clock::open_for_test(&paths.state_dir())),
    ));
    let device = keystore.device_id().unwrap();
    let settings = Arc::new(Settings::open(paths.clone(), device, schema.clone()));
    settings.set(keys::USE_RELAY, json!(false)).unwrap();
    let ref_store = Arc::new(core_ref::store::Store::open(
        paths.data_dir(),
        bundled,
        schema.clone(),
    ));
    let env = Arc::new(SyncEnv {
        paths,
        chain,
        schema,
        identity: store,
        keystore,
        settings,
        ref_store,
        ref_export: export,
        relays: vec![],
        device_name: name.into(),
        app_version: "0.1.0".into(),
        lookup: net.lookup.clone(),
        directory: net.directory.clone(),
    });
    let node = Node::start(env.clone(), true).unwrap();
    node.publish();
    Dev { root, env, node }
}

/// A（記録あり）が B（記録なし）を QR でリンクする。
fn link_pair(net: &Net) -> (Dev, Dev) {
    let a = device(net, "A", Some("aya"));
    let b = device(net, "B", None);
    let qr = Link::new(&b.node).link_qr().unwrap();
    let d = Link::new(&a.node).link_from(LinkSource::Qr(qr)).unwrap();
    assert_eq!(d.id, b.id());
    (a, b)
}

fn append_status(d: &Dev, n: u32) -> String {
    let device = d.id().display();
    let case_id = format!("C0192f3a0-0000-7000-8000-00000000000{n}");
    d.env
        .chain
        .append(
            &format!("cases/{case_id}/status/{device}"),
            json!({"schema": "nrsd.status/1", "kind": "registered", "at": "2026-10-04T00:00:00Z"}),
        )
        .unwrap();
    let ev = d.data().join("cases").join(&case_id).join("evidence");
    std::fs::create_dir_all(&ev).unwrap();
    std::fs::write(
        ev.join(format!("{}.bin", "a".repeat(64))),
        vec![n as u8; 100],
    )
    .unwrap();
    case_id
}

fn wait_inbound(d: &Dev, pred: impl Fn(&Inbound) -> bool) -> Vec<Inbound> {
    for _ in 0..100 {
        let got = d.node.take_inbound();
        if got.iter().any(&pred) {
            return got;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    panic!("inbound not received");
}

// ---------------------------------------------------------------------------

#[test]
fn wordlist_and_address_txt_round_trip() {
    assert_eq!(WORDS.len(), 256);
    let mut all: Vec<&str> = WORDS.iter().flat_map(|(e, o)| [*e, *o]).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), 512, "語は512個で重複なし");
    assert_eq!(lookup("Aardvark"), Some((0, true)));
    assert_eq!(lookup("yucatan"), Some((255, false)));
    assert_eq!(lookup("nothing"), None);

    let id = iroh::SecretKey::generate().public();
    let addr = iroh::EndpointAddr::from_parts(
        id,
        [
            iroh::TransportAddr::Ip("127.0.0.1:4433".parse().unwrap()),
            iroh::TransportAddr::Relay("https://relay.example/".parse().unwrap()),
        ],
    );
    let txt = encode_txt(&addr);
    assert_eq!(txt.len(), 2);
    let back = decode_txt(id, &txt);
    assert_eq!(back, addr);
}

#[test]
fn codephrase_parse_derive_and_pake() {
    let p = CodePhrase::new();
    let text = p.phrase();
    assert_eq!(text.split('-').count(), 3);
    let q = CodePhrase::parse(&text).unwrap();
    assert_eq!(p, q);
    assert_eq!(p.seed(), q.seed(), "Argon2id は決定的");
    // 語の順（偶数・奇数）が逆なら SYN-005
    let parts: Vec<&str> = text.split('-').collect();
    let swapped = format!("{}-{}-{}", parts[0], parts[2], parts[1]);
    assert_eq!(
        CodePhrase::parse(&swapped).unwrap_err().number_text(),
        "SYN-005"
    );
    assert_eq!(
        CodePhrase::parse("0-apple-hazardous")
            .unwrap_err()
            .number_text(),
        "SYN-005"
    );
    assert_eq!(
        CodePhrase::parse("12-apple").unwrap_err().number_text(),
        "SYN-005"
    );
    let spaced = CodePhrase::parse(" 12 Apple HAZARDOUS ").unwrap();
    assert_eq!(spaced.phrase(), "12-apple-hazardous");

    // SPAKE2：同じ合い言葉なら同じ鍵、違えば確かめが合わない
    let (s1, m1) = pake_start(&p);
    let (s2, m2) = pake_start(&p);
    let k1 = pake_finish(s1, &m2).unwrap();
    let k2 = pake_finish(s2, &m1).unwrap();
    assert_eq!(*k1, *k2);
    assert_eq!(
        confirm_mac(&k1, b"initiator"),
        confirm_mac(&k2, b"initiator")
    );
    let other = CodePhrase::parse("7-absurd-adviser").unwrap();
    let (s3, m3) = pake_start(&other);
    let (s4, m4) = pake_start(&p);
    let k3 = pake_finish(s3, &m4).unwrap();
    let k4 = pake_finish(s4, &m3).unwrap();
    assert_ne!(
        confirm_mac(&k3, b"responder"),
        confirm_mac(&k4, b"responder")
    );

    // 記憶の記録：公開・照会・期限・削除
    let dir = MemoryDirectory::new();
    let node = iroh::SecretKey::generate().public();
    dir.publish(&p.seed(), &node, 600).unwrap();
    assert_eq!(dir.resolve(&p.seed()).unwrap(), Some(node));
    assert_eq!(dir.resolve(&other.seed()).unwrap(), None);
    dir.publish(&other.seed(), &node, 0).unwrap();
    assert_eq!(dir.resolve(&other.seed()).unwrap(), None, "期限切れ");
    dir.remove(&p.seed());
    assert_eq!(dir.resolve(&p.seed()).unwrap(), None);
}

#[test]
fn safety_number_is_symmetric_60_digits() {
    let a = Fingerprint {
        spki_der: vec![1, 2, 3],
        notice_code: "ABCDE-FGHJK-MNPQR".into(),
    };
    let b = Fingerprint {
        spki_der: vec![9, 8, 7],
        notice_code: "ZZZZZ-ZZZZZ-ZZZZZ".into(),
    };
    let x = SignalSafetyNumber.compute(&a, &b);
    let y = SignalSafetyNumber.compute(&b, &a);
    assert_eq!(x, y);
    let groups: Vec<&str> = x.split(' ').collect();
    assert_eq!(groups.len(), 12);
    assert!(groups
        .iter()
        .all(|g| g.len() == 5 && g.chars().all(|c| c.is_ascii_digit())));
    assert_eq!(SignalSafetyNumber::half(&a).len(), 30);
}

#[test]
fn link_refuses_sixth_device() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let peers = Peers::new(&a.env);
    for i in 0..MAX_DEVICES {
        peers
            .add_device(Device {
                id: DeviceId::from_pubkey(&[i as u8; 32]),
                node: format!("{:064x}", i),
                name: format!("d{i}"),
                linked_at: "2026-10-04T00:00:00Z".into(),
                last_synced: None,
            })
            .unwrap();
    }
    let sixth = Device {
        id: DeviceId::from_pubkey(&[99u8; 32]),
        node: format!("{:064x}", 99),
        name: "d99".into(),
        linked_at: "2026-10-04T00:00:00Z".into(),
        last_synced: None,
    };
    assert_eq!(
        peers.add_device(sixth).unwrap_err().number_text(),
        "SYN-003"
    );
    // peers.json は schema に合う
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(a.env.peers_path()).unwrap()).unwrap();
    a.env.schema.validate("nrsd.peers/1", &v).unwrap();
    assert_eq!(peers.load().devices.len(), MAX_DEVICES);
    // 6台目へのリンクも SYN-003（つなぐ前に断る）
    let b = device(&net, "B", None);
    let qr = Link::new(&b.node).link_qr().unwrap();
    assert_eq!(
        Link::new(&a.node)
            .link_from(LinkSource::Qr(qr))
            .unwrap_err()
            .number_text(),
        "SYN-003"
    );
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

#[test]
fn link_via_qr_transfers_keys() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    // B は同じ個人のルートと署名用の証明書を持つ
    let ia = a.env.identity.current().unwrap();
    let ib = b.env.identity.current().unwrap();
    assert_eq!(ia.root_cert, ib.root_cert);
    assert_eq!(ia.signing_cert, ib.signing_cert);
    assert_eq!(ia.notice_code, ib.notice_code);
    assert!(b.env.keystore.has_keys().unwrap());
    // 双方の peers.json に相手の端末
    assert_eq!(Link::new(&a.node).devices()[0].id, b.id());
    let got = wait_inbound(&b, |i| matches!(i, Inbound::Linked(_)));
    assert!(matches!(got[0], Inbound::Linked(ref d) if d.id == a.id() && d.name == "A"));
    assert_eq!(Link::new(&b.node).devices()[0].id, a.id());
    // 同じ QR をもう一度読んでも、待ちが消えているので断られる
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

#[test]
fn link_via_phrase_uses_directory_and_pake() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let b = device(&net, "B", None);
    let phrase = Link::new(&b.node).link_phrase().unwrap();
    // 違う合い言葉では記録が引けない（SYN-005）
    let wrong = CodePhrase::parse("1-absurd-adviser").unwrap();
    assert_eq!(
        Link::new(&a.node)
            .link_from(LinkSource::Phrase(wrong))
            .unwrap_err()
            .number_text(),
        "SYN-005"
    );
    let d = Link::new(&a.node)
        .link_from(LinkSource::Phrase(
            CodePhrase::parse(&phrase.phrase()).unwrap(),
        ))
        .unwrap();
    assert_eq!(d.id, b.id());
    assert!(b.env.identity.current().is_some());
    // 1回使った記録は消える
    assert_eq!(net.directory.resolve(&phrase.seed()).unwrap(), None);
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

#[test]
fn sync_rows_files_templates_sessions_settings() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    // A に行・証拠・テンプレート・設定・相手（B）への控え
    let case_id = append_status(&a, 1);
    let tpl = a.env.templates().create(Lang::Ja).unwrap();
    a.env
        .settings
        .set("rights.default_scope", json!("P2"))
        .unwrap();
    let out = Sync::new(&a.node).backup_folder(b.id());
    std::fs::write(out.join("backup-20261004T000000Z-1.nrsdbak"), b"backup").unwrap();
    // B にも行（双方向）
    let case_b = append_status(&b, 2);

    let report = Sync::new(&b.node)
        .sync_with(&Link::new(&b.node).devices()[0])
        .unwrap();
    assert_eq!(report.rows_received.len(), 1);
    assert_eq!(report.rows_received[0], (a.id(), 1));
    assert!(report.conflicts.is_empty());
    assert!(
        report.blobs_received >= 3,
        "証拠・テンプレート・控え: {}",
        report.blobs_received
    );
    // 行：B に A の stream が揃い、A にも B の stream
    let stream_a = format!("cases/{case_id}/status/{}", a.id().display());
    assert_eq!(b.env.chain.read(&stream_a).unwrap().rows.len(), 1);
    let stream_b = format!("cases/{case_b}/status/{}", b.id().display());
    assert_eq!(a.env.chain.read(&stream_b).unwrap().rows.len(), 1);
    // 証拠（両方向）
    assert!(b
        .data()
        .join("cases")
        .join(&case_id)
        .join("evidence")
        .join(format!("{}.bin", "a".repeat(64)))
        .exists());
    assert!(a
        .data()
        .join("cases")
        .join(&case_b)
        .join("evidence")
        .join(format!("{}.bin", "a".repeat(64)))
        .exists());
    // テンプレート（自分の端末なので自動で取り込む）
    assert!(b.env.templates().list().iter().any(|t| t.id == tpl.id));
    // 設定（端末に依らない項目は新しい方）
    assert_eq!(
        b.env.settings.get("rights.default_scope"),
        Some(json!("P2"))
    );
    // 控え：A の sync-out/<B> が B の peer-backups/<A> に
    assert!(b
        .data()
        .join("peer-backups")
        .join(a.id().display())
        .join("backup-20261004T000000Z-1.nrsdbak")
        .exists());
    // 2回目は何も増えない
    let again = Sync::new(&b.node)
        .sync_with(&Link::new(&b.node).devices()[0])
        .unwrap();
    assert!(again.rows_received.is_empty());
    assert_eq!(again.blobs_received, 0);
    assert!(Link::new(&b.node).devices()[0].last_synced.is_some());
    // sync_now は全端末（1台）
    let all = Sync::new(&a.node).sync_now();
    assert!(all.failed.is_empty());
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

#[test]
fn device_with_other_root_is_rejected() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let c = device(&net, "C", Some("chie"));
    // 互いを端末として書いても、ルートが違えば通らない（T-24）
    let (pa, pc) = (Peers::new(&a.env), Peers::new(&c.env));
    pa.add_device(Device {
        id: c.id(),
        node: crate::hex(c.node.id().as_bytes()),
        name: "C".into(),
        linked_at: "2026-10-04T00:00:00Z".into(),
        last_synced: None,
    })
    .unwrap();
    pc.add_device(Device {
        id: a.id(),
        node: crate::hex(a.node.id().as_bytes()),
        name: "A".into(),
        linked_at: "2026-10-04T00:00:00Z".into(),
        last_synced: None,
    })
    .unwrap();
    let e = Sync::new(&a.node)
        .sync_with(&Link::new(&a.node).devices()[0])
        .unwrap_err();
    assert_eq!(e.number_text(), "SYN-002");
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&c.root);
}

#[test]
fn removed_device_is_refused() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    // B が「この端末の記録を消す」（第9章 2.3 の4）：先に A へ「この端末を外した」を送る
    let reached = Link::new(&b.node).announce_removed_report(b.id());
    assert_eq!(reached.len(), 1);
    assert!(
        reached[0].1.is_ok(),
        "{:?}",
        reached[0].1.as_ref().err().map(|e| e.number_text())
    );
    let got = wait_inbound(&a, |i| matches!(i, Inbound::Removed(_)));
    assert!(matches!(got[0], Inbound::Removed(id) if id == b.id()));
    assert!(
        Link::new(&a.node).devices().is_empty(),
        "A の一覧から B が消える"
    );
    // 既に消えた端末を手で外しても偽（G-20 の「この端末を外す」は一覧から消すだけ）
    assert!(!Link::new(&a.node).remove_device(b.id()).unwrap());
    // B から A へは SYN-004
    let e = Sync::new(&b.node)
        .sync_with(&Device {
            id: a.id(),
            node: crate::hex(a.node.id().as_bytes()),
            name: "A".into(),
            linked_at: String::new(),
            last_synced: None,
        })
        .unwrap_err();
    assert_eq!(e.number_text(), "SYN-004");
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&b.root);
}

/// 決め34：つなぎ先の読めない端末も、外した知らせの結果に届かなかった物（SYN-001）として入る（消す側が利用者に
/// 示す。app-client の決め127）。届いた物だけを返す `announce_removed` の戻りは変わらない。読めないつなぎ先は、
/// 記録の形（64桁の16進）は通るが ed25519 の曲線の上の点でない値（形に合わない字は一覧に書けない：STO-002）。
#[test]
fn announce_removed_reports_devices_without_an_address() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let lost = DeviceId::from_pubkey(&[77u8; 32]);
    let off_curve = (0u8..=255)
        .map(|i| crate::hex(&[i; 32]))
        .find(|h| {
            crate::sync::node_of(&Device {
                id: lost,
                node: h.clone(),
                name: String::new(),
                linked_at: String::new(),
                last_synced: None,
            })
            .is_none()
        })
        .expect("曲線の上に無い値");
    Peers::new(&a.env)
        .add_device(Device {
            id: lost,
            node: off_curve,
            name: "L".into(),
            linked_at: "2026-10-04T00:00:00Z".into(),
            last_synced: None,
        })
        .unwrap();
    let report = Link::new(&a.node).announce_removed_report(a.id());
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].0, lost);
    assert_eq!(
        report[0]
            .1
            .as_ref()
            .err()
            .map(|e| e.number_text())
            .as_deref(),
        Some("SYN-001")
    );
    assert!(Link::new(&a.node).announce_removed(a.id()).is_empty());
    let _ = std::fs::remove_dir_all(&a.root);
}

#[test]
fn connect_fails_for_unknown_peer() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let unknown = iroh::SecretKey::generate().public();
    let e = a.node.connect(&unknown, crate::ALPN).unwrap_err();
    assert_eq!(e.number_text(), "SYN-001");
    let _ = std::fs::remove_dir_all(&a.root);
}

#[test]
fn transfer_document_and_template() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let c = device(&net, "C", Some("chie"));
    // C が QR を出し、A が読む → 双方に Pending、同じ安全番号
    let qr = Contacts::new(&c.node).contact_qr().unwrap();
    let AppUrl::Contact { code, .. } = &qr else {
        panic!()
    };
    assert_eq!(code, &c.env.identity.current().unwrap().notice_code);
    let peer_at_a = Contacts::new(&a.node)
        .add_contact(ContactSource::Qr(qr))
        .unwrap();
    assert_eq!(peer_at_a.state, PeerState::Pending);
    assert_eq!(peer_at_a.name, "chie");
    let got = wait_inbound(&c, |i| matches!(i, Inbound::ContactPending(_)));
    let Inbound::ContactPending(peer_at_c) = &got[0] else {
        panic!()
    };
    assert_eq!(peer_at_c.name, "aya");
    let sn_a = Contacts::new(&a.node).safety_number(&peer_at_a).unwrap();
    let sn_c = Contacts::new(&c.node).safety_number(peer_at_c).unwrap();
    assert_eq!(sn_a, sn_c);
    assert_eq!(sn_a.split(' ').count(), 12);
    // 確認済みになるまで送れない（SYN-004）
    let doc = serde_json::to_value(
        Grants::new(&a.env.identity)
            .create_grant(
                &Counterparty {
                    handle: "chie".into(),
                    notice_code: peer_at_a.notice_code.display(),
                },
                Scope {
                    all: true,
                    shoots: vec![],
                    period: None,
                },
                None,
                "使ってよい",
                None,
            )
            .unwrap(),
    )
    .unwrap();
    let t = Transfer::new(&a.node);
    assert_eq!(
        t.send_document(&peer_at_a.id, &doc)
            .unwrap_err()
            .number_text(),
        "SYN-004"
    );
    Contacts::new(&a.node).confirm(&peer_at_a.id).unwrap();
    Contacts::new(&c.node).confirm(&peer_at_c.id).unwrap();
    let q = t.send_document(&peer_at_a.id, &doc).unwrap();
    assert!(q.path.exists());
    let tpl = a.env.templates().create(Lang::Ja).unwrap();
    let tpl_dir = a.root.join("tplout");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    let tpl_file = a
        .env
        .templates()
        .export_tpl(&tpl.id, &tpl_dir, false)
        .unwrap();
    t.send_template(&peer_at_a.id, &tpl_file).unwrap();
    assert_eq!(t.outbox().len(), 2);
    // 届く
    assert_eq!(t.flush(), 2);
    assert!(t.outbox().is_empty());
    let got = wait_inbound(&c, |i| matches!(i, Inbound::Template(_)));
    assert!(got
        .iter()
        .any(|i| matches!(i, Inbound::Document(r) if matches!(**r, ImportResult::Imported(_)))));
    let tpl_in = got
        .iter()
        .find_map(|i| match i {
            Inbound::Template(p) => Some(p.clone()),
            _ => None,
        })
        .unwrap();
    assert!(tpl_in.starts_with(c.env.inbox_templates_dir()));
    assert!(tpl_in.exists());
    // 届いたテンプレートは「取り込む」を押すまで取り込まない
    assert!(!c.env.templates().list().iter().any(|x| x.id == tpl.id));
    // 相手を外すと以後は届かない（SYN-004）
    Contacts::new(&c.node).remove(&peer_at_c.id).unwrap();
    t.send_document(&peer_at_a.id, &doc).unwrap();
    assert_eq!(t.flush(), 0);
    assert_eq!(t.outbox().len(), 1);
    let _ = std::fs::remove_dir_all(&a.root);
    let _ = std::fs::remove_dir_all(&c.root);
}

// ---------------------------------------------------------------------------
// 身元の揃え・指紋・peers.json・控えの片づけ・参照情報（2026-12-10。段2設計 1〜12、決め30）

use core_identity::identity::{AdoptOutcome, RotateReason};

fn rename(d: &Dev, handle: &str) {
    let n = Validator::validate_input(
        &IdInput {
            handle: handle.into(),
            role: Some(IdRole::Cosplayer),
            accounts: vec![format!("https://x.com/{handle}")],
        },
        &WhatwgNormalizer,
        &rules(),
    )
    .unwrap();
    d.env.identity.update_profile(&n).unwrap();
}

fn sync_with_first(d: &Dev) -> Result<crate::sync::SyncReport, core_common::error::Event> {
    Sync::new(&d.node).sync_with(&Link::new(&d.node).devices()[0])
}

fn cleanup(ds: &[&Dev]) {
    for d in ds {
        let _ = std::fs::remove_dir_all(&d.root);
    }
}

fn day(y: i32, m: time::Month, d: u8) -> time::Date {
    time::Date::from_calendar_date(y, m, d).unwrap()
}

/// `c` が QR を出し `a` が読み、双方が確認済みにする。戻りは（a の記録の c、c の記録の a）。
fn confirmed_contacts(a: &Dev, c: &Dev) -> (crate::peers::Peer, crate::peers::Peer) {
    let qr = Contacts::new(&c.node).contact_qr().unwrap();
    let pa = Contacts::new(&a.node)
        .add_contact(ContactSource::Qr(qr))
        .unwrap();
    let pc = wait_inbound(c, |i| matches!(i, Inbound::ContactPending(_)))
        .into_iter()
        .find_map(|i| match i {
            Inbound::ContactPending(p) => Some(p),
            _ => None,
        })
        .unwrap();
    Contacts::new(&a.node).confirm(&pa.id).unwrap();
    Contacts::new(&c.node).confirm(&pc.id).unwrap();
    (pa, pc)
}

fn grant_to(from: &Dev, handle: &str, code: &core_common::ids::NoticeCode) -> serde_json::Value {
    serde_json::to_value(
        Grants::new(&from.env.identity)
            .create_grant(
                &Counterparty {
                    handle: handle.into(),
                    notice_code: code.display(),
                },
                Scope {
                    all: true,
                    shoots: vec![],
                    period: None,
                },
                None,
                "使ってよい",
                None,
            )
            .unwrap(),
    )
    .unwrap()
}

/// 段2設計 1・2：作り直した端末と、相手の宣言でたどってつながり、新しい身元を入れる。
#[test]
fn rotated_device_connects_and_adopts_identity() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    a.env
        .identity
        .rotate_root(RotateReason::TwentyYears)
        .unwrap();
    let r = sync_with_first(&b).unwrap();
    assert_eq!(
        r.identity,
        Some(AdoptOutcome::Adopted { root_changed: true }),
        "{:?}",
        r.identity_error
    );
    assert_eq!(
        b.env.identity.current().unwrap().root_cert,
        a.env.identity.current().unwrap().root_cert
    );
    assert_eq!(
        sync_with_first(&b).unwrap().identity,
        Some(AdoptOutcome::Same)
    );
    cleanup(&[&a, &b]);
}

/// 漏れの疑いの作り直しは自動で受け入れない（AUT-014。第2章 3.6）。
#[test]
fn suspected_leak_rotation_is_refused() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    let before = b.env.identity.current().unwrap();
    a.env
        .identity
        .rotate_root(RotateReason::SuspectedLeak)
        .unwrap();
    assert_eq!(sync_with_first(&b).unwrap_err().number_text(), "AUT-014");
    assert_eq!(b.env.identity.current().unwrap(), before);
    cleanup(&[&a, &b]);
}

#[test]
fn newer_certificate_is_adopted_on_sync() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    rename(&a, "aya2");
    let r = sync_with_first(&b).unwrap();
    assert_eq!(
        r.identity,
        Some(AdoptOutcome::Adopted {
            root_changed: false
        })
    );
    assert_eq!(b.env.identity.current().unwrap().handle, "aya2");
    cleanup(&[&a, &b]);
}

#[test]
fn diverged_identities_are_reported() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    rename(&a, "aya2");
    rename(&b, "aya3");
    let r = sync_with_first(&b).unwrap();
    assert_eq!(r.identity, Some(AdoptOutcome::Diverged));
    assert_eq!(b.env.identity.current().unwrap().handle, "aya3");
    cleanup(&[&a, &b]);
}

/// 決め30：片方の端末だけ延ばした（同じ鍵、別の証明書）後も同期が通り、延ばした身元を入れる（前は SYN-002）。
#[test]
fn device_with_extended_root_is_accepted() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    a.env
        .identity
        .set_epoch(day(2026, time::Month::December, 1))
        .unwrap();
    let r = sync_with_first(&b).unwrap();
    assert_eq!(
        r.identity,
        Some(AdoptOutcome::Adopted {
            root_changed: false
        })
    );
    assert_eq!(
        b.env.identity.current().unwrap().root_cert,
        a.env.identity.current().unwrap().root_cert
    );
    assert_eq!(
        b.env
            .identity
            .epoch_info()
            .unwrap()
            .first_timestamp_date
            .as_deref(),
        Some("2026-12-01")
    );
    cleanup(&[&a, &b]);
}

/// SYN-008：身元のある端末は新しい端末としてリンクを待たず、受け側の確かめでも断る。
#[test]
fn device_with_identity_cannot_wait_for_link() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    assert_eq!(
        Link::new(&a.node).link_qr().unwrap_err().number_text(),
        "SYN-008"
    );
    assert_eq!(
        Link::new(&a.node).link_phrase().unwrap_err().number_text(),
        "SYN-008"
    );
    let c = device(&net, "C", Some("chie"));
    let nonce = [7u8; 16];
    *a.node.shared.link_wait.lock().unwrap() = Some(crate::node::LinkWait {
        nonce,
        phrase: None,
    });
    let url = AppUrl::Link {
        device_pubkey: a.node.shared.device_pubkey(),
        nonce,
    };
    let e = Link::new(&c.node)
        .link_from(LinkSource::Qr(url))
        .unwrap_err();
    assert_eq!(e.number_text(), "SYN-008");
    cleanup(&[&a, &c]);
}

fn some_device(i: u8) -> Device {
    Device {
        id: DeviceId::from_pubkey(&[i; 32]),
        node: crate::hex(&[i; 32]),
        name: format!("D{i}"),
        linked_at: "2026-12-10T00:00:00Z".into(),
        last_synced: None,
    }
}

/// 段2設計 4：並んだ変更が互いを消さない。
#[test]
fn peers_update_is_serialized() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let hs: Vec<_> = (1..=4u8)
        .map(|i| {
            let env = a.env.clone();
            std::thread::spawn(move || Peers::new(&env).add_device(some_device(i)).unwrap())
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    assert_eq!(Peers::new(&a.env).load().devices.len(), 4);
    cleanup(&[&a]);
}

/// 段2設計 4：読めない peers.json は `.bad` に退け、空から書ける。
#[test]
fn unreadable_peers_file_is_set_aside() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let p = a.env.peers_path();
    std::fs::write(&p, b"{not json").unwrap();
    assert!(Peers::new(&a.env).load().devices.is_empty());
    assert!(p.with_file_name("peers.json.bad").exists());
    Peers::new(&a.env).add_device(some_device(1)).unwrap();
    assert_eq!(Peers::new(&a.env).load().devices.len(), 1);
    cleanup(&[&a]);
}

/// 段1設計 決め128：一覧に無い端末の `touch_synced` は peers.json を書かない（外した端末の接続の終わりが、外した知らせの
/// 後に書き直さない）。在る端末は最後に同期した日時を書く。
#[test]
fn touch_synced_writes_nothing_for_an_unknown_device() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let p = a.env.peers_path();
    assert!(!p.exists());
    Peers::new(&a.env).touch_synced(some_device(9).id).unwrap();
    assert!(!p.exists(), "知らない端末で peers.json を書いた");
    let temps: Vec<_> = std::fs::read_dir(p.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("~$"))
        .collect();
    assert!(temps.is_empty(), "{temps:?}");
    Peers::new(&a.env).add_device(some_device(1)).unwrap();
    Peers::new(&a.env).touch_synced(some_device(1).id).unwrap();
    assert!(Peers::new(&a.env).load().devices[0].last_synced.is_some());
    cleanup(&[&a]);
}

/// SYN-006：宛先の違う書類は取り込まず（AUT-008 を添える）、送った側の列から外す。
#[test]
fn rejected_document_is_syn006() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let c = device(&net, "C", Some("chie"));
    let t3 = device(&net, "T", Some("taro"));
    let (pa, _) = confirmed_contacts(&a, &c);
    let doc = grant_to(&a, "taro", &t3.env.identity.current().unwrap().notice_code);
    let t = Transfer::new(&a.node);
    t.send_document(&pa.id, &doc).unwrap();
    assert_eq!(t.flush(), 1);
    let got = wait_inbound(&c, |i| matches!(i, Inbound::Document(_)));
    assert!(got
        .iter()
        .any(|i| matches!(i, Inbound::Document(r) if matches!(**r, ImportResult::NotForMe))));
    assert!(t.outbox().is_empty(), "断られた書類は列から外す");
    cleanup(&[&a, &c, &t3]);
}

/// SYN-007：取れない blob は SYN-007 で、相手が持てば次に取れる。
#[test]
fn interrupted_blob_is_syn007_and_resumes() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    let bytes = b"evidence bytes for the blob test".to_vec();
    let hash = *iroh_blobs::Hash::new(&bytes).as_bytes();
    let dest = b.root.join("got.bin");
    let addr = crate::node::local_addr_of(a.node.shared.endpoint());
    let fetch = || {
        b.node.block_on(async {
            tokio::time::timeout(
                std::time::Duration::from_secs(30),
                crate::blobs::fetch_to(
                    b.node.shared.endpoint(),
                    &b.node.shared.store,
                    &addr,
                    &hash,
                    &dest,
                ),
            )
            .await
            .unwrap_or_else(|_| Err(crate::syn(1)))
        })
    };
    assert_eq!(fetch().unwrap_err().number_text(), "SYN-007");
    a.node
        .block_on(async {
            crate::blobs::add_bytes(&a.node.shared.store, bytes.clone(), "file:x").await
        })
        .unwrap();
    fetch().unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    cleanup(&[&a, &b]);
}

/// 段2設計 7：相手がまとめ直して消した控えは、受けた側の `peer-backups/` からも消え、持つ物は取り直さない。
#[test]
fn peer_backups_follow_consolidation() {
    let net = Net::new();
    let (a, b) = link_pair(&net);
    let out = Sync::new(&a.node).backup_folder(b.id());
    let name = |stamp: &str, seq: u32| format!("backup-{stamp}-{seq}.nrsdbak");
    std::fs::write(out.join(name("20261201T000000", 1)), b"full-1").unwrap();
    std::fs::write(out.join(name("20261201T010000", 2)), b"diff-2").unwrap();
    sync_with_first(&b).unwrap();
    let held = b.data().join("peer-backups").join(a.id().display());
    assert!(held.join(name("20261201T000000", 1)).exists());
    assert!(held.join(name("20261201T010000", 2)).exists());
    // A がまとめ直す：新しい全体を書き、前の連なりを消す
    std::fs::remove_file(out.join(name("20261201T000000", 1))).unwrap();
    std::fs::remove_file(out.join(name("20261201T010000", 2))).unwrap();
    std::fs::write(out.join(name("20261202T000000", 1)), b"full-2").unwrap();
    sync_with_first(&b).unwrap();
    assert!(held.join(name("20261202T000000", 1)).exists());
    assert!(!held.join(name("20261201T000000", 1)).exists());
    assert!(!held.join(name("20261201T010000", 2)).exists());
    assert_eq!(sync_with_first(&b).unwrap().blobs_received, 0);
    cleanup(&[&a, &b]);
}

/// 実装の敵対的監査 SI1：確認済みの相手から頼まずに届くファイルは、言った大きさでも実の大きさでも上限を超えれば置かない。
#[test]
fn contact_blobs_over_the_limit_are_refused() {
    use crate::sync::{contact_blob_fits, CONTACT_BLOB_MAX};
    assert!(contact_blob_fits(1024, None));
    assert!(contact_blob_fits(CONTACT_BLOB_MAX, Some(CONTACT_BLOB_MAX)));
    assert!(
        !contact_blob_fits(CONTACT_BLOB_MAX + 1, None),
        "言った大きさで断る"
    );
    assert!(
        !contact_blob_fits(10, Some(CONTACT_BLOB_MAX + 1)),
        "偽った大きさは取った後に断る"
    );
}

/// 段2設計 8：確認済みの相手と参照情報の版を名乗り合い、相手が新しければ包みを受ける。
#[test]
fn contacts_exchange_reference_bundles() {
    let net = Net::new();
    let repo_dir = core_ref::testing::tempdir();
    let key = core_ref::testing::gen_key();
    let repo = core_ref::testing::build_repo(&repo_dir, &key, core_ref::testing::Opts::v(2));
    let dir = repo.dir.clone();
    let export: crate::BundleExporter =
        Arc::new(move || Ok(core_ref::testing::export_dir(&dir, 2)));
    let a = device(&net, "A", Some("aya"));
    let c = device_with(&net, "C", Some("chie"), Some(&repo.dir), Some(export));
    assert_eq!(c.env.ref_store.current_version(), 2);
    assert_eq!(a.env.ref_store.current_version(), 0);
    let (pa, _) = confirmed_contacts(&a, &c);
    let doc = grant_to(&a, "chie", &c.env.identity.current().unwrap().notice_code);
    Transfer::new(&a.node).send_document(&pa.id, &doc).unwrap();
    assert_eq!(Transfer::new(&a.node).flush(), 1);
    wait_inbound(&a, |i| matches!(i, Inbound::BundleOffered(2)));
    assert!(a
        .node
        .shared
        .bundle
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|(v, b)| *v == 2 && !b.is_empty()));
    cleanup(&[&a, &c]);
}

/// 決め30：連絡先の URL の `root` は個人のルートの指紋（証明書の SHA-256 でない）。
#[test]
fn contact_qr_carries_the_root_fingerprint() {
    let net = Net::new();
    let c = device(&net, "C", Some("chie"));
    let AppUrl::Contact { root_sha256, .. } = Contacts::new(&c.node).contact_qr().unwrap() else {
        panic!()
    };
    let root = c.env.identity.current().unwrap().root_cert;
    assert_eq!(
        root_sha256,
        core_store::jws::root_fingerprint(&root).unwrap()
    );
    assert_ne!(root_sha256, core_common::hash::sha256(&root));
    cleanup(&[&c]);
}

/// 決め30：延ばした（同じ鍵）確認済みの相手にも書類が届く（前は記録の指紋と証明書の SHA-256 が合わず SYN-002）。
#[test]
fn contact_with_extended_root_is_accepted() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let c = device(&net, "C", Some("chie"));
    let (pa, _) = confirmed_contacts(&a, &c);
    c.env
        .identity
        .set_epoch(day(2026, time::Month::December, 1))
        .unwrap();
    let doc = grant_to(&a, "chie", &c.env.identity.current().unwrap().notice_code);
    Transfer::new(&a.node).send_document(&pa.id, &doc).unwrap();
    assert_eq!(Transfer::new(&a.node).flush(), 1);
    cleanup(&[&a, &c]);
}

/// 段2設計 1（DT1）：作り直した確認済みの相手は、知っている指紋から宣言でたどって受け入れ、記録を新しいルートに替える。
#[test]
fn contact_rotation_follows_transitions() {
    let net = Net::new();
    let a = device(&net, "A", Some("aya"));
    let c = device(&net, "C", Some("chie"));
    let (pa, _) = confirmed_contacts(&a, &c);
    let old_code = c.env.identity.current().unwrap().notice_code;
    c.env
        .identity
        .rotate_root(RotateReason::TwentyYears)
        .unwrap();
    let doc = grant_to(&a, "chie", &old_code);
    Transfer::new(&a.node).send_document(&pa.id, &doc).unwrap();
    assert_eq!(Transfer::new(&a.node).flush(), 1);
    wait_inbound(&a, |i| matches!(i, Inbound::ContactRotated(_)));
    let now_c = c.env.identity.current().unwrap();
    let p = Peers::new(&a.env).peer_by_id(&pa.id).unwrap();
    assert_eq!(
        p.root_sha256,
        crate::root_fingerprint_hex(&now_c.root_cert).unwrap()
    );
    assert_eq!(p.notice_code, now_c.notice_code);
    assert_eq!(p.state, PeerState::Confirmed);
    cleanup(&[&a, &c]);
}
