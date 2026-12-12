// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。参照情報の包みの置き場を手元に作り、文言の原稿の形（段1設計 2〜4）を試験の値で埋める。

use std::path::{Path, PathBuf};

use core_common::error::Category;
use core_common::ids::{DeviceId, NoticeCode, WorkId};
use core_ref::bundle::{Correction, FileEntry, Index, Text3};
use core_ref::RefBundle;
use core_store::jws::{CertDer, Jws, RecordSigner};
use p256::ecdsa::SigningKey;
use p256::pkcs8::DecodePrivateKey;
use uuid::Uuid;

use crate::enclosure::{line_diff, EnclosureBuilder, Holder, Party, RightsRecord, README};

/// 前の名（2026-12-10 より前の訂正版）。確かめは名の接頭で見るので、配った前の名の訂正版も通る（段1設計 RA1）。
/// 下の試験は前の名で書いて、その事を確かめ続ける。
const ERRATA: &str = "00_RIGHTS_ERRATA.txt";
const ERRATA_SIG: &str = "00_RIGHTS_ERRATA.txt.sig";
use crate::rights_text::{Deed, NoticeLevel, RightsText};
use crate::scope::{Addon, Base, PermittedScope};
use crate::verify::{EnclosureVerifier, ErrataVerdict};
use crate::violations::{
    Chapter5Rules, PlatformC2paSurvival, RepostFacts, ViolationCandidate, ViolationRules,
};
use core_store::transition::{transition_path, Hop, Transition, TransitionReason};

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("rights")
}

struct TestSigner {
    key: SigningKey,
    x5c: Vec<CertDer>,
    /// 個人のルートの鍵（PKCS#8）。同じ鍵で延ばしたルート（`extended`）に使う。
    root_pkcs8: Vec<u8>,
}

fn test_root_params(not_after_year: i32) -> rcgen::CertificateParams {
    use rcgen::{BasicConstraints, CertificateParams, IsCa};
    let mut p = CertificateParams::new(Vec::<String>::new()).unwrap();
    p.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    p.not_after = rcgen::date_time_ymd(not_after_year, 1, 1);
    p
}

impl TestSigner {
    fn new() -> TestSigner {
        use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256};
        let root_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let root = test_root_params(4096).self_signed(&root_key).unwrap();
        Self::issued(&root_key, root.der().to_vec())
    }
    fn issued(root_key: &rcgen::KeyPair, root_der: CertDer) -> TestSigner {
        use rcgen::{CertificateParams, Issuer, KeyPair, PKCS_ECDSA_P256_SHA256};
        let root_params = test_root_params(4096);
        let issuer = Issuer::from_params(&root_params, root_key);
        let sign_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let sign_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        let sign_cert = sign_params.signed_by(&sign_key, &issuer).unwrap();
        TestSigner {
            key: SigningKey::from_pkcs8_der(&sign_key.serialize_der()).unwrap(),
            x5c: vec![sign_cert.der().to_vec(), root_der],
            root_pkcs8: root_key.serialize_der(),
        }
    }
    /// 同じ鍵で notAfter だけを延ばしたルート（第2章 3.1）の下の、同じ人の署名者。
    fn extended(&self) -> TestSigner {
        let k = rcgen::KeyPair::try_from(self.root_pkcs8.as_slice()).unwrap();
        let root = test_root_params(4095).self_signed(&k).unwrap();
        Self::issued(&k, root.der().to_vec())
    }
    fn root(&self) -> &CertDer {
        &self.x5c[1]
    }
}

impl RecordSigner for TestSigner {
    fn sign(&self, payload: &[u8]) -> Result<Jws, core_common::error::Event> {
        // 2026-10-03T00:00:00Z
        Ok(Jws::sign_es256(
            &self.key,
            &self.x5c,
            1_790_985_600,
            payload,
        ))
    }
    fn own_roots(&self) -> Vec<CertDer> {
        vec![self.x5c[1].clone()]
    }
    fn device_id(&self) -> DeviceId {
        DeviceId::from_pubkey(&[7u8; 32])
    }
}

const SCOPE_JA: &str = "---\nversion: 3\nreviewed_by: test\nreviewed_at: 2026-10-01\n---\n## P1\n鑑賞のみ\n見るだけ。\n\n## P2\n鑑賞と私的な印刷\n印刷も。\n\n## A1\nSNS での紹介\n縮小して紹介。\n\n## A2\n個人的な加工\n\n## A3\nAI の学習・推論の許可\n\n## cond.commercial\n商用は別途。\n\n## cond.transfer\n譲渡は不可。\n\n## cond.rights\n権利は移らない。\n\n## cond.provenance\n照合データを消さない。\n\n## no.A1\nSNS に載せない。\n\n## no.A2\n加工しない。\n\n## no.A3\nAI に使わない。\n";
const SCOPE_EN: &str = "---\nversion: 3\n---\n## P1\nViewing only\nView only.\n\n## P2\nViewing and private printing\n\n## A1\nSNS introduction\n\n## A2\nPersonal edits\n\n## A3\nAI use permitted\n\n## cond.commercial\nCommercial use needs separate permission.\n\n## cond.transfer\nNo transfer.\n\n## cond.rights\nRights do not transfer.\n\n## cond.provenance\nDo not remove provenance.\n\n## no.A1\nNo posting.\n\n## no.A2\nNo edits.\n\n## no.A3\nNo AI use.\n";
const SCOPE_ZH: &str = "---\nversion: 3\n---\n## P1\n仅观赏\n\n## P2\n观赏与私人打印\n\n## A1\nSNS介绍\n\n## A2\n个人加工\n\n## A3\n允许AI\n\n## cond.commercial\n商用另议。\n\n## cond.transfer\n不得转让。\n\n## cond.rights\n权利不转移。\n\n## cond.provenance\n勿删除比对数据。\n\n## no.A1\n不得发布。\n\n## no.A2\n不得加工。\n\n## no.A3\n不得用于AI。\n";
const COMMON_JA: &str = "---\nversion: 2\n---\nこの画像の権利者は {handle}（{account}）です。\n共同の権利者：{coholder}\n主たる権利者：{grantor}\nあなたに許されている使い方：\n{scope}\n詳しくは {url}\n";
const COMMON_EN: &str = "---\nversion: 2\n---\nThe rights holder of these images is {handle} ({account}).\nCo-rights holder: {coholder}\nYou are permitted to:\n{scope}\nSee {url}\n";
const COMMON_ZH: &str = "---\nversion: 2\n---\n本图片的权利人为 {handle}（{account}）。\n您被允许的使用方式：\n{scope}\n详见 {url}\n";
const COUNTRY_JP_JA: &str = "---\nversion: 1\n---\n日本の法の要旨。{handle}\n";
const COUNTRY_JP_EN: &str = "---\nversion: 1\n---\nSummary of Japanese law. {handle}\n";
const NOTICE_JA: &str = "---\nversion: 1\n---\n## short\n無断転載禁止。写真には C2PA署名・透かし・識別番号があります。{code}\n\n## medium\n無断転載禁止。写真には C2PA署名・透かし・識別番号があります。{code}\n確認方法：{url}\n\n## long\n権利者：{handle}\n告知コード：{code}\n作品登録番号：{registration}\n確認方法：{url}\n";

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        Fixture { dir: tempdir() }
    }
    /// 版ごとの包み。`extra` で文言を差し替える。
    fn bundle(&self, version: u32, extra: &[(&str, &str)]) -> RefBundle {
        let dir = self.dir.join(format!("v{version}"));
        std::fs::create_dir_all(dir.join("texts")).unwrap();
        let mut files: Vec<(&str, &str)> = vec![
            ("texts/scope.ja.md", SCOPE_JA),
            ("texts/scope.en.md", SCOPE_EN),
            ("texts/scope.zh.md", SCOPE_ZH),
            ("texts/common.ja.md", COMMON_JA),
            ("texts/common.en.md", COMMON_EN),
            ("texts/common.zh.md", COMMON_ZH),
            ("texts/country.JP.ja.md", COUNTRY_JP_JA),
            ("texts/country.JP.en.md", COUNTRY_JP_EN),
            ("texts/notice.ja.md", NOTICE_JA),
        ];
        for (p, c) in extra {
            files.retain(|(q, _)| q != p);
            files.push((p, c));
        }
        let mut entries = Vec::new();
        for (p, c) in &files {
            std::fs::write(dir.join(p), c).unwrap();
            entries.push(FileEntry {
                path: p.to_string(),
                size_raw: c.len() as u64,
                size_zstd: c.len() as u64,
                budget: 1024 * 1024,
            });
        }
        let index = Index {
            schema: "nrsd.reference/1".into(),
            version,
            issued_at: "2026-10-03T00:00:00Z".into(),
            files: entries,
            corrections: Vec::new(),
            attestation: None,
        };
        std::fs::write(dir.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
        RefBundle::open(&dir).unwrap()
    }
}

fn holder() -> Holder {
    Holder {
        handle: "あや".into(),
        notice_code: NoticeCode::from_spki_der(b"test-root-spki"),
        accounts: vec![
            url::Url::parse("https://x.com/aya").unwrap(),
            url::Url::parse("https://www.instagram.com/aya/").unwrap(),
        ],
        grantor: None,
        co_rights_holder: Some(Party {
            handle: "カメラマン".into(),
            notice_code: "NRSD-AAAAA-AAAAA-AAAAA-AAAAA".into(),
        }),
    }
}

fn works() -> Vec<WorkId> {
    vec![WorkId::from_bits(1), WorkId::from_bits(2)]
}

fn record(enc: &crate::Enclosure, scope: PermittedScope, batch: Uuid) -> RightsRecord {
    RightsRecord {
        scope,
        countries: RightsRecord::countries_of(&enc.hashes),
        holder: holder(),
        batch_id: batch,
        work_ids: works(),
        ref_version: enc.ref_version,
        enclosure_hashes: enc.hashes.clone(),
    }
}

fn write_all(dir: &Path, enc: &crate::Enclosure) {
    for f in &enc.files {
        std::fs::write(dir.join(&f.name), &f.bytes).unwrap();
    }
}

#[test]
fn scope_short_and_parse() {
    let s = PermittedScope::new(Base::P2, &[Addon::A2, Addon::A1]);
    assert_eq!(s.short(), "P2+A1+A2");
    assert_eq!(PermittedScope::parse("A2+P2+A1").unwrap(), s);
    assert_eq!(PermittedScope::sns_default().short(), "P1");
    assert_eq!(RightsText::license_short(&s), "P2+A1+A2");
}

#[test]
fn scope_parse_rejects_unknown() {
    for t in ["P3", "P1+P2", "", "A1", "P1+A4"] {
        let e = PermittedScope::parse(t).err().unwrap();
        assert_eq!((e.category, e.number), (Category::INP, 13), "{t}");
    }
}

#[test]
fn build_writes_readme_country_and_odrl() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let scope = PermittedScope::new(Base::P1, &[Addon::A1]);
    let batch = Uuid::now_v7();
    let enc = EnclosureBuilder::build(&scope, &["JP".to_string()], &holder(), &batch, &works(), &b)
        .unwrap();
    let names: Vec<&str> = enc.files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, vec![README, "00_RIGHTS_JP.txt", "00_RIGHTS.json"]);
    let readme = String::from_utf8(enc.files[0].bytes.clone()).unwrap();
    // CRLF、BOM なし、3言語、差し込み、区切り。
    assert!(!readme.starts_with('\u{feff}'));
    assert!(
        !readme.contains("\n") || readme.matches("\r\n").count() == readme.matches('\n').count()
    );
    assert!(readme.contains("あや（https://x.com/aya、https://www.instagram.com/aya/）"));
    assert!(readme.contains("The rights holder of these images is あや"));
    assert!(readme.contains("本图片的权利人为 あや"));
    assert_eq!(readme.matches("----------").count(), 2);
    assert!(readme.contains("共同の権利者：カメラマン"));
    assert!(
        !readme.contains("主たる権利者"),
        "値の無い差し込みの行は落ちる"
    );
    assert!(readme.contains("P1 鑑賞のみ\r\n見るだけ。\r\nA1 SNS での紹介"));
    assert!(readme.contains("商用は別途。"));
    assert!(readme.contains("https://c2pa4cosplayer.nrsd.jp/ja/rights/"));
    let jp = String::from_utf8(enc.files[1].bytes.clone()).unwrap();
    assert!(jp.starts_with(
        "日本の法の要旨。あや\r\n\r\n----------\r\n\r\nSummary of Japanese law. あや"
    ));
    assert_eq!(enc.hashes.len(), 3);
    assert_eq!(enc.ref_version, 1);
    assert_eq!(enc.scope_version, 3);
    let used: Vec<&str> = enc
        .text_file_hashes
        .iter()
        .map(|(p, _)| p.as_str())
        .collect();
    assert_eq!(
        used,
        vec![
            "texts/common.en.md",
            "texts/common.ja.md",
            "texts/common.zh.md",
            "texts/country.JP.en.md",
            "texts/country.JP.ja.md",
            "texts/scope.en.md",
            "texts/scope.ja.md",
            "texts/scope.zh.md"
        ]
    );
}

#[test]
fn odrl_offer_follows_table() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P1, &[Addon::A1]);
    let enc = EnclosureBuilder::build(&scope, &[], &holder(), &batch, &works(), &b).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&enc.files.last().unwrap().bytes).unwrap();
    assert_eq!(v["@type"], "Offer");
    assert_eq!(v["@context"][0], "http://www.w3.org/ns/odrl.jsonld");
    assert_eq!(
        v["@context"][1]["nrsd"],
        "https://c2pa4cosplayer.nrsd.jp/ns/odrl/"
    );
    assert_eq!(
        v["uid"],
        format!("https://c2pa4cosplayer.nrsd.jp/id/policy/{batch}")
    );
    assert_eq!(v["assigner"]["name"], "あや");
    assert!(v["assigner"]["uid"]
        .as_str()
        .unwrap()
        .starts_with("https://c2pa4cosplayer.nrsd.jp/id/notice/NRSD-"));
    assert_eq!(v["nrsd:coRightsHolder"]["name"], "カメラマン");
    assert!(v.get("nrsd:grantor").is_none());
    // profile、Party の型、対象は作品の集まり1つで作品は partOf（段1設計 決め22）
    assert_eq!(v["profile"], "https://c2pa4cosplayer.nrsd.jp/ns/odrl/");
    assert_eq!(v["assigner"]["@type"], "Party");
    assert_eq!(v["nrsd:coRightsHolder"]["@type"], "Party");
    assert_eq!(v["target"]["@type"], "AssetCollection");
    assert_eq!(
        v["target"]["uid"],
        format!("https://c2pa4cosplayer.nrsd.jp/id/policy/{batch}#works")
    );
    assert_eq!(
        v["target"]["@reverse"]["partOf"][0]["uid"],
        format!(
            "https://c2pa4cosplayer.nrsd.jp/id/work/{}",
            WorkId::from_bits(1).display()
        )
    );
    let actions = |k: &str| -> Vec<String> {
        v[k].as_array()
            .unwrap()
            .iter()
            .map(|p| p["action"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        actions("permission"),
        vec!["display", "reproduce", "distribute"]
    );
    assert_eq!(
        actions("prohibition"),
        vec![
            "nrsd:commercialUse",
            "nrsd:removeProvenance",
            "modify",
            "nrsd:aiTraining",
            "nrsd:aiInference",
            "nrsd:dataMining"
        ]
    );
    let dist = &v["permission"][2];
    assert_eq!(dist["constraint"][0]["leftOperand"], "nrsd:longEdgePixels");
    assert_eq!(dist["constraint"][0]["operator"], "lteq");
    assert_eq!(dist["constraint"][0]["rightOperand"], 1080);
    assert_eq!(dist["constraint"][1]["leftOperand"], "payAmount");
    assert_eq!(dist["duty"][0]["action"], "attribute");

    let full = PermittedScope::new(Base::P2, &[Addon::A1, Addon::A2, Addon::A3]);
    let enc = EnclosureBuilder::build(&full, &[], &holder(), &batch, &works(), &b).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&enc.files.last().unwrap().bytes).unwrap();
    let perms: Vec<&str> = v["permission"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["action"].as_str().unwrap())
        .collect();
    assert_eq!(
        perms,
        vec![
            "display",
            "reproduce",
            "print",
            "distribute",
            "modify",
            "nrsd:aiTraining",
            "nrsd:aiInference",
            "nrsd:dataMining"
        ]
    );
    let pro: Vec<&str> = v["prohibition"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["action"].as_str().unwrap())
        .collect();
    assert_eq!(pro, vec!["nrsd:commercialUse", "nrsd:removeProvenance"]);
}

/// 段1設計 決め21・22（第5章 3.6 の［要確認］。第13章 5.1 の「`00_RIGHTS.json` の形の正しさ（ODRL の検証の道具）」）：
/// 許可範囲の組み合わせごとの `00_RIGHTS.json` を、一般の ODRL の検証の道具（odrl-validator。tools/odrl-check）に、本システムの
/// profile（公開ページの ns/odrl/profile.ttl）と一緒に通し、違反・警告・矛盾が無い。
#[test]
fn rights_json_passes_odrl_validator() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    assert!(
        repo.join("tools/odrl-check/node_modules/odrl-validator")
            .is_dir(),
        "`npm --prefix tools/odrl-check ci` が要る（試験の設計書 04 の E-10）"
    );
    let check = repo.join("tools/odrl-check/check.mjs");
    let profile = repo.join("site/ns/odrl/profile.ttl");
    let mut with_grantor = holder();
    with_grantor.grantor = Some(Party {
        handle: "主たる権利者".into(),
        notice_code: "NRSD-BBBBB-BBBBB-BBBBB-BBBBB".into(),
    });
    let cases = [
        (PermittedScope::new(Base::P1, &[]), holder()),
        (PermittedScope::new(Base::P2, &[Addon::A1]), holder()),
        (
            PermittedScope::new(Base::P1, &[Addon::A2, Addon::A3]),
            with_grantor,
        ),
    ];
    let dir = tempdir();
    for (scope, h) in &cases {
        let v = crate::odrl::offer(scope, &Uuid::now_v7(), h, &works());
        let file = dir.join(format!("rights-{}.json", scope.short().replace('+', "_")));
        std::fs::write(&file, crate::odrl::render(&v)).unwrap();
        let out = std::process::Command::new("node")
            .arg(&check)
            .arg(&file)
            .arg(&profile)
            .output()
            .expect("node が要る（試験の設計書 04 の E-10）");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        let r: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|_| panic!("{text}{}", String::from_utf8_lossy(&out.stderr)));
        assert!(
            out.status.success() && r["valid"] == true,
            "{}: {text}",
            scope.short()
        );
        assert_eq!(
            r["conflicts"],
            serde_json::json!([]),
            "{}: {text}",
            scope.short()
        );
        assert_eq!(
            r["validationResults"],
            serde_json::json!([]),
            "警告も無い {}: {text}",
            scope.short()
        );
    }
}

#[test]
fn build_rejects_bad_country_code() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let e = EnclosureBuilder::build(
        &PermittedScope::sns_default(),
        &["jp".to_string()],
        &holder(),
        &Uuid::now_v7(),
        &works(),
        &b,
    )
    .err()
    .unwrap();
    assert_eq!((e.category, e.number), (Category::INP, 14));
}

#[test]
fn build_fails_when_text_missing() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let e = EnclosureBuilder::build(
        &PermittedScope::sns_default(),
        &["US".to_string()],
        &holder(),
        &Uuid::now_v7(),
        &works(),
        &b,
    )
    .err()
    .unwrap();
    assert_eq!((e.category, e.number), (Category::REF, 12));
    let e = RightsText::notice_texts(NoticeLevel::Short, "en", "a", "c", None, None, None, &b)
        .err()
        .unwrap();
    assert_eq!((e.category, e.number), (Category::REF, 12));
}

#[test]
fn regenerate_reproduces_and_reports_difference() {
    let fx = Fixture::new();
    let b1 = fx.bundle(1, &[]);
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P2, &[]);
    let enc = EnclosureBuilder::build(
        &scope,
        &["JP".to_string()],
        &holder(),
        &batch,
        &works(),
        &b1,
    )
    .unwrap();
    let rec = record(&enc, scope, batch);
    assert_eq!(rec.countries, vec!["JP"]);
    let r = EnclosureBuilder::regenerate(&rec, &b1).unwrap();
    assert!(r.differs.is_empty());
    assert_eq!(r.enclosure, enc);
    let b2 = fx.bundle(
        2,
        &[(
            "texts/country.JP.ja.md",
            "---\nversion: 2\n---\n日本の法の要旨（訂正）。{handle}\n",
        )],
    );
    let r = EnclosureBuilder::regenerate(&rec, &b2).unwrap();
    assert_eq!(r.differs, vec!["00_RIGHTS_JP.txt"]);
}

#[test]
fn errata_lists_changed_files_and_is_signed() {
    let fx = Fixture::new();
    let b1 = fx.bundle(1, &[]);
    let b2 = fx.bundle(
        2,
        &[(
            "texts/country.JP.ja.md",
            "---\nversion: 2\n---\n日本の法の要旨（訂正）。{handle}\n",
        )],
    );
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P2, &[]);
    let enc = EnclosureBuilder::build(
        &scope,
        &["JP".to_string()],
        &holder(),
        &batch,
        &works(),
        &b1,
    )
    .unwrap();
    let rec = record(&enc, scope, batch);
    let signer = TestSigner::new();
    let corr = Correction {
        file: "texts/country.JP.ja.md".into(),
        since: 1,
        fixed: 2,
        reason: Text3 {
            ja: "窓口の訂正".into(),
            zh: "窗口订正".into(),
            en: "Contact fix".into(),
        },
    };
    let er = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), &signer, &[])
        .unwrap()
        .unwrap();
    assert_eq!(er.changed, vec!["00_RIGHTS_JP.txt"]);
    // 決め20：名は新しい包みの版。当てはまる行の理由を全部書く（errata_lists_every_reason_and_names_by_new_version）
    assert_eq!(er.name, crate::enclosure::errata_name(2));
    assert_eq!(er.name, "00_RIGHTS_ERRATA_2.txt");
    let corr2 = Correction {
        file: "texts/common.ja.md".into(),
        since: 1,
        fixed: 2,
        reason: Text3 {
            ja: "文言の訂正".into(),
            zh: "文言订正".into(),
            en: "Wording fix".into(),
        },
    };
    let both = EnclosureBuilder::errata(&rec, &b1, &b2, &[corr2, corr.clone()], &signer, &[])
        .unwrap()
        .unwrap();
    let both_text = String::from_utf8(both.text).unwrap();
    // 理由の行は訂正の版・ファイルの順（`texts/common…` が `texts/country…` より先）
    assert!(both_text.contains(
        "reason: 文言の訂正 / 文言订正 / Wording fix\r\nreason: 窓口の訂正 / 窗口订正 / Contact fix\r\n"
    ));
    let text = String::from_utf8(er.text.clone()).unwrap();
    assert!(text.starts_with("c2pa4cosplayer errata\r\nreference: 1 -> 2\r\nreason: 窓口の訂正 / 窗口订正 / Contact fix\r\n"));
    let jp_hash = core_common::hash::hex(&enc.hashes[1].1);
    assert!(text.contains(&format!(
        "file: 00_RIGHTS_JP.txt\r\noriginal-sha256: {jp_hash}\r\ncorrected-sha256: "
    )));
    assert!(text.contains("-日本の法の要旨。あや\r\n+日本の法の要旨（訂正）。あや\r\n"));
    let jws: Jws = serde_json::from_slice(&er.sig).unwrap();
    core_store::jws::verify(&jws, &er.text).unwrap();
    // 宣言が無い時の `.sig` は今までと同じバイト列（段2設計 5。ES256 は RFC 6979 で同じ入力から同じ署名）。
    assert_eq!(
        er.sig,
        serde_json::to_vec_pretty(&signer.sign(&er.text).unwrap()).unwrap()
    );
    // 変わらなければ無し。
    assert!(
        EnclosureBuilder::errata(&rec, &b1, &b1, std::slice::from_ref(&corr), &signer, &[])
            .unwrap()
            .is_none()
    );
}

/// 決め19：訂正の行は、誤りを含む版から訂正の前の版までで書き出し、その文言のファイルを使った作品にだけ効く（第5章 2.4）。
#[test]
fn errata_applies_bounds() {
    use crate::enclosure::errata_applies;
    let c = Correction {
        file: "texts/country.JP.ja.md".into(),
        since: 3,
        fixed: 6,
        reason: Text3 {
            ja: "訂正".into(),
            zh: "订正".into(),
            en: "Fix".into(),
        },
    };
    let used = vec![("texts/country.JP.ja.md".to_string(), "0".repeat(64))];
    assert!(!errata_applies(2, &used, &c), "誤りの入る前の版");
    assert!(errata_applies(3, &used, &c));
    assert!(errata_applies(5, &used, &c));
    assert!(!errata_applies(6, &used, &c), "訂正した版で書き出した作品");
    let other = vec![("texts/common.ja.md".to_string(), "0".repeat(64))];
    assert!(
        !errata_applies(4, &other, &c),
        "そのファイルを使っていない作品"
    );
}

#[test]
fn verify_reports_match_mismatch_missing_extra() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let scope = PermittedScope::new(Base::P1, &[]);
    let enc = EnclosureBuilder::build(
        &scope,
        &["JP".to_string()],
        &holder(),
        &Uuid::now_v7(),
        &works(),
        &b,
    )
    .unwrap();
    let out = tempdir();
    write_all(&out, &enc);
    let r = EnclosureVerifier::verify(&out, &enc.hashes, None);
    assert_eq!(r.matched.len(), 3);
    assert!(
        r.mismatched.is_empty()
            && r.missing.is_empty()
            && r.extra.is_empty()
            && r.errata.is_empty()
    );
    std::fs::write(out.join("00_RIGHTS_JP.txt"), b"tampered").unwrap();
    std::fs::remove_file(out.join(README)).unwrap();
    std::fs::write(out.join("00_RIGHTS_US.txt"), b"extra").unwrap();
    std::fs::write(out.join("photo.jpg"), b"x").unwrap();
    let r = EnclosureVerifier::verify(&out, &enc.hashes, None);
    assert_eq!(r.matched, vec!["00_RIGHTS.json"]);
    assert_eq!(r.mismatched, vec!["00_RIGHTS_JP.txt"]);
    assert_eq!(r.missing, vec![README]);
    assert_eq!(r.extra, vec!["00_RIGHTS_US.txt"]);
}

#[test]
fn verify_judges_errata() {
    let fx = Fixture::new();
    let b1 = fx.bundle(1, &[]);
    let b2 = fx.bundle(
        2,
        &[(
            "texts/common.en.md",
            "---\nversion: 3\n---\nThe rights holder is {handle}.\n",
        )],
    );
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P1, &[]);
    let enc = EnclosureBuilder::build(&scope, &[], &holder(), &batch, &works(), &b1).unwrap();
    let rec = record(&enc, scope, batch);
    let signer = TestSigner::new();
    let corr = Correction {
        file: "texts/common.en.md".into(),
        since: 1,
        fixed: 2,
        reason: Text3::default(),
    };
    let er = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), &signer, &[])
        .unwrap()
        .unwrap();
    let out = tempdir();
    write_all(&out, &enc);
    std::fs::write(out.join(ERRATA), &er.text).unwrap();
    std::fs::write(out.join(ERRATA_SIG), &er.sig).unwrap();
    let r = EnclosureVerifier::verify(&out, &enc.hashes, Some(signer.root()));
    assert_eq!(
        r.errata,
        vec![(ERRATA.to_string(), ErrataVerdict::Legitimate(vec![]))]
    );
    assert!(r.extra.is_empty());
    // 別の署名者（画像のルートと違う）。
    let other = TestSigner::new();
    let r = EnclosureVerifier::verify(&out, &enc.hashes, Some(other.root()));
    assert_eq!(
        r.errata[0].1,
        ErrataVerdict::NotLegitimate(vec!["root".into()])
    );
    // 本文を書き換えた。
    std::fs::write(
        out.join(ERRATA),
        b"c2pa4cosplayer errata\r\nfile: 00_RIGHTS_README.txt\r\noriginal-sha256: 00\r\n",
    )
    .unwrap();
    let r = EnclosureVerifier::verify(&out, &enc.hashes, Some(signer.root()));
    assert_eq!(
        r.errata[0].1,
        ErrataVerdict::NotLegitimate(vec![
            "signature".into(),
            "original 00_RIGHTS_README.txt".into()
        ])
    );
    std::fs::remove_file(out.join(ERRATA_SIG)).unwrap();
    let r = EnclosureVerifier::verify(&out, &enc.hashes, Some(signer.root()));
    assert_eq!(r.errata[0].1, ErrataVerdict::Unsigned);
}

/// 作り直しの宣言の本文（第2章 3.6。core-identity の `sign_transition` と同じ形）を `before` の鍵で作る。
fn statement_with(
    key: &SigningKey,
    x5c: &[CertDer],
    before: &CertDer,
    after: &CertDer,
    reason: &str,
) -> Transition {
    use base64::Engine as _;
    let b64s = base64::engine::general_purpose::STANDARD;
    let body = serde_json::json!({
        "schema": "nrsd.root_transition/1",
        "before": b64s.encode(before),
        "after": b64s.encode(after),
        "reason": reason,
        "at": "2046-10-01T00:00:00Z",
    });
    core_store::schema::Schema::new()
        .validate("nrsd.root_transition/1", &body)
        .unwrap();
    let payload = core_store::jcs::canonicalize(&body).unwrap();
    // 2046-10-01T00:00:00Z
    let jws = Jws::sign_es256(key, x5c, 2_421_964_800, &payload);
    Transition {
        payload: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload),
        protected: jws.protected,
        signature: jws.signature,
    }
}

fn statement(old: &TestSigner, new_root: &CertDer, reason: &str) -> Transition {
    statement_with(&old.key, &old.x5c, old.root(), new_root, reason)
}

fn code(cert: &[u8]) -> String {
    NoticeCode::from_spki_der(&core_store::jws::spki_der_of(cert).unwrap()).display()
}

/// 決め15（第5章 3.4）：作り直しの後に作った訂正版は、添えた宣言で画像のルートからたどれれば正当。
#[test]
fn errata_after_root_rotation_follows_the_statements() {
    let fx = Fixture::new();
    let b1 = fx.bundle(1, &[]);
    let b2 = fx.bundle(
        2,
        &[(
            "texts/common.en.md",
            "---\nversion: 3\n---\nThe rights holder is {handle}.\n",
        )],
    );
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P1, &[]);
    let enc = EnclosureBuilder::build(&scope, &[], &holder(), &batch, &works(), &b1).unwrap();
    let rec = record(&enc, scope, batch);
    let corr = Correction {
        file: "texts/common.en.md".into(),
        since: 1,
        fixed: 2,
        reason: Text3::default(),
    };
    // s1：画像を署名した時、s2：20年の作り直しの後、s3：漏れの疑いの作り直しの後
    let (s1, s2, s3) = (TestSigner::new(), TestSigner::new(), TestSigner::new());
    let t12 = statement(&s1, s2.root(), "twenty_years");
    let t23 = statement(&s2, s3.root(), "suspected_leak");
    let out = tempdir();
    write_all(&out, &enc);
    let put = |signer: &TestSigner, ts: &[Transition]| {
        let er = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), signer, ts)
            .unwrap()
            .unwrap();
        std::fs::write(out.join(ERRATA), &er.text).unwrap();
        std::fs::write(out.join(ERRATA_SIG), &er.sig).unwrap();
        EnclosureVerifier::verify(&out, &enc.hashes, Some(s1.root())).errata[0]
            .1
            .clone()
    };
    let not = |r: &str| ErrataVerdict::NotLegitimate(vec![r.to_string()]);
    // 宣言が無ければ今までどおりルートの不一致（直す前の判定）
    assert_eq!(put(&s2, &[]), not("root"));
    assert_eq!(
        put(&s2, std::slice::from_ref(&t12)),
        ErrataVerdict::Legitimate(vec![Hop {
            old_code: code(s1.root()),
            new_code: code(s2.root()),
            reason: TransitionReason::TwentyYears,
            at: "2046-10-01T00:00:00Z".into(),
        }])
    );
    match put(&s3, &[t12.clone(), t23.clone()]) {
        ErrataVerdict::Legitimate(h) => {
            assert_eq!(h.len(), 2);
            assert_eq!(
                (h[1].old_code.clone(), h[1].new_code.clone()),
                (code(s2.root()), code(s3.root()))
            );
            assert_eq!(
                h[1].reason,
                TransitionReason::SuspectedLeak,
                "漏れの疑いを示す"
            );
        }
        v => panic!("{v:?}"),
    }
    assert_eq!(
        put(&s3, &[t23.clone(), t12.clone()]),
        not("transition 0 root"),
        "順が逆"
    );
    assert_eq!(
        put(&s3, std::slice::from_ref(&t12)),
        not("root"),
        "途中が欠けた"
    );
    // 宣言の本文を書き換えると署名が通らない
    let mut bad = t12.clone();
    {
        use base64::Engine as _;
        let url = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let p = String::from_utf8(url.decode(&bad.payload).unwrap()).unwrap();
        bad.payload = url.encode(p.replace("twenty_years", "suspected_leak"));
    }
    assert_eq!(put(&s2, &[bad]), not("transition 0"));
    // 他人の鍵で、利用者の古いルートを x5c に名乗った宣言は、署名用の証明書がそのルートから出ていない
    let thief = TestSigner::new();
    let forged = statement_with(
        &thief.key,
        &[thief.x5c[0].clone(), s1.root().clone()],
        s1.root(),
        thief.root(),
        "twenty_years",
    );
    assert_eq!(put(&thief, &[forged]), not("transition 0"));
    // 上限（16）を超える
    assert_eq!(put(&s2, &vec![t12.clone(); 17]), not("transitions"));
    // 形の崩れた `transitions`（実装の監査 I1。公開ページの JS と同じ理由）：配列でなければ `.sig` ごと読めず、
    // ルートが一致していても `signature`。壊れた要素は `transition <番号>`
    let er = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), &s1, &[])
        .unwrap()
        .unwrap();
    std::fs::write(out.join(ERRATA), &er.text).unwrap();
    let raw = |signer: &TestSigner, transitions: serde_json::Value| {
        let mut sig = serde_json::to_value(signer.sign(&er.text).unwrap()).unwrap();
        sig["transitions"] = transitions;
        std::fs::write(out.join(ERRATA_SIG), serde_json::to_vec(&sig).unwrap()).unwrap();
        EnclosureVerifier::verify(&out, &enc.hashes, Some(s1.root())).errata[0]
            .1
            .clone()
    };
    assert_eq!(raw(&s1, serde_json::json!("x")), not("signature"));
    assert_eq!(
        raw(&s1, serde_json::json!([])),
        ErrataVerdict::Legitimate(vec![])
    );
    let er2 = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), &s2, &[])
        .unwrap()
        .unwrap();
    assert_eq!(er2.text, er.text);
    assert_eq!(
        raw(&s2, serde_json::json!([{ "payload": "x" }])),
        not("transition 0")
    );
    assert_eq!(raw(&s2, serde_json::json!(null)), not("signature"));
}

/// 訂正版を1つ作り、画像のルート `image_root` で確かめる（決め18 の試験）。
fn errata_verdict_for(
    signer: &TestSigner,
    ts: &[Transition],
    image_root: &CertDer,
) -> ErrataVerdict {
    let fx = Fixture::new();
    let b1 = fx.bundle(1, &[]);
    let b2 = fx.bundle(
        2,
        &[(
            "texts/common.en.md",
            "---\nversion: 3\n---\nThe rights holder is {handle}.\n",
        )],
    );
    let batch = Uuid::now_v7();
    let scope = PermittedScope::new(Base::P1, &[]);
    let enc = EnclosureBuilder::build(&scope, &[], &holder(), &batch, &works(), &b1).unwrap();
    let rec = record(&enc, scope, batch);
    let corr = Correction {
        file: "texts/common.en.md".into(),
        since: 1,
        fixed: 2,
        reason: Text3::default(),
    };
    let out = tempdir();
    write_all(&out, &enc);
    let er = EnclosureBuilder::errata(&rec, &b1, &b2, std::slice::from_ref(&corr), signer, ts)
        .unwrap()
        .unwrap();
    std::fs::write(out.join(ERRATA), &er.text).unwrap();
    std::fs::write(out.join(ERRATA_SIG), &er.sig).unwrap();
    EnclosureVerifier::verify(&out, &enc.hashes, Some(image_root)).errata[0]
        .1
        .clone()
}

/// 決め18：画像は延ばす前のルート、訂正版は同じ鍵で延ばした後のルートで署名 → 宣言なしで正当（前は「root」）。
#[test]
fn errata_signed_after_the_extension_is_legitimate() {
    let s1 = TestSigner::new();
    let s1x = s1.extended();
    assert_ne!(s1.root(), s1x.root());
    assert_eq!(
        errata_verdict_for(&s1x, &[], s1.root()),
        ErrataVerdict::Legitimate(vec![])
    );
    assert_eq!(
        errata_verdict_for(&TestSigner::new(), &[], s1.root()),
        ErrataVerdict::NotLegitimate(vec!["root".to_string()])
    );
}

/// 決め18：延ばした後に作り直した宣言（`before` は延ばした後のルート）を、延ばす前のルートの画像からたどれる。
#[test]
fn errata_follows_a_transition_made_after_the_extension() {
    let s1 = TestSigner::new();
    let s1x = s1.extended();
    let s2 = TestSigner::new();
    let t = statement(&s1x, s2.root(), "twenty_years");
    assert_eq!(
        errata_verdict_for(&s2, std::slice::from_ref(&t), s1.root()),
        ErrataVerdict::Legitimate(vec![Hop {
            old_code: code(s1.root()),
            new_code: code(s2.root()),
            reason: TransitionReason::TwentyYears,
            at: "2046-10-01T00:00:00Z".into(),
        }])
    );
}

/// 段2設計 4：全端末の履歴から集めた宣言（他人の物や重なりを含む）から、作品のルートから今のルートまでの道を選ぶ。
#[test]
fn transition_path_picks_the_route_from_a_pool() {
    let (s1, s2, s3) = (TestSigner::new(), TestSigner::new(), TestSigner::new());
    let (x, y) = (TestSigner::new(), TestSigner::new());
    let t12 = statement(&s1, s2.root(), "twenty_years");
    let t23 = statement(&s2, s3.root(), "suspected_leak");
    let txy = statement(&x, y.root(), "twenty_years");
    // 起点は個人のルートの指紋（core-store の決め53）
    let h = |c: &CertDer| core_store::jws::root_fingerprint(c).unwrap();
    let pool = vec![t23.clone(), txy.clone(), t12.clone(), t12.clone()];
    assert_eq!(
        transition_path(&h(s1.root()), s3.root(), &pool),
        Some(vec![t12.clone(), t23.clone()])
    );
    assert_eq!(
        transition_path(&h(s2.root()), s3.root(), &pool),
        Some(vec![t23.clone()])
    );
    assert_eq!(
        transition_path(&h(s3.root()), s3.root(), &pool),
        Some(vec![])
    );
    assert_eq!(
        transition_path(&h(s1.root()), y.root(), &pool),
        None,
        "他人の宣言へはつながらない"
    );
    assert_eq!(
        transition_path(&h(s1.root()), s3.root(), std::slice::from_ref(&t23)),
        None,
        "途中が無い"
    );
}

#[test]
fn rights_fields_follow_table() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let scope = PermittedScope::new(Base::P2, &[Addon::A1]);
    let f = RightsText::rights_fields(&scope, "ja", &holder(), Some("秋の撮影"), 2026, &b).unwrap();
    assert_eq!(f.dc_creator, vec!["あや", "カメラマン"]);
    assert_eq!(f.credit, "あや（https://x.com/aya）");
    assert_eq!(f.dc_rights, "© 2026 あや");
    assert_eq!(f.web_statement, "https://c2pa4cosplayer.nrsd.jp/en/rights/");
    assert_eq!(
        f.usage_terms[0],
        (
            "en".to_string(),
            "Viewing and private printing + SNS introduction (P2+A1)".to_string()
        )
    );
    assert_eq!(
        f.usage_terms[1],
        (
            "ja".to_string(),
            "鑑賞と私的な印刷 + SNS での紹介 (P2+A1)".to_string()
        )
    );
    assert_eq!(
        f.licensor_urls,
        vec!["https://x.com/aya", "https://www.instagram.com/aya/"]
    );
    assert_eq!(f.exif_artist, "あや; カメラマン");
    assert_eq!(f.exif_copyright, "© 2026 あや");
    assert_eq!(f.title.as_deref(), Some("秋の撮影"));
    let f = RightsText::rights_fields(&scope, "en", &holder(), None, 2026, &b).unwrap();
    assert_eq!(f.usage_terms.len(), 1);
}

#[test]
fn notice_texts_fill_and_fit() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let code = "NRSD-AAAAA-AAAAA-AAAAA-AAAAA";
    let s = RightsText::notice_texts(
        NoticeLevel::Short,
        "ja",
        "あや",
        code,
        Some("X"),
        Some(160),
        None,
        &b,
    )
    .unwrap();
    assert_eq!(
        s.text,
        format!("無断転載禁止。写真には C2PA署名・透かし・識別番号があります。{code}")
    );
    assert_eq!(s.chars, 61);
    assert_eq!(s.fits, Some(true));
    let s = RightsText::notice_texts(
        NoticeLevel::Short,
        "ja",
        "あや",
        code,
        None,
        Some(60),
        None,
        &b,
    )
    .unwrap();
    assert_eq!(s.fits, Some(false));
    let m = RightsText::notice_texts(
        NoticeLevel::Medium,
        "ja",
        "あや",
        code,
        None,
        None,
        None,
        &b,
    )
    .unwrap();
    assert!(m
        .text
        .ends_with("確認方法：https://c2pa4cosplayer.nrsd.jp/ja/verify/"));
    assert_eq!(m.fits, None);
    let l = RightsText::notice_texts(NoticeLevel::Long, "ja", "あや", code, None, None, None, &b)
        .unwrap();
    assert!(!l.text.contains("作品登録番号"), "無ければ行を落とす");
    let l = RightsText::notice_texts(
        NoticeLevel::Long,
        "ja",
        "あや",
        code,
        None,
        None,
        Some("第12345号"),
        &b,
    )
    .unwrap();
    assert!(l.text.contains("作品登録番号：第12345号"));
}

#[test]
fn deed_table_three_columns() {
    let fx = Fixture::new();
    let b = fx.bundle(1, &[]);
    let d = Deed::deed(&PermittedScope::new(Base::P1, &[Addon::A2]), "ja", &b).unwrap();
    assert_eq!(d.can, vec!["鑑賞のみ", "個人的な加工"]);
    assert_eq!(
        d.conditions,
        vec![
            "商用は別途。",
            "譲渡は不可。",
            "権利は移らない。",
            "照合データを消さない。"
        ]
    );
    assert_eq!(d.cannot, vec!["SNS に載せない。", "AI に使わない。"]);
}

#[test]
fn violation_candidates_follow_rules() {
    let rules = Chapter5Rules;
    let p1 = PermittedScope::sns_default();
    let a1 = PermittedScope::new(Base::P1, &[Addon::A1]);
    let facts = |paid, public, c2pa_missing, same, survival| RepostFacts {
        paid,
        public,
        c2pa_missing,
        pixels_identical_to_delivery: same,
        survival,
    };
    assert_eq!(
        rules.violations(
            &p1,
            &facts(false, true, true, false, PlatformC2paSurvival::Lost)
        ),
        vec![ViolationCandidate::OutOfScopePublication { a1_check: false }]
    );
    assert_eq!(
        rules.violations(
            &a1,
            &facts(true, true, true, false, PlatformC2paSurvival::Survives)
        ),
        vec![
            ViolationCandidate::OutOfScopePublication { a1_check: true },
            ViolationCandidate::CommercialUse,
            ViolationCandidate::RemovedProvenance
        ]
    );
    assert_eq!(
        rules.violations(
            &p1,
            &facts(false, false, true, true, PlatformC2paSurvival::Lost)
        ),
        vec![ViolationCandidate::RemovedProvenance]
    );
    assert!(rules
        .violations(
            &p1,
            &facts(false, false, true, false, PlatformC2paSurvival::Unknown)
        )
        .is_empty());
}

#[test]
fn line_diff_marks_lines() {
    let d = line_diff("a\nb\nc\n", "a\nx\nc\nd\n");
    assert_eq!(d, vec![" a", "-b", "+x", " c", "+d"]);
}
