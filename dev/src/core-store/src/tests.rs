// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::clock::Clock;
use core_common::error::{Category, Event};
use core_common::ids::DeviceId;
use p256::ecdsa::SigningKey;
use p256::pkcs8::DecodePrivateKey;
use serde_json::{json, Value};

use crate::chain::{Chain, ClockSource, Row, GENESIS_PREV};
use crate::jws::{CertDer, Jws, RecordSigner};
use crate::paths::Paths;
use crate::schema::Schema;

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("store-test")
}

/// 保存したバイト列の SHA-256 の16進（core-common の B-003）。
fn sha_hex(b: &[u8]) -> String {
    core_common::hash::hex(&core_common::hash::sha256(b))
}

fn paths_in(root: &Path) -> Paths {
    let p = Paths::new(&root.join("data"), &root.join("cache"), &root.join("logs"));
    p.ensure_layout().unwrap();
    p
}

/// 試験の署名者：rcgen で個人のルート（CA）と署名用の証明書を作り、p256 で ES256（段2設計「試験の署名者」）。
pub struct TestSigner {
    key: SigningKey,
    x5c: Vec<CertDer>,
    device: DeviceId,
    /// 個人のルートの鍵（PKCS#8）。同じルートの別の端末（`sibling`）と、同じ鍵で延ばしたルート（`extended_root`）に使う。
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
    pub fn new(device_byte: u8) -> TestSigner {
        use rcgen::{KeyPair, PKCS_ECDSA_P256_SHA256};
        let root_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let root_cert = test_root_params(4096).self_signed(&root_key).unwrap();
        Self::issued(&root_key, root_cert.der().to_vec(), device_byte)
    }
    /// `root_der` の下に新しい署名用の証明書を作る（`root_key` は `root_der` の鍵）。
    fn issued(root_key: &rcgen::KeyPair, root_der: CertDer, device_byte: u8) -> TestSigner {
        use rcgen::{CertificateParams, Issuer, KeyPair, PKCS_ECDSA_P256_SHA256};
        let root_params = test_root_params(4096);
        let issuer = Issuer::from_params(&root_params, root_key);
        let sign_key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256).unwrap();
        let sign_params = CertificateParams::new(Vec::<String>::new()).unwrap();
        let sign_cert = sign_params.signed_by(&sign_key, &issuer).unwrap();
        let key = SigningKey::from_pkcs8_der(&sign_key.serialize_der()).unwrap();
        TestSigner {
            key,
            x5c: vec![sign_cert.der().to_vec(), root_der],
            device: DeviceId::from_pubkey(&[device_byte; 32]),
            root_pkcs8: root_key.serialize_der(),
        }
    }
    fn root_key(&self) -> rcgen::KeyPair {
        rcgen::KeyPair::try_from(self.root_pkcs8.as_slice()).unwrap()
    }
    /// 同じ人の別の端末：同じ個人のルート（鍵と証明書）で、署名用の鍵と端末の番号だけが別（段2設計 2026-12-10 の 6）。
    pub fn sibling(&self, device_byte: u8) -> TestSigner {
        Self::issued(&self.root_key(), self.x5c[1].clone(), device_byte)
    }
    /// 同じ鍵で notAfter と通し番号だけを変えた個人のルート（第2章 3.1 の延ばし）。
    pub fn extended_root(&self) -> CertDer {
        test_root_params(4095)
            .self_signed(&self.root_key())
            .unwrap()
            .der()
            .to_vec()
    }
    /// 延ばしたルートの下の同じ人の端末（延ばした後に署名した行）。
    pub fn extended(&self, device_byte: u8) -> TestSigner {
        let root = self.extended_root();
        Self::issued(&self.root_key(), root, device_byte)
    }
    pub fn root(&self) -> &CertDer {
        &self.x5c[1]
    }
}

impl RecordSigner for TestSigner {
    fn sign(&self, payload: &[u8]) -> Result<Jws, Event> {
        // 2026-10-02T00:00:00Z
        Ok(Jws::sign_es256(
            &self.key,
            &self.x5c,
            1_790_899_200,
            payload,
        ))
    }
    fn own_roots(&self) -> Vec<CertDer> {
        vec![self.x5c[1].clone()]
    }
    fn device_id(&self) -> DeviceId {
        self.device
    }
}

const TEST_SCHEMA: &str = "nrsd.test/1";

fn test_schema() -> Arc<Schema> {
    let s = Schema::new();
    s.register_extra(
        TEST_SCHEMA,
        &json!({"type":"object","required":["schema","n"],"properties":{"schema":{"const":TEST_SCHEMA},"n":{"type":"integer"}},"additionalProperties":true}),
    );
    Arc::new(s)
}

fn body(n: i64) -> Value {
    json!({"schema": TEST_SCHEMA, "n": n})
}

fn chain_for(root: &Path, signer: Arc<dyn RecordSigner>, schema: Arc<Schema>) -> Chain {
    let paths = paths_in(root);
    let clock = Clock::open_for_test(&paths.state_dir());
    Chain::with_clock(paths, signer, schema, ClockSource::Own(clock))
}

fn err_is(e: &Event, n: u16) -> bool {
    e.category == Category::STO && e.number == n
}

pub mod jcs {
    use super::*;
    use crate::jcs::{canonicalize, canonicalize_ref, es6_number};

    /// RFC 8785 3.2.3 の例（2026-10-02 に RFC の本文で確かめた）。
    #[test]
    fn rfc8785_section_3_2_3_example() {
        let input = "{\"numbers\":[333333333.33333329,1E30,4.50,2e-3,0.000000000000000000000000001],\"string\":\"\\u20ac$\\u000F\\u000aA'\\u0042\\u0022\\u005c\\\\\\\"\\/\",\"literals\":[null,true,false]}";
        let expected = "{\"literals\":[null,true,false],\"numbers\":[333333333.3333333,1e+30,4.5,0.002,1e-27],\"string\":\"€$\\u000f\\nA'B\\\"\\\\\\\\\\\"/\"}";
        let v: Value = serde_json::from_str(input).unwrap();
        assert_eq!(String::from_utf8(canonicalize_ref(&v)).unwrap(), expected);
        assert_eq!(
            String::from_utf8(canonicalize(&v).unwrap()).unwrap(),
            expected
        );
    }

    /// RFC 8785 付録 B の数の標本。
    #[test]
    fn rfc8785_appendix_b_numbers() {
        for (bits, text) in [
            (0x0000000000000000u64, "0"),
            (0x4340000000000000, "9007199254740992"),
            (0x41b3de4355555555, "333333333.3333333"),
            (0x43143ff3c1cb0959, "1424953923781206.2"),
        ] {
            assert_eq!(es6_number(f64::from_bits(bits)), text, "{bits:x}");
        }
    }

    #[test]
    fn crate_and_reference_agree() {
        let samples = [
            json!({"b":1,"a":[1.5,2,"x\ty"],"ü":{"z":null,"é":true}}),
            json!([
                1e21,
                1e-7,
                1e-6,
                123456789012345680000.0,
                -0.0,
                0.1,
                100.0,
                f64::from_bits(0x43143ff3c1cb0959)
            ]),
            json!({"\u{1F600}":"emoji","A":"b","a":"c"}),
        ];
        for s in samples {
            assert_eq!(canonicalize(&s).unwrap(), canonicalize_ref(&s), "{s}");
        }
    }

    /// RFC 8785 付録 B の表1の全行（2026-12-15 に RFC の本文で確かめた。core-store の段1設計 決め71）。有限の24行は
    /// 部品・自前・`es6_number` の3つで比べ、NaN と Infinity（JSON に許されない）は serde_json の数に作れない事を見る。
    #[test]
    fn rfc8785_appendix_b_all_rows() {
        const ROWS: [(u64, &str); 26] = [
            (0x0000000000000000, "0"),
            (0x8000000000000000, "0"),
            (0x0000000000000001, "5e-324"),
            (0x8000000000000001, "-5e-324"),
            (0x7fefffffffffffff, "1.7976931348623157e+308"),
            (0xffefffffffffffff, "-1.7976931348623157e+308"),
            (0x4340000000000000, "9007199254740992"),
            (0xc340000000000000, "-9007199254740992"),
            (0x4430000000000000, "295147905179352830000"),
            (0x7fffffffffffffff, ""),
            (0x7ff0000000000000, ""),
            (0x44b52d02c7e14af5, "9.999999999999997e+22"),
            (0x44b52d02c7e14af6, "1e+23"),
            (0x44b52d02c7e14af7, "1.0000000000000001e+23"),
            (0x444b1ae4d6e2ef4e, "999999999999999700000"),
            (0x444b1ae4d6e2ef4f, "999999999999999900000"),
            (0x444b1ae4d6e2ef50, "1e+21"),
            (0x3eb0c6f7a0b5ed8c, "9.999999999999997e-7"),
            (0x3eb0c6f7a0b5ed8d, "0.000001"),
            (0x41b3de4355555553, "333333333.3333332"),
            (0x41b3de4355555554, "333333333.33333325"),
            (0x41b3de4355555555, "333333333.3333333"),
            (0x41b3de4355555556, "333333333.3333334"),
            (0x41b3de4355555557, "333333333.33333343"),
            (0xbecbf647612f3696, "-0.0000033333333333333333"),
            (0x43143ff3c1cb0959, "1424953923781206.2"),
        ];
        let mut bad = Vec::new();
        for (bits, want) in ROWS {
            let f = f64::from_bits(bits);
            if want.is_empty() {
                assert!(serde_json::Number::from_f64(f).is_none(), "{bits:016x}");
                continue;
            }
            let v = Value::Number(serde_json::Number::from_f64(f).unwrap());
            for (who, got) in [
                ("es6_number", es6_number(f)),
                (
                    "canonicalize",
                    String::from_utf8(canonicalize(&v).unwrap()).unwrap(),
                ),
                (
                    "canonicalize_ref",
                    String::from_utf8(canonicalize_ref(&v)).unwrap(),
                ),
            ] {
                if got != want {
                    bad.push(format!("{bits:016x} {who}: {got} (want {want})"));
                }
            }
        }
        assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    }

    /// RFC 8785 3.2.3 の鍵の並べの例：鍵は UTF-16 の符号単位の順（両方の実装）。
    #[test]
    fn rfc8785_section_3_2_3_sorting() {
        let input = r#"{"€":"Euro Sign","\r":"Carriage Return","דּ":"Hebrew Letter Dalet With Dagesh","1":"One","😀":"Emoji: Grinning Face","\u0080":"Control","ö":"Latin Small Letter O With Diaeresis"}"#;
        let want = [
            "Carriage Return",
            "One",
            "Control",
            "Latin Small Letter O With Diaeresis",
            "Euro Sign",
            "Emoji: Grinning Face",
            "Hebrew Letter Dalet With Dagesh",
        ];
        let v: Value = serde_json::from_str(input).unwrap();
        for out in [canonicalize(&v).unwrap(), canonicalize_ref(&v)] {
            let s = String::from_utf8(out).unwrap();
            let pos: Vec<usize> = want
                .iter()
                .map(|w| s.find(&format!("\"{w}\"")).unwrap())
                .collect();
            assert!(pos.windows(2).all(|p| p[0] < p[1]), "{s}");
        }
    }
}

pub mod jws {
    use super::*;

    #[test]
    fn sign_and_verify_round_trip() {
        let s = TestSigner::new(1);
        let jws = s.sign(b"payload").unwrap();
        let h = crate::jws::verify(&jws, b"payload").unwrap();
        assert_eq!(h.alg, "ES256");
        assert_eq!(h.x5c.len(), 2);
        let e = crate::jws::verify(&jws, b"payloaX").unwrap_err();
        assert!(err_is(&e, 1));
    }

    /// 署名用の証明書が x5c[1] のルートから発行されていなければ STO-001。
    #[test]
    fn verify_rejects_foreign_root() {
        let a = TestSigner::new(1);
        let b = TestSigner::new(2);
        let jws = Jws::sign_es256(
            &a.key,
            &[a.x5c[0].clone(), b.root().clone()],
            1_790_899_200,
            b"p",
        );
        assert!(err_is(&crate::jws::verify(&jws, b"p").unwrap_err(), 1));
    }

    #[test]
    fn verify_rejects_bad_header_form() {
        let s = TestSigner::new(1);
        let mut jws = s.sign(b"p").unwrap();
        jws.protected = "!!".to_string();
        assert!(err_is(&crate::jws::verify(&jws, b"p").unwrap_err(), 2));
    }

    /// 一般の JWS の道具の確かめ（下の試験）。行から `sig` を外し、キーを並べて区切りの空白を除いた JSON（行の数は整数だけ
    /// なので RFC 8785 と同じバイト列）を本文として RFC 7515 付録 F のとおり戻し、PyJWT と cryptography で検証する。
    const PYJWT_CHECK: &str = r#"
import base64, json, sys
import jwt
from cryptography import x509
row = json.loads(open(sys.argv[1], encoding="utf-8").read())
sig = row.pop("sig")
payload = json.dumps(row, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode("utf-8")
token = sig["protected"] + "." + base64.urlsafe_b64encode(payload).rstrip(b"=").decode() + "." + sig["signature"]
header = jwt.get_unverified_header(token)
certs = [x509.load_der_x509_certificate(base64.b64decode(c)) for c in header["x5c"]]
certs[0].verify_directly_issued_by(certs[1])
done = jwt.PyJWS().decode_complete(token, certs[0].public_key(), algorithms=["ES256"])
assert done["payload"] == payload
print(json.dumps(header))
print(payload.hex())
"#;

    /// 段1設計 決め66（第1章 8.3。第13章 5.1 の「JWS の detached の記録を一般の JWS の道具で」）：連鎖の1行を、証拠の束の
    /// 手順書（`core.case.verify.chain_sig`）のとおり `sig` を除いて正規化した本文で、一般の JWS の道具（PyJWT）が検証する。
    /// 見出しは JAdES（ETSI TS 119 182-1 V1.2.1 の 5.1.11）の `iat`（整数）を持ち、`sigT` と `crit` を持たない。
    #[test]
    fn record_jws_verifies_with_general_jws_tool() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        let row = c
            .append(
                "cases/C1/status/A",
                json!({"schema": TEST_SCHEMA, "n": 7, "note": "撮影の記録・転載の告知"}),
            )
            .unwrap();
        let file = root.join("row.json");
        std::fs::write(&file, row.stored_bytes()).unwrap();
        // 一般の道具の Python（試験の設計書 04 の E-10。環境変数 `NRSD_TOOLS_PYTHON`、無ければ `python3`）
        let python = std::env::var("NRSD_TOOLS_PYTHON").unwrap_or_else(|_| "python3".to_string());
        let out = std::process::Command::new(python)
            .arg("-c")
            .arg(PYJWT_CHECK)
            .arg(&file)
            .output()
            .expect("Python と PyJWT が要る（試験の設計書 04 の E-10）");
        let stdout = String::from_utf8_lossy(&out.stdout).to_string();
        assert!(
            out.status.success(),
            "{stdout}{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut lines = stdout.lines();
        let header: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
        let payload: String = row.payload().iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            lines.next(),
            Some(payload.as_str()),
            "Python の本文が JCS と同じ"
        );
        assert!(header["iat"].is_i64(), "{header}");
        assert!(
            header.get("sigT").is_none() && header.get("crit").is_none(),
            "{header}"
        );
    }

    /// 段1設計 決め66：`iat` の無い見出し（`sigT` だけの物。JAdES V1.2.1 の 5.2.1 が 2025-07-15 から新しい署名に禁じた形）は
    /// 形の誤り（STO-002）。同じ作りで `iat` を持つ見出しは通る（作りの式が jws.rs と同じことの確かめ）。
    #[test]
    fn verify_rejects_header_without_iat() {
        use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
        use base64::Engine as _;
        use p256::ecdsa::signature::Signer as _;
        let s = TestSigner::new(1);
        let make = |time: (&str, Value)| -> Jws {
            let mut header = json!({
                "alg": "ES256",
                "x5c": s.x5c.iter().map(|c| STANDARD.encode(c)).collect::<Vec<_>>(),
            });
            header[time.0] = time.1;
            let protected = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).unwrap());
            let input = format!("{protected}.{}", URL_SAFE_NO_PAD.encode(b"p"));
            let sig: p256::ecdsa::Signature = s.key.sign(input.as_bytes());
            Jws {
                protected,
                signature: URL_SAFE_NO_PAD.encode(sig.to_bytes()),
            }
        };
        let old = make(("sigT", json!("2026-10-02T00:00:00Z")));
        assert!(err_is(&crate::jws::verify(&old, b"p").unwrap_err(), 2));
        let new = make(("iat", json!(1_790_899_200)));
        crate::jws::verify(&new, b"p").unwrap();
    }
}

pub mod chain {
    use super::*;

    const STREAM: &str = "cases/C1/status/A";

    #[test]
    fn append_read_verify_round_trip() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        for i in 1..=3 {
            let r = c.append(STREAM, body(i)).unwrap();
            assert_eq!(r.seq, i as u64);
        }
        let read = c.read(STREAM).unwrap();
        assert_eq!(read.rows.len(), 3);
        assert_eq!(read.broken_after, None);
        assert_eq!(read.rows[0].prev, GENESIS_PREV);
        assert_eq!(read.rows[1].prev, sha_hex(&read.rows[0].stored_bytes()));
        c.check_head(STREAM).unwrap();
        let rep = c.verify(STREAM).unwrap();
        assert_eq!(rep.rows_checked, 3);
        assert!(
            rep.quarantined.is_empty() && rep.broken.is_empty() && rep.head_mismatch.is_empty()
        );
        assert!(root.join("data").join(format!("{STREAM}.jsonl")).exists());
        assert!(root.join("data").join(format!("{STREAM}.sig")).exists());
    }

    #[test]
    fn append_rejects_body_off_schema() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        assert!(err_is(
            &c.append(STREAM, json!({"schema": TEST_SCHEMA, "n": "x"}))
                .unwrap_err(),
            2
        ));
        assert!(err_is(
            &c.append(STREAM, json!({"schema": "nrsd.unknown/1"}))
                .unwrap_err(),
            2
        ));
        assert!(err_is(&c.append(STREAM, json!({"n": 1})).unwrap_err(), 2));
    }

    fn lines(root: &Path) -> Vec<String> {
        std::fs::read_to_string(root.join("data").join(format!("{STREAM}.jsonl")))
            .unwrap()
            .lines()
            .map(str::to_string)
            .collect()
    }
    fn write_lines(root: &Path, l: &[String]) {
        std::fs::write(
            root.join("data").join(format!("{STREAM}.jsonl")),
            l.join("\n") + "\n",
        )
        .unwrap();
    }

    /// 本文を書き換えた行は隔離され（STO-001）、続く行は「切れた」印で読める。
    #[test]
    fn tampered_body_is_quarantined() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        for i in 1..=3 {
            c.append(STREAM, body(i)).unwrap();
        }
        let mut l = lines(&root);
        l[1] = l[1].replace("\"n\":2", "\"n\":9");
        write_lines(&root, &l);
        let rep = c.verify(STREAM).unwrap();
        assert_eq!(rep.quarantined, vec![(STREAM.to_string(), 2)]);
        let q = root.join("data").join(STREAM).join("quarantine");
        assert_eq!(std::fs::read_dir(&q).unwrap().count(), 1);
        let read = c.read(STREAM).unwrap();
        assert_eq!(
            read.rows.iter().map(|r| r.seq).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(read.broken_after, Some(3));
        c.check_head(STREAM).unwrap();
    }

    /// 行が抜けても残りは読め、prev の不一致は印だけ（STO-003）。
    #[test]
    fn missing_row_marks_broken_but_keeps_rest() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        for i in 1..=3 {
            c.append(STREAM, body(i)).unwrap();
        }
        let mut l = lines(&root);
        l.remove(1);
        write_lines(&root, &l);
        let read = c.read(STREAM).unwrap();
        assert_eq!(
            read.rows.iter().map(|r| r.seq).collect::<Vec<_>>(),
            vec![1, 3]
        );
        assert_eq!(read.broken_after, Some(3));
        let rep = c.verify(STREAM).unwrap();
        assert_eq!(rep.broken, vec![(STREAM.to_string(), 3)]);
        assert!(rep.quarantined.is_empty());
        assert!(rep.head_mismatch.is_empty());
    }

    /// 末尾の切り落としは先端の記録で分かる（STO-004）。
    #[test]
    fn truncated_tail_is_head_mismatch() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        for i in 1..=3 {
            c.append(STREAM, body(i)).unwrap();
        }
        let mut l = lines(&root);
        l.pop();
        write_lines(&root, &l);
        assert!(err_is(&c.check_head(STREAM).unwrap_err(), 4));
        let rep = c.verify(STREAM).unwrap();
        assert_eq!(rep.head_mismatch, vec![STREAM.to_string()]);
        assert_eq!(c.read(STREAM).unwrap().rows.len(), 2);
    }

    /// 追記は流れの末尾に足し、前の行のバイトを書き換えない（段1設計 決め58。置き換えでは一括の枚数の2乗）。
    #[test]
    fn append_keeps_earlier_bytes() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        c.append(STREAM, body(1)).unwrap();
        c.append(STREAM, body(2)).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let before = std::fs::read(&path).unwrap();
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(&path).unwrap().ino()
        };
        c.append(STREAM, body(3)).unwrap();
        let after = std::fs::read(&path).unwrap();
        assert_eq!(&after[..before.len()], &before[..]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().ino(),
                ino,
                "置き換えでなく末尾に足す"
            );
        }
        assert_eq!(c.read(STREAM).unwrap().rows.len(), 3);
    }

    /// 末尾の書きかけ（改行の無いごみ）は、次に足す時に退けてから足す（決め58 (c)、段2設計 項2）。
    #[test]
    fn append_after_a_torn_tail() {
        let root = tempdir();
        let s: Arc<dyn RecordSigner> = Arc::new(TestSigner::new(1));
        let a = chain_for(&root, s.clone(), test_schema());
        a.append(STREAM, body(1)).unwrap();
        a.append(STREAM, body(2)).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"0b1f").unwrap();
        drop(f);
        let b = chain_for(&root, s, test_schema());
        b.append(STREAM, body(3)).unwrap();
        let r = b.read(STREAM).unwrap();
        assert_eq!(r.rows.len(), 3);
        assert_eq!(r.broken_after, None, "連なりが切れない");
        b.check_head(STREAM).unwrap();
        let q = paths_in(&root).data_dir().join(STREAM).join("quarantine");
        assert_eq!(
            std::fs::read_dir(&q).unwrap().count(),
            1,
            "書きかけを退ける"
        );
    }

    /// 同じ根の2つの `Chain` が交互に足しても連なりが切れない（記憶の状態はファイルの長さで読み直す。段1設計 SD2）。
    #[test]
    fn two_chains_on_one_root_append_in_turn() {
        let root = tempdir();
        // 同じ利用者の2つの App：署名の口（鍵と個人のルート）を共有する（`TestSigner::new` は呼ぶたびに別のルート）
        let s: Arc<dyn RecordSigner> = Arc::new(TestSigner::new(1));
        let a = chain_for(&root, s.clone(), test_schema());
        let b = chain_for(&root, s, test_schema());
        a.append(STREAM, body(1)).unwrap();
        b.append(STREAM, body(2)).unwrap();
        a.append(STREAM, body(3)).unwrap();
        b.append(STREAM, body(4)).unwrap();
        let r = a.read(STREAM).unwrap();
        assert_eq!(r.rows.len(), 4);
        assert_eq!(r.broken_after, None);
        a.check_head(STREAM).unwrap();
    }

    /// 記憶の状態は長さだけでなく末尾の行のバイトでも今のファイルと比べる。同じ長さで書き換わった（ほかの連鎖の
    /// 書き直し・控えからの戻し）時に、古い記憶の `prev` で足さない（段1設計 SD7）。
    #[test]
    fn append_notices_a_same_length_rewrite() {
        let root = tempdir();
        let a = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        a.append(STREAM, body(1)).unwrap();
        a.append(STREAM, body(2)).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut bytes = std::fs::read(&path).unwrap();
        let len = bytes.len();
        // 末尾の行の電子署名の1字を同じ長さで替える
        let key = b"\"signature\":\"";
        let at = bytes.windows(key.len()).rposition(|w| w == key).unwrap() + key.len();
        bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len() as usize, len);
        let last = bytes[..len - 1]
            .split(|b| *b == b'\n')
            .next_back()
            .unwrap()
            .to_vec();
        let row = a.append(STREAM, body(3)).unwrap();
        assert_eq!(row.prev, sha_hex(&last), "今の末尾の行に連ねる");
    }

    /// 書きかけの範囲は改行のバイトを含み得る（ごみ・順の違う書き込み）。末尾から解ける行に当たるまで全部退ける
    /// （段1設計 SD8）。
    #[test]
    fn append_after_a_torn_tail_with_newlines() {
        let root = tempdir();
        let s: Arc<dyn RecordSigner> = Arc::new(TestSigner::new(1));
        let a = chain_for(&root, s.clone(), test_schema());
        a.append(STREAM, body(1)).unwrap();
        a.append(STREAM, body(2)).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\n\0\0\0\n\n{\"se").unwrap();
        drop(f);
        let b = chain_for(&root, s, test_schema());
        b.append(STREAM, body(3)).unwrap();
        let r = b.read(STREAM).unwrap();
        assert_eq!(r.rows.len(), 3);
        assert_eq!(r.broken_after, None, "連なりが切れない");
        b.check_head(STREAM).unwrap();
        let q = paths_in(&root).data_dir().join(STREAM).join("quarantine");
        assert_eq!(
            std::fs::read_dir(&q).unwrap().count(),
            1,
            "書きかけを1つにまとめて退ける"
        );
    }

    /// 流れの末尾に改行の無い断片（書いている途中の行の頭、電源断の書きかけ）があっても、錠を取らずに読む口は
    /// 最後の改行までだけを読む（段1設計 SD9）。
    #[test]
    fn read_and_head_skip_an_unfinished_line() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        c.append(STREAM, body(1)).unwrap();
        c.append(STREAM, body(2)).unwrap();
        let head = c.head(STREAM).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"9a").unwrap();
        drop(f);
        let r = c.read(STREAM).unwrap();
        assert_eq!((r.rows.len(), r.broken_after), (2, None));
        assert_eq!(c.head(STREAM).unwrap(), head);
    }

    /// 電源断の書きかけを退けた起動の検証は、先端を残す行の末尾と比べ、切り落としの知らせを出さない（段1設計 SD10）。
    /// 書きかけは隔離の場所へ1つにまとめて移すが、壊れた行には数えない（`torn` に入れる。SD12、第1章 14.2）。
    #[test]
    fn verify_after_a_torn_tail_keeps_the_head() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        c.append(STREAM, body(1)).unwrap();
        c.append(STREAM, body(2)).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"9a\n\0\0").unwrap();
        drop(f);
        let rep = c.verify(STREAM).unwrap();
        assert!(rep.head_mismatch.is_empty(), "{:?}", rep.head_mismatch);
        assert!(rep.quarantined.is_empty(), "{:?}", rep.quarantined);
        assert_eq!(rep.torn, vec![STREAM.to_string()]);
        let q = paths_in(&root).data_dir().join(STREAM).join("quarantine");
        assert_eq!(std::fs::read_dir(&q).unwrap().count(), 1);
        assert!(std::fs::read(&path).unwrap().ends_with(b"\n"), "切り詰める");
        c.check_head(STREAM).unwrap();
        assert_eq!(c.read(STREAM).unwrap().rows.len(), 2);
    }

    /// 流れの組を錠の下で写す口：写しは最後の改行まで、`.sig` も写り、先端は写した行の物（段1設計 SD9。core-case の
    /// 証拠の束が使う）。
    #[test]
    fn copy_stream_copies_a_committed_pair() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        c.append(STREAM, body(1)).unwrap();
        c.append(STREAM, body(2)).unwrap();
        let head = c.head(STREAM).unwrap();
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let committed = std::fs::read(&path).unwrap();
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"9a").unwrap();
        drop(f);
        let into = root.join("bag");
        assert_eq!(c.copy_stream(STREAM, &into, "s/case").unwrap(), Some(head));
        assert_eq!(std::fs::read(into.join("s/case.jsonl")).unwrap(), committed);
        assert!(into.join("s/case.sig").is_file());
        assert_eq!(c.copy_stream("cases/none", &into, "none").unwrap(), None);
        assert!(!into.join("none.jsonl").exists());
    }

    /// 1本の stream は1つの端末だけが書く（STO-012）。
    #[test]
    fn append_rejects_other_device_stream() {
        let root = tempdir();
        let a = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        a.append(STREAM, body(1)).unwrap();
        let b = chain_for(&root, Arc::new(TestSigner::new(2)), test_schema());
        assert!(err_is(&b.append(STREAM, body(2)).unwrap_err(), 12));
        assert_eq!(a.read(STREAM).unwrap().rows.len(), 1);
    }

    /// 端末の番号が取れない署名の口（鍵保管が読めない）では、流れの持ち主の確かめの前にその誤りを返す
    /// （段1設計 決め57。ゼロの番号で STO-012 にしない）。
    #[test]
    fn append_reports_device_error_before_owner_check() {
        struct Unknown(TestSigner);
        impl RecordSigner for Unknown {
            fn sign(&self, _payload: &[u8]) -> Result<Jws, Event> {
                Err(Event::new(Category::AUT, 4))
            }
            fn own_roots(&self) -> Vec<CertDer> {
                self.0.own_roots()
            }
            fn device_id(&self) -> DeviceId {
                DeviceId::from_pubkey(&[0; 32])
            }
            fn try_device_id(&self) -> Result<DeviceId, Event> {
                Err(Event::new(Category::AUT, 4))
            }
        }
        let root = tempdir();
        let a = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        a.append(STREAM, body(1)).unwrap();
        let b = chain_for(&root, Arc::new(Unknown(TestSigner::new(1))), test_schema());
        let e = b.append(STREAM, body(2)).unwrap_err();
        assert_eq!((e.category, e.number), (Category::AUT, 4), "{e:?}");
        assert_eq!(a.read(STREAM).unwrap().rows.len(), 1);
    }

    /// 別の端末の行をその端末の stream に揃える（第1章 8.3、第8章 5.4）。
    #[test]
    fn merge_rows_copies_other_device_chain() {
        let root_a = tempdir();
        let sa = TestSigner::new(1);
        let sb = sa.sibling(2);
        let a = chain_for(&root_a, Arc::new(sa), test_schema());
        let rows: Vec<Row> = (1..=3)
            .map(|i| a.append(STREAM, body(i)).unwrap())
            .collect();
        let root_b = tempdir();
        let b = chain_for(&root_b, Arc::new(sb), test_schema());
        let rep = b.merge_rows(STREAM, rows.clone()).unwrap();
        assert_eq!(rep.added, 3);
        assert!(rep.conflicts.is_empty() && rep.skipped.is_empty() && rep.rejected.is_empty());
        assert_eq!(b.read(STREAM).unwrap().rows, rows);
        b.check_head(STREAM).unwrap();
        // 同じ行をもう一度：足さない
        assert_eq!(b.merge_rows(STREAM, rows.clone()).unwrap().added, 0);
        // 抜けのある行：足さない
        let r5 = a.append(STREAM, body(4)).unwrap();
        let r5 = a.append(STREAM, body(5)).map(|_| r5).unwrap();
        let later = a.read(STREAM).unwrap().rows;
        let rep = b.merge_rows(STREAM, vec![later[4].clone()]).unwrap();
        assert_eq!(rep.skipped, vec![5]);
        let _ = r5;
        // 同じ seq で中身が違う：衝突として残す
        let mut forged = later[1].clone();
        forged.body = body(99);
        forged.sig = a.signer().sign(&forged.payload()).unwrap();
        let rep = b.merge_rows(STREAM, vec![forged]).unwrap();
        assert_eq!(rep.conflicts.len(), 1);
        assert_eq!(
            std::fs::read_dir(root_b.join("data").join(STREAM).join("conflict"))
                .unwrap()
                .count(),
            1
        );
        // 署名の壊れた行：受けない
        let mut bad = later[3].clone();
        bad.body = body(100);
        let rep = b.merge_rows(STREAM, vec![bad]).unwrap();
        assert_eq!(rep.rejected, vec![4]);
        // 自分の端末の行は自分の stream に続けて足せる（控えからの戻し）
        let rep = b.merge_rows(STREAM, later[3..].to_vec()).unwrap();
        assert_eq!(rep.added, 2);
        assert_eq!(b.read(STREAM).unwrap().rows.len(), 5);
    }

    /// 末尾に書きかけのある流れへの揃え：書きかけを退けてから足す（段1設計 SD14。書きかけを行に数えると、先端が断片の
    /// ハッシュになり、続く行を全部「続かない」として飛ばす）。
    #[test]
    fn merge_rows_after_a_torn_tail() {
        let root_a = tempdir();
        let sa = TestSigner::new(1);
        let sb = sa.sibling(2);
        let a = chain_for(&root_a, Arc::new(sa), test_schema());
        let rows: Vec<Row> = (1..=3)
            .map(|i| a.append(STREAM, body(i)).unwrap())
            .collect();
        let root_b = tempdir();
        let b = chain_for(&root_b, Arc::new(sb), test_schema());
        assert_eq!(b.merge_rows(STREAM, rows[..2].to_vec()).unwrap().added, 2);
        let data_b = root_b.join("data");
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(data_b.join(format!("{STREAM}.jsonl")))
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"9a").unwrap();
        drop(f);
        let rep = b.merge_rows(STREAM, rows[2..].to_vec()).unwrap();
        assert_eq!((rep.added, rep.skipped.clone()), (1, vec![]));
        let r = b.read(STREAM).unwrap();
        assert_eq!((r.rows.len(), r.broken_after), (3, None));
        b.check_head(STREAM).unwrap();
        let q = data_b.join(STREAM).join("quarantine");
        assert_eq!(std::fs::read_dir(&q).unwrap().count(), 1, "書きかけを残す");
    }

    /// 末尾に書きかけのある流れで1行を隔離しても、書きかけを行として書き戻さず、先端は確定した最後の行（SD14）。
    #[test]
    fn quarantine_after_a_torn_tail_keeps_the_head() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        for i in 1..=3 {
            c.append(STREAM, body(i)).unwrap();
        }
        let path = paths_in(&root).data_dir().join(format!("{STREAM}.jsonl"));
        let mut f = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        std::io::Write::write_all(&mut f, b"{\"prev\":\"9a").unwrap();
        drop(f);
        c.quarantine(STREAM, 2).unwrap();
        c.check_head(STREAM).unwrap();
        assert!(c.verify(STREAM).unwrap().head_mismatch.is_empty());
        assert_eq!(
            std::fs::read(&path)
                .unwrap()
                .iter()
                .filter(|b| **b == b'\n')
                .count(),
            2
        );
    }

    #[test]
    fn read_merged_orders_by_clock_then_device() {
        let root_a = tempdir();
        let sa = TestSigner::new(1);
        let sb = sa.sibling(2);
        let a = chain_for(&root_a, Arc::new(sa), test_schema());
        let b = chain_for(&root_a, Arc::new(sb), test_schema());
        a.append("cases/C1/status/A", body(1)).unwrap();
        b.append("cases/C1/status/B", body(2)).unwrap();
        a.append("cases/C1/status/A", body(3)).unwrap();
        let merged = a
            .read_merged(&[
                "cases/C1/status/A".to_string(),
                "cases/C1/status/B".to_string(),
            ])
            .unwrap();
        assert_eq!(merged.rows.len(), 3);
        assert!(!merged.broken);
        for w in merged.rows.windows(2) {
            assert!(w[0].clock.wall <= w[1].clock.wall);
        }
    }

    /// 検証済みの行から先だけ確かめる（第8章 4）。
    #[test]
    fn verify_from_checks_only_new_rows() {
        let root = tempdir();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), test_schema());
        c.append(STREAM, body(1)).unwrap();
        let r2 = c.append(STREAM, body(2)).unwrap();
        let sha2 = sha_hex(&r2.stored_bytes());
        assert_eq!(c.verify_from(STREAM, 2, &sha2).unwrap().rows_checked, 0);
        c.append(STREAM, body(3)).unwrap();
        let rep = c.verify_from(STREAM, 2, &sha2).unwrap();
        assert_eq!(rep.rows_checked, 1);
        assert!(rep.broken.is_empty());
        // 検証済みの行が見つからなければ全件
        assert_eq!(
            c.verify_from(STREAM, 2, GENESIS_PREV).unwrap().rows_checked,
            3
        );
    }

    #[test]
    fn embedded_signatures_round_trip() {
        let root = tempdir();
        let signer = Arc::new(TestSigner::new(1));
        let c = chain_for(&root, signer.clone(), test_schema());
        let doc = c
            .sign_embedded(json!({"schema":"nrsd.grant/1","id":"G1"}))
            .unwrap();
        assert_eq!(doc["signatures"].as_array().unwrap().len(), 1);
        let who = c.verify_embedded(&doc).unwrap();
        assert_eq!(&who.signer_root, signer.root());
        assert!(who.notice_code.display().starts_with("NRSD-"));
        // 2つ目の署名（共同の権利の書面）
        let other = chain_for(&root, Arc::new(TestSigner::new(2)), test_schema());
        let doc2 = other.sign_embedded(doc.clone()).unwrap();
        assert_eq!(doc2["signatures"].as_array().unwrap().len(), 2);
        c.verify_embedded(&doc2).unwrap();
        let mut tampered = doc;
        tampered["id"] = json!("G2");
        assert!(err_is(&c.verify_embedded(&tampered).unwrap_err(), 1));
    }

    /// 連鎖の行は書き換えず、読む時に新しい版へ直す（第9章 4.4）。
    #[test]
    fn read_migrates_body_without_rewriting_file() {
        let root = tempdir();
        let schema = test_schema();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), schema.clone());
        c.append(STREAM, body(1)).unwrap();
        let before = lines(&root);
        schema.register_migration(
            "nrsd.test",
            1,
            2,
            Box::new(|mut v| {
                v["schema"] = json!("nrsd.test/2");
                v["m"] = json!(true);
                Ok(v)
            }),
        );
        // 移した本文は最新の形で確かめる（段1設計 26）
        schema.register_extra(
            "nrsd.test/2",
            &json!({"type":"object","required":["schema","m"]}),
        );
        let read = c.read(STREAM).unwrap();
        assert_eq!(read.rows[0].body["schema"], json!("nrsd.test/2"));
        assert_eq!(read.rows[0].body["m"], json!(true));
        assert_eq!(lines(&root), before);
        assert!(c.verify(STREAM).unwrap().quarantined.is_empty());
    }

    /// 本文の形が合わない行（署名は通る）：読む時は外して印（ファイルは動かさない）、起動の時の検証で隔離（段1設計 26）。
    #[test]
    fn invalid_body_is_dropped_on_read_and_quarantined_on_verify() {
        let root = tempdir();
        let schema = test_schema();
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), schema.clone());
        c.append(STREAM, body(1)).unwrap();
        c.append(STREAM, body(2)).unwrap();
        // 形を厳しくする：n は 1 だけ（2行目が合わなくなる）
        schema.register_extra(
            TEST_SCHEMA,
            &json!({"type":"object","required":["schema","n"],"properties":{"n":{"const":1}}}),
        );
        let read = c.read(STREAM).unwrap();
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.broken_after, Some(2));
        assert_eq!(lines(&root).len(), 2);
        let rep = c.verify(STREAM).unwrap();
        assert_eq!(rep.quarantined, vec![(STREAM.to_string(), 2)]);
        assert_eq!(lines(&root).len(), 1);
    }

    /// 新しい版の本文の行：確かめずに残して印、その stream には足さない（STO-005）。古い版の本文の追記は STO-002（段1設計 17・26）。
    #[test]
    fn newer_body_rows_and_old_version_append() {
        let root = tempdir();
        let newer_schema = test_schema();
        newer_schema.register_extra("nrsd.test/9", &json!({"type":"object"}));
        // 同じ人の同じ端末（同じ署名者）で、新しい版のアプリが書き、前の版のアプリが読む
        let me = Arc::new(TestSigner::new(1));
        let writer = chain_for(&root, me.clone(), newer_schema);
        writer
            .append(STREAM, json!({"schema":"nrsd.test/9","n":1}))
            .unwrap();
        let c = chain_for(&root, me.clone(), test_schema());
        let read = c.read(STREAM).unwrap();
        assert!(read.newer);
        assert_eq!(read.rows.len(), 1);
        assert_eq!(read.broken_after, None);
        assert!(err_is(&c.append(STREAM, body(2)).unwrap_err(), 5));
        let s2 = test_schema();
        s2.register_extra("nrsd.test/2", &json!({"type":"object"}));
        let c2 = chain_for(&root, me, s2);
        assert!(err_is(
            &c2.append("cases/C2/status/A", body(1)).unwrap_err(),
            2
        ));
    }

    /// その端末の最後の行（段1設計 21・32）：単調な番号が最大の行。別の端末の stream は見ない。
    #[test]
    fn own_tip_takes_max_mono_of_the_device() {
        let root = tempdir();
        let s1 = Arc::new(TestSigner::new(1));
        let c = chain_for(&root, s1.clone(), test_schema());
        c.append("cases/C1/status/A", body(1)).unwrap();
        c.append("cases/C2/status/A", body(2)).unwrap();
        let last = c.append("cases/C1/status/A", body(3)).unwrap();
        let other = chain_for(&root, Arc::new(TestSigner::new(2)), test_schema());
        for i in 0..5 {
            other.append("cases/C3/status/B", body(i)).unwrap();
        }
        let tip = c.own_tip(&s1.device_id()).unwrap().unwrap();
        assert_eq!(tip.mono, last.clock.mono);
        assert_eq!(tip.wall, last.clock.wall);
        assert_eq!(c.own_tip(&DeviceId::from_pubkey(&[9; 32])).unwrap(), None);
    }

    /// STO-017（段1設計 決め54）：署名は通るが自分のルートでない行は、読みに出さず `untrusted` に入れ、確かめは
    /// 隔離せずファイルに残す。同じ鍵で延ばしたルートの行は自分の行として読める。
    #[test]
    fn foreign_root_rows_are_untrusted_not_quarantined() {
        let root = tempdir();
        let me = TestSigner::new(1);
        let extended = me.extended(2);
        let a = chain_for(&root, Arc::new(me), test_schema());
        a.append(STREAM, body(1)).unwrap();
        // 他人の行（別の鍵のルート）を同じ置き場の別の stream に
        let foreign = chain_for(&root, Arc::new(TestSigner::new(3)), test_schema());
        let fs = "cases/C9/status/F";
        foreign.append(fs, body(1)).unwrap();
        foreign.append(fs, body(2)).unwrap();
        let r = a.read(fs).unwrap();
        assert!(r.rows.is_empty());
        assert_eq!(r.untrusted, vec![1, 2]);
        assert_eq!(r.broken_after, None);
        let rep = a.verify(fs).unwrap();
        assert!(rep.quarantined.is_empty() && rep.head_mismatch.is_empty());
        assert_eq!(
            rep.untrusted,
            vec![
                (fs.to_string(), 0),
                (fs.to_string(), 1),
                (fs.to_string(), 2)
            ]
        );
        let lines = std::fs::read_to_string(root.join("data").join(format!("{fs}.jsonl"))).unwrap();
        assert_eq!(lines.lines().count(), 2, "隔離しない");
        // 自分の stream は今までどおり
        assert_eq!(a.read(STREAM).unwrap().rows.len(), 1);
        assert!(a.verify(STREAM).unwrap().untrusted.is_empty());
        // 同じ鍵で延ばしたルートで署名した行（延ばした後の同じ人の端末）は自分の行
        let es = "cases/C9/status/E";
        let ext = chain_for(&root, Arc::new(extended), test_schema());
        ext.append(es, body(1)).unwrap();
        let r = a.read(es).unwrap();
        assert_eq!((r.rows.len(), r.untrusted.len()), (1, 0));
        assert!(a.verify(es).unwrap().untrusted.is_empty());
    }

    /// 揃える時は署名だけを見て置き（段1設計 決め54）、そのルートを信頼する署名者になった後に使える。
    #[test]
    fn merge_rows_keeps_foreign_root_rows_for_later() {
        let root_f = tempdir();
        let other = TestSigner::new(3);
        let adopted = other.sibling(4);
        let f = chain_for(&root_f, Arc::new(other), test_schema());
        let rows: Vec<Row> = (1..=2)
            .map(|i| f.append(STREAM, body(i)).unwrap())
            .collect();
        let root_b = tempdir();
        let b = chain_for(&root_b, Arc::new(TestSigner::new(4)), test_schema());
        let rep = b.merge_rows(STREAM, rows.clone()).unwrap();
        assert_eq!(rep.added, 2);
        assert!(rep.rejected.is_empty());
        let r = b.read(STREAM).unwrap();
        assert!(r.rows.is_empty());
        assert_eq!(r.untrusted, vec![1, 2]);
        // 身元を入れた後（そのルートを信頼する署名者）
        let after = chain_for(&root_b, Arc::new(adopted), test_schema());
        assert_eq!(after.read(STREAM).unwrap().rows, rows);
    }
}

/// 個人のルートの指紋と鍵での比べ、作り直しの宣言のたどり（段1設計 決め52・53）。
pub mod roots {
    use super::*;
    use crate::jws::{root_fingerprint, same_root};
    use crate::transition::{follow, transition_path, Transition, SCHEMA};
    use base64::Engine as _;

    fn declaration(old: &TestSigner, new_root: &CertDer, reason: &str) -> Transition {
        let std = base64::engine::general_purpose::STANDARD;
        let body = json!({
            "schema": SCHEMA,
            "before": std.encode(old.root()),
            "after": std.encode(new_root),
            "reason": reason,
            "at": "2026-12-10T00:00:00Z",
        });
        let payload = crate::jcs::canonicalize(&body).unwrap();
        let jws = Jws::sign_es256(&old.key, &old.x5c, 1_796_860_800, &payload);
        Transition {
            payload: base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(&payload),
            protected: jws.protected,
            signature: jws.signature,
        }
    }

    /// 第2章 2.4：指紋は SubjectPublicKeyInfo の DER の SHA-256（試験ベクトル dev/schemas/vectors/certs.json の個人のルート。
    /// 同じ SPKI は notice-code.json の「root of certs.json」）。証明書の SHA-256 とは違う。
    #[test]
    fn root_fingerprint_is_spki_sha256() {
        let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas/vectors/certs.json");
        let v: Value = serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap();
        let der = hex_decode(v["root"]["der"].as_str().unwrap());
        let fp = root_fingerprint(&der).unwrap();
        assert_eq!(
            core_common::hash::hex(&fp),
            "944a8a8ca3f114002b2332029b092e43a1792876861d767a16cf834e70afead2"
        );
        assert_ne!(fp, core_common::hash::sha256(&der));
        assert_eq!(
            core_common::ids::NoticeCode::from_spki_der(&hex_decode(
                v["root"]["spki_der"].as_str().unwrap()
            ))
            .display(),
            v["notice_code"].as_str().unwrap()
        );
        assert!(root_fingerprint(b"not a certificate").is_err());
    }

    fn hex_decode(s: &str) -> Vec<u8> {
        (0..s.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
            .collect()
    }

    /// 同じ鍵で notAfter だけ違う2つの証明書は同じルート（第2章 3.1 の延ばし）。別の鍵・読めない物は違う。
    #[test]
    fn same_root_ignores_reissued_cert() {
        let a = TestSigner::new(1);
        let ext = a.extended_root();
        assert_ne!(a.root(), &ext);
        assert!(same_root(a.root(), &ext));
        assert_eq!(
            root_fingerprint(a.root()).unwrap(),
            root_fingerprint(&ext).unwrap()
        );
        let b = TestSigner::new(2);
        assert!(!same_root(a.root(), b.root()));
        assert!(!same_root(b"junk", a.root()));
    }

    /// 延ばした後のルートで作った宣言を、延ばす前のルートの指紋から（延ばした先にも）たどれる。
    #[test]
    fn transition_path_follows_keys_across_extension() {
        let a = TestSigner::new(1);
        let a_ext = a.extended(1);
        let b = TestSigner::new(2);
        let decl = declaration(&a_ext, b.root(), "twenty_years");
        let from = root_fingerprint(a.root()).unwrap();
        let path = transition_path(&from, b.root(), std::slice::from_ref(&decl)).unwrap();
        assert_eq!(path, vec![decl.clone()]);
        let path = transition_path(&from, &b.extended_root(), std::slice::from_ref(&decl)).unwrap();
        assert_eq!(path.len(), 1);
        assert_eq!(
            transition_path(&from, &a_ext.root().clone(), &[]).unwrap(),
            Vec::<Transition>::new()
        );
        assert!(transition_path(&from, TestSigner::new(3).root(), &[decl]).is_none());
    }

    #[test]
    fn follow_accepts_extended_roots() {
        let a = TestSigner::new(1);
        let a_ext = a.extended(1);
        let b = TestSigner::new(2);
        let decl = serde_json::to_value(declaration(&a_ext, b.root(), "twenty_years")).unwrap();
        let hops = follow(a.root(), &b.extended_root(), std::slice::from_ref(&decl)).unwrap();
        assert_eq!(hops.len(), 1);
        assert_eq!(follow(a.root(), a_ext.root(), &[]).unwrap(), vec![]);
        assert_eq!(follow(a.root(), b.root(), &[]).unwrap_err(), "root");
        let other = TestSigner::new(3);
        assert_eq!(
            follow(other.root(), b.root(), &[decl]).unwrap_err(),
            "transition 0 root"
        );
    }
}

pub mod startup {
    use super::*;
    use crate::startup::{verify_all_on_startup, LastVerify};

    #[test]
    fn startup_verification_is_incremental() {
        let root = tempdir();
        let c = Arc::new(chain_for(
            &root,
            Arc::new(TestSigner::new(1)),
            test_schema(),
        ));
        let idx = crate::work_index::WorkIndex::open(c.clone());
        c.append("works/2026/B1", body(1)).unwrap();
        c.append("works/2026/B1", body(2)).unwrap();
        c.append("identity/history/A", body(3)).unwrap();
        let rep = verify_all_on_startup(c.paths(), &c, &idx).unwrap();
        assert_eq!(
            (rep.chains.streams_checked, rep.chains.rows_checked),
            (2, 3)
        );
        // 全件の時は索引も照らす（第8章 4）。作品データの行が無いので checked 0
        assert_eq!(rep.index.as_ref().map(|i| i.checked), Some(0));
        let lv: LastVerify = serde_json::from_str(
            &std::fs::read_to_string(c.paths().state_dir().join("last-verify.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(lv.schema, crate::startup::SCHEMA);
        assert!(lv.full_at.is_some());
        assert_eq!(lv.streams["works/2026/B1"].seq, 2);
        Schema::new()
            .validate(crate::startup::SCHEMA, &serde_json::to_value(&lv).unwrap())
            .unwrap();
        // 2回目：全件は1日1回なので、変わっていない stream は確かめない
        c.append("works/2026/B1", body(4)).unwrap();
        let rep = verify_all_on_startup(c.paths(), &c, &idx).unwrap();
        assert_eq!(rep.chains.rows_checked, 1);
        assert!(rep.index.is_none());
    }
}

pub mod schema {
    use super::*;

    fn settings_v1() -> Value {
        json!({"schema":"nrsd.settings/1","entries":{}})
    }

    #[test]
    fn embedded_schemas_are_listed_and_validate() {
        let list = Schema::list();
        for s in [
            "nrsd.settings/1",
            "nrsd.work_index/1",
            "nrsd.last_verify/1",
            "nrsd.clock/1",
        ] {
            assert!(list.contains(&s), "{s}");
            assert!(Schema::schema_json(s).unwrap().contains("$id"));
        }
        let s = Schema::new();
        s.validate("nrsd.settings/1", &settings_v1()).unwrap();
        assert!(err_is(
            &s.validate("nrsd.settings/1", &json!({"schema":"nrsd.settings/1"}))
                .unwrap_err(),
            2
        ));
        assert_eq!(
            Schema::version_of(&settings_v1()),
            Some(("nrsd.settings".to_string(), 1))
        );
    }

    #[test]
    fn migrate_all_rewrites_json_and_backs_up() {
        let root = tempdir();
        let paths = paths_in(&root);
        let file = paths.data_dir().join("settings.json");
        let original = serde_json::to_vec_pretty(&settings_v1()).unwrap();
        std::fs::write(&file, &original).unwrap();
        let chain_file = paths.data_dir().join("works/2026/B1.jsonl");
        std::fs::create_dir_all(chain_file.parent().unwrap()).unwrap();
        std::fs::write(&chain_file, "{\"body\":{\"schema\":\"nrsd.settings/1\"}}\n").unwrap();
        let s = Schema::new();
        s.register_extra(
            "nrsd.settings/2",
            &json!({"type":"object","required":["schema","entries","v2"]}),
        );
        s.register_migration(
            "nrsd.settings",
            1,
            2,
            Box::new(|mut v| {
                v["schema"] = json!("nrsd.settings/2");
                v["v2"] = json!(true);
                Ok(v)
            }),
        );
        let rep = s.migrate_all(&paths, "1.0.0").unwrap();
        assert_eq!(rep.files, 1);
        assert_eq!(rep.migrated, vec![("nrsd.settings".to_string(), 1, 2)]);
        let after: Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(after["schema"], json!("nrsd.settings/2"));
        // 前に動いた版の記録が無いので写しは `unknown/`。済みの印と、移行を終えた版（段1設計 19）
        let dir = Schema::migration_backup(&paths).join("unknown");
        assert_eq!(rep.backup_dir.as_deref(), Some(dir.as_path()));
        assert_eq!(std::fs::read(dir.join("settings.json")).unwrap(), original);
        assert!(dir.join("done").is_file());
        assert_eq!(
            std::fs::read_to_string(paths.state_dir().join("last-version")).unwrap(),
            "1.0.0"
        );
        assert_eq!(
            std::fs::read_to_string(&chain_file).unwrap(),
            "{\"body\":{\"schema\":\"nrsd.settings/1\"}}\n"
        );
    }

    /// 自分より新しい版は書き換えない（STO-005）。
    #[test]
    fn newer_version_is_reported_not_rewritten() {
        let root = tempdir();
        let paths = paths_in(&root);
        let file = paths.data_dir().join("settings.json");
        std::fs::write(&file, b"{\"schema\":\"nrsd.settings/9\",\"entries\":{}}").unwrap();
        let rep = Schema::new().migrate_all(&paths, "1.0.0").unwrap();
        assert_eq!(rep.newer, vec![file.clone()]);
        assert_eq!(
            std::fs::read(&file).unwrap(),
            b"{\"schema\":\"nrsd.settings/9\",\"entries\":{}}"
        );
    }

    /// 移行の前の空きの確かめ（STO-006）。移す物がある時だけ測り、足りなければ何も写さずに読み取り専用。
    #[test]
    fn migration_needs_twice_the_space() {
        let root = tempdir();
        let paths = paths_in(&root);
        std::fs::write(
            paths.data_dir().join("settings.json"),
            serde_json::to_vec(&settings_v1()).unwrap(),
        )
        .unwrap();
        let s = Schema::new();
        s.register_extra("nrsd.settings/2", &json!({"type":"object"}));
        s.register_migration(
            "nrsd.settings",
            1,
            2,
            Box::new(|mut v| {
                v["schema"] = json!("nrsd.settings/2");
                Ok(v)
            }),
        );
        assert!(err_is(
            &s.migrate_all_with(&paths, "1.0.0", 10).unwrap_err(),
            6
        ));
        assert!(!s.writable());
        assert_eq!(
            std::fs::read_dir(Schema::migration_backup(&paths))
                .unwrap()
                .count(),
            0
        );
    }

    /// ③の検証に通らなければ写しに戻す（STO-013）。
    #[test]
    fn failed_migration_rolls_back() {
        let root = tempdir();
        let paths = paths_in(&root);
        let file = paths.data_dir().join("settings.json");
        let original = serde_json::to_vec(&settings_v1()).unwrap();
        std::fs::write(&file, &original).unwrap();
        let s = Schema::new();
        s.register_migration(
            "nrsd.settings",
            1,
            2,
            Box::new(|v| Ok(json!({"schema":"nrsd.settings/2","broken":v}))),
        );
        assert!(err_is(&s.migrate_all(&paths, "1.0.0").unwrap_err(), 13));
        assert_eq!(std::fs::read(&file).unwrap(), original);
        // その回の写しは戻した後に消え、以後は読み取り専用（第9章 4.4）
        assert!(!Schema::migration_backup(&paths).join("unknown").exists());
        assert!(!s.writable());
    }

    /// 失敗した移行の戻しは、その回に写した物だけを戻す（成功した前回の写しは第9章 4.4 の④で30日残るが、
    /// 戻しの対象ではない）。2026-12-09 の段1設計の敵対的監査 S7 の再現。
    #[test]
    fn rollback_restores_only_this_run() {
        let root = tempdir();
        let paths = paths_in(&root);
        let settings = paths.data_dir().join("settings.json");
        std::fs::write(&settings, serde_json::to_vec(&settings_v1()).unwrap()).unwrap();
        let s = Schema::new();
        s.register_extra(
            "nrsd.settings/2",
            &json!({"type":"object","required":["schema","entries"]}),
        );
        s.register_migration(
            "nrsd.settings",
            1,
            2,
            Box::new(|mut v| {
                v["schema"] = json!("nrsd.settings/2");
                Ok(v)
            }),
        );
        s.migrate_all(&paths, "1.0.0").unwrap();
        let migrated = std::fs::read(&settings).unwrap();
        // 次の更新：別の記録の移行が③で落ちる
        let index = paths.data_dir().join("works/index.json");
        std::fs::create_dir_all(index.parent().unwrap()).unwrap();
        std::fs::write(
            &index,
            br#"{"schema":"nrsd.work_index/1","by_work_id":{},"streams":{}}"#,
        )
        .unwrap();
        s.register_migration(
            "nrsd.work_index",
            1,
            2,
            Box::new(|v| Ok(json!({"schema":"nrsd.work_index/2","broken":v}))),
        );
        assert!(err_is(&s.migrate_all(&paths, "1.1.0").unwrap_err(), 13));
        assert_eq!(std::fs::read(&settings).unwrap(), migrated);
    }

    /// 設定の版1→2の試験の移行（`v2` の欄を足す）と、版2の形。
    fn settings_1_to_2(s: &Schema) {
        s.register_extra(
            "nrsd.settings/2",
            &json!({"type":"object","required":["schema","entries","v2"]}),
        );
        s.register_migration(
            "nrsd.settings",
            1,
            2,
            Box::new(|mut v| {
                v["schema"] = json!("nrsd.settings/2");
                v["v2"] = json!(true);
                Ok(v)
            }),
        );
    }

    /// 読み口（段1設計 17・25）：無い、正しい、新しい版、読めない物の退け、名の違い、古い版を記憶の上で上げる。
    #[test]
    fn read_record_cases() {
        let root = tempdir();
        let paths = paths_in(&root);
        let p = paths.data_dir().join("settings.json");
        let s = Schema::new();
        assert_eq!(s.read_record(&p, "nrsd.settings").unwrap(), None);
        std::fs::write(&p, serde_json::to_vec(&settings_v1()).unwrap()).unwrap();
        let r = s.read_record(&p, "nrsd.settings").unwrap().unwrap();
        assert_eq!((r.from, r.newer), (1, false));
        // 新しい版：確かめずに印
        std::fs::write(&p, br#"{"schema":"nrsd.settings/9","x":1}"#).unwrap();
        let r = s.read_record(&p, "nrsd.settings").unwrap().unwrap();
        assert_eq!((r.from, r.newer), (9, true));
        // JSON でない：`.bad` に退けて STO-002
        std::fs::write(&p, b"{broken").unwrap();
        assert!(err_is(&s.read_record(&p, "nrsd.settings").unwrap_err(), 2));
        assert_eq!(
            std::fs::read(paths.data_dir().join("settings.json.bad")).unwrap(),
            b"{broken"
        );
        assert!(!p.exists());
        // 名が違う：退ける
        std::fs::write(
            &p,
            br#"{"schema":"nrsd.work_index/1","by_work_id":{},"streams":{}}"#,
        )
        .unwrap();
        assert!(err_is(&s.read_record(&p, "nrsd.settings").unwrap_err(), 2));
        assert!(paths.data_dir().join("settings.json.bad.2").exists());
        // 古い版：記憶の上だけ上げる（ファイルはそのまま）
        settings_1_to_2(&s);
        let v1 = serde_json::to_vec(&settings_v1()).unwrap();
        std::fs::write(&p, &v1).unwrap();
        let r = s.read_record(&p, "nrsd.settings").unwrap().unwrap();
        assert_eq!((r.from, r.newer), (1, false));
        assert_eq!(r.value["schema"], json!("nrsd.settings/2"));
        assert_eq!(std::fs::read(&p).unwrap(), v1);
    }

    /// 書き口（段1設計 17・25）：最新の版だけ、`schema` の食い違い、形、新しい版の上、読めない物は退けてから。
    #[test]
    fn write_record_cases() {
        let root = tempdir();
        let paths = paths_in(&root);
        let p = paths.data_dir().join("settings.json");
        let s = Schema::new();
        let v1 = settings_v1();
        assert!(err_is(
            &s.write_record(&p, "nrsd.settings/1", &json!({"schema":"nrsd.settings/1"}))
                .unwrap_err(),
            2
        ));
        assert!(err_is(
            &s.write_record(&p, "nrsd.work_index/1", &v1).unwrap_err(),
            2
        ));
        // 新しい版の上には書かない
        let newer = br#"{"schema":"nrsd.settings/9","entries":{}}"#;
        std::fs::write(&p, newer).unwrap();
        assert!(err_is(
            &s.write_record(&p, "nrsd.settings/1", &v1).unwrap_err(),
            5
        ));
        assert_eq!(std::fs::read(&p).unwrap(), newer);
        // 読めない物は退けてから書く
        std::fs::write(&p, b"{broken").unwrap();
        s.write_record(&p, "nrsd.settings/1", &v1).unwrap();
        assert_eq!(
            std::fs::read(paths.data_dir().join("settings.json.bad")).unwrap(),
            b"{broken"
        );
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(&p).unwrap()).unwrap(),
            v1
        );
        // 古い版は書かない（版2を登録した後の版1）
        settings_1_to_2(&s);
        assert!(err_is(
            &s.write_record(&p, "nrsd.settings/1", &v1).unwrap_err(),
            2
        ));
    }

    /// 登録の漏れ（段1設計 28）：埋め込んだ時計の版1→2は、core-common の関数を登録するまで漏れ。
    #[test]
    fn missing_migrations_until_clock_is_registered() {
        let s = Schema::new();
        assert!(s
            .missing_migrations()
            .contains(&("nrsd.clock".to_string(), 1)));
        s.register_migration(
            "nrsd.clock",
            1,
            2,
            Box::new(core_common::clock::migrate_clock_1_to_2),
        );
        assert_eq!(s.missing_migrations(), Vec::<(String, u32)>::new());
    }

    /// `state/` も移す（段1設計 18）：版1の時計を core-common の関数で版2へ。結果は埋め込んだ版2の形に通る。
    #[test]
    fn migrate_all_moves_state_clock_v1() {
        let root = tempdir();
        let paths = paths_in(&root);
        std::fs::create_dir_all(paths.state_dir()).unwrap();
        let clock = paths.state_dir().join("clock.json");
        let v1 = br#"{"schema":"nrsd.clock/1","samples":[{"requested_at":"2026-01-01T00:00:00Z","gen_time":"2026-01-01T00:00:05Z","tsa":"a"}]}"#;
        std::fs::write(&clock, v1).unwrap();
        let s = Schema::new();
        s.register_migration(
            "nrsd.clock",
            1,
            2,
            Box::new(core_common::clock::migrate_clock_1_to_2),
        );
        let rep = s.migrate_all(&paths, "1.0.0").unwrap();
        assert_eq!(rep.migrated, vec![("nrsd.clock".to_string(), 1, 2)]);
        let after: Value = serde_json::from_slice(&std::fs::read(&clock).unwrap()).unwrap();
        assert_eq!(after, json!({"schema":"nrsd.clock/2","rounds":[]}));
        assert_eq!(
            std::fs::read(rep.backup_dir.unwrap().join("state/clock.json")).unwrap(),
            v1
        );
    }

    /// 登録の漏れは何も写さずに止め、以後は読み取り専用（段1設計 18・19）。書き口も連鎖の追記も断る。
    #[test]
    fn missing_registration_stops_and_turns_read_only() {
        let root = tempdir();
        let paths = paths_in(&root);
        std::fs::create_dir_all(paths.state_dir()).unwrap();
        let clock = paths.state_dir().join("clock.json");
        std::fs::write(&clock, br#"{"schema":"nrsd.clock/1","samples":[]}"#).unwrap();
        let s = test_schema();
        assert!(err_is(&s.migrate_all(&paths, "1.0.0").unwrap_err(), 13));
        assert_eq!(
            std::fs::read(&clock).unwrap(),
            br#"{"schema":"nrsd.clock/1","samples":[]}"#
        );
        assert_eq!(
            std::fs::read_dir(Schema::migration_backup(&paths))
                .unwrap()
                .count(),
            0
        );
        assert!(!s.writable());
        assert!(err_is(
            &s.write_record(
                &paths.data_dir().join("settings.json"),
                "nrsd.settings/1",
                &settings_v1()
            )
            .unwrap_err(),
            13
        ));
        let c = chain_for(&root, Arc::new(TestSigner::new(1)), s.clone());
        assert!(err_is(
            &c.append("cases/C1/status/A", body(1)).unwrap_err(),
            13
        ));
        // 読めない物も、読み取り専用の間は退けない
        std::fs::write(paths.data_dir().join("settings.json"), b"{broken").unwrap();
        assert!(s
            .read_record(&paths.data_dir().join("settings.json"), "nrsd.settings")
            .is_err());
        assert!(paths.data_dir().join("settings.json").exists());
    }

    /// 途中で落ちた移行（済みの印の無い写し）は、次の移行の初めに元へ戻してから移し直す（段1設計 19）。
    #[test]
    fn interrupted_run_is_restored_then_redone() {
        let root = tempdir();
        let paths = paths_in(&root);
        let p = paths.data_dir().join("settings.json");
        let v1 = serde_json::to_vec(&settings_v1()).unwrap();
        // 写しを取って半分移した所で止まった形
        let crashed = Schema::migration_backup(&paths).join("0.9.0");
        std::fs::create_dir_all(&crashed).unwrap();
        std::fs::write(crashed.join("settings.json"), &v1).unwrap();
        std::fs::write(&p, br#"{"schema":"nrsd.settings/2","half":true}"#).unwrap();
        std::fs::create_dir_all(paths.state_dir()).unwrap();
        std::fs::write(paths.state_dir().join("last-version"), "0.9.0").unwrap();
        let s = Schema::new();
        settings_1_to_2(&s);
        let rep = s.migrate_all(&paths, "1.0.0").unwrap();
        assert_eq!(rep.restored, 1);
        let after: Value = serde_json::from_slice(&std::fs::read(&p).unwrap()).unwrap();
        assert_eq!(after["v2"], json!(true));
        assert!(after.get("half").is_none());
        // 新しい写しは前の版の名前で、済みの印つき
        let dir = rep.backup_dir.unwrap();
        assert_eq!(dir, Schema::migration_backup(&paths).join("0.9.0"));
        assert!(dir.join("done").is_file());
        assert_eq!(std::fs::read(dir.join("settings.json")).unwrap(), v1);
    }

    /// 古い版の形に合わない記録は移さずに退けて続ける（段1設計 30）。
    #[test]
    fn broken_old_record_is_set_aside() {
        let root = tempdir();
        let paths = paths_in(&root);
        let p = paths.data_dir().join("settings.json");
        std::fs::write(&p, br#"{"schema":"nrsd.settings/1"}"#).unwrap();
        let s = Schema::new();
        settings_1_to_2(&s);
        let rep = s.migrate_all(&paths, "1.0.0").unwrap();
        assert_eq!(
            rep.set_aside,
            vec![paths.data_dir().join("settings.json.bad")]
        );
        assert!(!p.exists());
        assert!(s.writable());
    }

    /// 写しの名前は前に動いた版。同じ名前の済んだ写しがあれば `-2`（段1設計 19）。中に署名のある JSON は触らない（決め27）。
    #[test]
    fn backup_label_and_signed_json() {
        let root = tempdir();
        let paths = paths_in(&root);
        std::fs::create_dir_all(paths.state_dir()).unwrap();
        std::fs::write(paths.state_dir().join("last-version"), "1.0.0\n").unwrap();
        let done = Schema::migration_backup(&paths).join("1.0.0");
        std::fs::create_dir_all(&done).unwrap();
        std::fs::write(done.join("done"), b"").unwrap();
        std::fs::write(
            paths.data_dir().join("settings.json"),
            serde_json::to_vec(&settings_v1()).unwrap(),
        )
        .unwrap();
        let signed = paths.data_dir().join("signed.json");
        let signed_bytes = br#"{"schema":"nrsd.settings/1","entries":{},"signatures":[]}"#;
        std::fs::write(&signed, signed_bytes).unwrap();
        let s = Schema::new();
        settings_1_to_2(&s);
        let rep = s.migrate_all(&paths, "1.1.0").unwrap();
        assert_eq!(
            rep.backup_dir.unwrap(),
            Schema::migration_backup(&paths).join("1.0.0-2")
        );
        assert_eq!(rep.files, 1);
        assert_eq!(std::fs::read(&signed).unwrap(), signed_bytes);
        assert_eq!(
            std::fs::read_to_string(paths.state_dir().join("last-version")).unwrap(),
            "1.1.0"
        );
    }
}

pub mod settings {
    use super::*;
    use crate::settings::{SettingEntry, Settings};
    use std::collections::BTreeMap;

    #[test]
    fn defaults_cover_every_key_and_prefix_rule() {
        for k in crate::defaults::KEYS {
            assert!(crate::defaults::default_for(k).is_some(), "{k}");
            let parts = k.trim_start_matches("device.").split('.').count();
            assert_eq!(parts, 2, "{k}");
        }
        assert!(Settings::is_device_scoped("device.display.language"));
        assert!(!Settings::is_device_scoped("export.default_preset"));
    }

    /// 段1設計 決め63：設定の鍵の一覧（第10章 10 の全項目）に既定のテンプレート（既定は null＝最後に使った物）。
    /// 端末に依らない項目（第10章 10 の「保存」）。
    #[test]
    fn keys_cover_the_settings_table_items() {
        assert!(crate::defaults::KEYS.contains(&"export.default_template"));
        assert_eq!(
            crate::defaults::default_for("export.default_template"),
            Some(serde_json::Value::Null)
        );
        assert!(!Settings::is_device_scoped("export.default_template"));
        // 段1設計 決め64：読み手の無い鍵を一覧に置かない（告知の文例は参照情報から作り、利用者の値を持たない。第5章 6.1）
        assert!(!crate::defaults::KEYS.contains(&"rights.notice_text"));
        assert_eq!(crate::defaults::default_for("rights.notice_text"), None);
    }

    #[test]
    fn set_persists_and_validates_against_schema() {
        let root = tempdir();
        let paths = paths_in(&root);
        let s = Settings::open(
            paths.clone(),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        assert_eq!(s.get("export.default_preset"), Some(json!("x")));
        s.set("export.default_preset", json!("instagram")).unwrap();
        let v: Value = serde_json::from_str(
            &std::fs::read_to_string(paths.data_dir().join("settings.json")).unwrap(),
        )
        .unwrap();
        Schema::new().validate(crate::settings::SCHEMA, &v).unwrap();
        let again = Settings::open(
            paths,
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        assert_eq!(again.get("export.default_preset"), Some(json!("instagram")));
    }

    /// 端末の番号は書く時に口から取る。取れない間は書かずにその誤りを返し、読むのは通る（段1設計 決め56）。
    #[test]
    fn settings_refuse_write_while_device_unknown() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let root = tempdir();
        let paths = paths_in(&root);
        let known = Arc::new(AtomicBool::new(false));
        let dev = DeviceId::from_pubkey(&[3; 32]);
        let k = known.clone();
        let s = Settings::open_with(
            paths.clone(),
            Arc::new(move || {
                if k.load(Ordering::SeqCst) {
                    Ok(dev)
                } else {
                    Err(Event::new(Category::AUT, 4))
                }
            }),
            Arc::new(Schema::new()),
        );
        let e = s
            .set("export.default_preset", json!("instagram"))
            .unwrap_err();
        assert_eq!((e.category, e.number), (Category::AUT, 4));
        assert!(!paths.data_dir().join("settings.json").exists(), "書かない");
        assert_eq!(
            s.get("export.default_preset"),
            Some(json!("x")),
            "記憶も変えない"
        );
        known.store(true, Ordering::SeqCst);
        s.set("export.default_preset", json!("instagram")).unwrap();
        assert_eq!(s.all()["export.default_preset"].device, dev);
    }

    /// 自分より新しい版の記録は書き換えずに読むだけ（第1章 8.3）。2026-12-09 の段1設計の敵対的監査 S8 の再現。
    /// 書き口が STO-005 で断り、記憶の値も変えない（段2設計）。
    #[test]
    fn newer_settings_file_is_not_overwritten() {
        let root = tempdir();
        let paths = paths_in(&root);
        let newer = r#"{"schema":"nrsd.settings/2","entries":{},"added_in_2":true}"#;
        std::fs::write(paths.data_dir().join("settings.json"), newer).unwrap();
        let s = Settings::open(
            paths.clone(),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        assert!(err_is(
            &s.set("export.default_preset", json!("instagram"))
                .unwrap_err(),
            5
        ));
        assert_eq!(s.get("export.default_preset"), Some(json!("x")));
        assert_eq!(
            std::fs::read_to_string(paths.data_dir().join("settings.json")).unwrap(),
            newer
        );
    }

    /// 読めなければ `settings.json.bad` に退けて既定で続ける（STO-010。第1章 8.3）。
    #[test]
    fn unreadable_file_falls_back_to_defaults() {
        let root = tempdir();
        let paths = paths_in(&root);
        std::fs::write(paths.data_dir().join("settings.json"), b"{not json").unwrap();
        let s = Settings::open(
            paths.clone(),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        assert_eq!(s.get("edit.undo_steps"), Some(json!(200)));
        assert!(s.all().is_empty());
        assert_eq!(
            std::fs::read(paths.data_dir().join("settings.json.bad")).unwrap(),
            b"{not json"
        );
        assert!(!paths.data_dir().join("settings.json").exists());
    }

    #[test]
    fn merge_remote_takes_newer_non_device_entries() {
        let root = tempdir();
        let s = Settings::open(
            paths_in(&root),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        s.set("export.default_preset", json!("x")).unwrap();
        s.set("device.display.theme", json!("dark")).unwrap();
        let remote_dev = DeviceId::from_pubkey(&[2; 32]);
        let later = time::OffsetDateTime::now_utc() + time::Duration::seconds(10);
        let earlier = time::OffsetDateTime::now_utc() - time::Duration::seconds(10);
        let mut remote = BTreeMap::new();
        remote.insert(
            "export.default_preset".to_string(),
            SettingEntry {
                value: json!("instagram"),
                updated_at: later,
                device: remote_dev,
            },
        );
        remote.insert(
            "device.display.theme".to_string(),
            SettingEntry {
                value: json!("light"),
                updated_at: later,
                device: remote_dev,
            },
        );
        remote.insert(
            "edit.undo_steps".to_string(),
            SettingEntry {
                value: json!(50),
                updated_at: earlier,
                device: remote_dev,
            },
        );
        remote.insert(
            "rights.default_scope".to_string(),
            SettingEntry {
                value: json!("P2"),
                updated_at: later,
                device: remote_dev,
            },
        );
        // 手元に無い鍵は古くても採る（無いより新しい）
        assert_eq!(s.merge_remote(remote).unwrap(), 3);
        assert_eq!(s.get("export.default_preset"), Some(json!("instagram")));
        assert_eq!(s.get("device.display.theme"), Some(json!("dark")));
        assert_eq!(s.get("rights.default_scope"), Some(json!("P2")));
        assert_eq!(s.get("edit.undo_steps"), Some(json!(50)));
        s.set("edit.undo_steps", json!(300)).unwrap();
        let mut remote = BTreeMap::new();
        remote.insert(
            "edit.undo_steps".to_string(),
            SettingEntry {
                value: json!(50),
                updated_at: earlier,
                device: remote_dev,
            },
        );
        assert_eq!(s.merge_remote(remote).unwrap(), 0);
        assert_eq!(s.get("edit.undo_steps"), Some(json!(300)));
    }

    /// 置き換え・新しい端末の取り込み（段1設計 決め50）：端末に依らない項目は相手の物（後から書いた手元の物も
    /// 捨てる）、相手に無い端末に依らない項目は消え、端末ごとの項目は手元の物が残る。
    #[test]
    fn settings_adopt_remote_replaces_independent_keeps_device() {
        let root = tempdir();
        let s = Settings::open(
            paths_in(&root),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        s.set("export.default_preset", json!("mine")).unwrap();
        s.set("rights.default_scope", json!("P1")).unwrap();
        s.set("device.display.theme", json!("dark")).unwrap();
        let remote_dev = DeviceId::from_pubkey(&[2; 32]);
        let earlier = time::OffsetDateTime::now_utc() - time::Duration::seconds(3600);
        let mut remote = BTreeMap::new();
        remote.insert(
            "export.default_preset".to_string(),
            SettingEntry {
                value: json!("theirs"),
                updated_at: earlier,
                device: remote_dev,
            },
        );
        remote.insert(
            "device.display.theme".to_string(),
            SettingEntry {
                value: json!("light"),
                updated_at: earlier,
                device: remote_dev,
            },
        );
        assert_eq!(s.adopt_remote(remote).unwrap(), 1);
        assert_eq!(s.get("export.default_preset"), Some(json!("theirs")));
        assert_eq!(s.get("device.display.theme"), Some(json!("dark")));
        assert!(!s.all().contains_key("rights.default_scope"));
        // 書いた物を読み直しても同じ
        let again = Settings::open(
            paths_in(&root),
            DeviceId::from_pubkey(&[1; 32]),
            Arc::new(Schema::new()),
        );
        assert_eq!(again.get("export.default_preset"), Some(json!("theirs")));
        assert!(!again.all().contains_key("rights.default_scope"));
    }
}

pub mod archive {
    use super::*;
    use crate::archive::{zip_read, zip_write, Entry, ZipLimits};

    fn limits() -> ZipLimits {
        ZipLimits {
            max_entries: 10,
            max_total_bytes: 1024,
        }
    }

    #[test]
    fn zip_write_read_round_trip() {
        let root = tempdir();
        let dest = root.join("a.zip");
        let entries = vec![
            Entry {
                path: "manifest.json".into(),
                bytes: b"{}".to_vec(),
            },
            Entry {
                path: "keys/root.p8".into(),
                bytes: vec![1, 2, 3],
            },
        ];
        zip_write(&dest, &entries, limits()).unwrap();
        assert!(!root.join("~$a.zip.tmp").exists());
        assert_eq!(zip_read(&dest, limits()).unwrap(), entries);
        let bad = vec![Entry {
            path: "../x".into(),
            bytes: vec![],
        }];
        assert!(err_is(
            &zip_write(&root.join("b.zip"), &bad, limits()).unwrap_err(),
            7
        ));
    }

    /// 段1設計 決め67（WACZ 1.1.1 の「Zip Compression」：既に圧縮したファイルを重ねて圧縮しない）：2つの書き手は、既に
    /// 圧縮した形の拡張子（大文字も）の項を STORE で、他を deflate で書き、中身は同じに読める。
    #[test]
    fn zip_stores_already_compressed_entries() {
        let root = tempdir();
        let entries = vec![
            Entry {
                path: "archive/x.warc.gz".into(),
                bytes: vec![0x1f, 0x8b, 8, 0, 1, 2, 3],
            },
            Entry {
                path: "screenshots/y.PNG".into(),
                bytes: vec![0x89, b'P', b'N', b'G', 4, 5],
            },
            Entry {
                path: "pages/z.txt".into(),
                bytes: b"aaaaaaaaaaaaaaaaaaaaaaaa".to_vec(),
            },
        ];
        let a = root.join("a.zip");
        zip_write(&a, &entries, limits()).unwrap();
        let src = root.join("src");
        let mut sources = Vec::new();
        for e in &entries {
            let p = src.join(&e.path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, &e.bytes).unwrap();
            sources.push((e.path.clone(), p));
        }
        let b = root.join("b.zip");
        crate::archive::zip_write_paths(&b, &sources, limits()).unwrap();
        for dest in [&a, &b] {
            assert_eq!(zip_read(dest, limits()).unwrap(), entries);
            let mut z = zip::ZipArchive::new(std::fs::File::open(dest).unwrap()).unwrap();
            let method = |z: &mut zip::ZipArchive<std::fs::File>, name: &str| {
                z.by_name(name).unwrap().compression()
            };
            assert_eq!(
                method(&mut z, "archive/x.warc.gz"),
                zip::CompressionMethod::Stored
            );
            assert_eq!(
                method(&mut z, "screenshots/y.PNG"),
                zip::CompressionMethod::Stored
            );
            assert_eq!(
                method(&mut z, "pages/z.txt"),
                zip::CompressionMethod::Deflated
            );
        }
    }

    fn raw_zip(root: &Path, names: &[(&str, usize)]) -> PathBuf {
        use std::io::Write;
        let p = root.join("raw.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
        for (n, len) in names {
            w.start_file(*n, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(&vec![0u8; *len]).unwrap();
        }
        w.finish().unwrap();
        p
    }

    /// `..` のパスで中止（STO-007）。
    #[test]
    fn zip_read_rejects_dotdot() {
        let root = tempdir();
        let p = raw_zip(&root, &[("../evil.txt", 1)]);
        assert!(err_is(&zip_read(&p, limits()).unwrap_err(), 7));
        let p = raw_zip(&root, &[("/abs.txt", 1)]);
        assert!(err_is(&zip_read(&p, limits()).unwrap_err(), 7));
    }

    /// 件数と合計の上限（STO-008）。
    #[test]
    fn zip_read_rejects_over_limit() {
        let root = tempdir();
        let p = raw_zip(&root, &[("a", 1), ("b", 1)]);
        assert!(err_is(
            &zip_read(
                &p,
                ZipLimits {
                    max_entries: 1,
                    max_total_bytes: 1024
                }
            )
            .unwrap_err(),
            8
        ));
        let p = raw_zip(&root, &[("big", 2000)]);
        assert!(err_is(&zip_read(&p, limits()).unwrap_err(), 8));
    }

    /// 流しの口（段1設計 決め49）：Seek できる読み手から順に渡し、フォルダーは渡さない。読み残しも読み切って
    /// 申告と照らす。中身を書き換えた項目は CRC の不一致で STO-007。名の確かめと上限は `zip_read` と同じ。
    #[test]
    fn zip_entries_limits_names_and_sizes() {
        use crate::archive::zip_entries;
        use std::io::{Cursor, Write};
        let mut buf = Vec::new();
        {
            let mut w = zip::ZipWriter::new(Cursor::new(&mut buf));
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            w.add_directory("d/", opts).unwrap();
            w.start_file("d/a.txt", opts).unwrap();
            w.write_all(b"hello").unwrap();
            w.start_file("b.txt", opts).unwrap();
            w.write_all(b"world!").unwrap();
            w.finish().unwrap();
        }
        let mut seen = Vec::new();
        let mut a = zip::ZipArchive::new(Cursor::new(buf.clone())).unwrap();
        zip_entries(&mut a, limits(), &mut |name, r| {
            // 1バイトだけ読んで残す（口が読み切る）
            let mut one = [0u8; 1];
            r.read_exact(&mut one).unwrap();
            seen.push((name.to_string(), one[0]));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            seen,
            vec![("d/a.txt".to_string(), b'h'), ("b.txt".to_string(), b'w')]
        );
        // 中身の1バイトを変える（圧縮なしなので "world!" の w を探す）
        let pos = buf.windows(6).position(|x| x == b"world!").unwrap();
        let mut bad = buf.clone();
        bad[pos] = b'W';
        let mut a = zip::ZipArchive::new(Cursor::new(bad)).unwrap();
        let e = zip_entries(&mut a, limits(), &mut |_, _| Ok(())).unwrap_err();
        assert!(err_is(&e, 7));
        // 合計の上限
        let mut a = zip::ZipArchive::new(Cursor::new(buf)).unwrap();
        let e = zip_entries(
            &mut a,
            ZipLimits {
                max_entries: 10,
                max_total_bytes: 8,
            },
            &mut |_, _| Ok(()),
        )
        .unwrap_err();
        assert!(err_is(&e, 8));
    }
}

/// B-028 の写しの口と `Chain::inspect`（段1設計 決め47・48）。
pub mod snapshot {
    use super::*;
    use crate::snapshot::{take, CHAIN_HEADS};

    fn stream_chain(root: &Path) -> Chain {
        chain_for(root, Arc::new(TestSigner::new(7)), test_schema())
    }

    /// 写しの後に行を足しても、写しの組（`.jsonl`・`.sig`）は揃ったままで、足した行を含まない。
    #[test]
    fn snapshot_keeps_a_stream_and_its_head_together() {
        let root = tempdir();
        let chain = stream_chain(&root);
        chain.append("works/w1/chain", body(1)).unwrap();
        chain.append("works/w1/chain", body(2)).unwrap();
        let into = chain.paths().state_dir().join("backup-snap").join("t1");
        let snap = take(&chain, &into, &|_, _| true, &|_| false).unwrap();
        chain.append("works/w1/chain", body(3)).unwrap();
        let rels: Vec<&str> = snap.files.iter().map(|f| f.rel.as_str()).collect();
        assert!(rels.contains(&"works/w1/chain.jsonl"));
        assert!(rels.contains(&"works/w1/chain.sig"));
        // 写しを置き場にした連鎖で確かめる
        let sp = Paths::new(&into, &root.join("snap-cache"), &root.join("snap-logs"));
        std::fs::create_dir_all(root.join("snap-state")).unwrap();
        let clock = Clock::open_for_test(&root.join("snap-state"));
        let sc = Chain::with_clock(
            sp,
            Arc::new(TestSigner::new(8)),
            test_schema(),
            ClockSource::Own(clock),
        );
        let r = sc.inspect("works/w1/chain").unwrap();
        assert!(r.quarantined.is_empty() && r.head_mismatch.is_empty() && r.broken.is_empty());
        assert_eq!(r.rows_checked, 2);
        assert_eq!(chain.read("works/w1/chain").unwrap().rows.len(), 3);
    }

    /// `want` が流れの `.jsonl` を外す組は写さない（`.sig` も。段1設計 SD11：流れは結ばずに写すので、控えの書き手が
    /// 使わない変わっていない流れまで写さない）。
    #[test]
    fn snapshot_skips_a_stream_pair_outside_want() {
        let root = tempdir();
        let chain = stream_chain(&root);
        chain.append("works/w1/chain", body(1)).unwrap();
        chain.append("works/w2/chain", body(1)).unwrap();
        let into = chain.paths().state_dir().join("backup-snap").join("t2");
        let snap = take(
            &chain,
            &into,
            &|rel, _| !rel.starts_with("works/w2/"),
            &|_| false,
        )
        .unwrap();
        let rels: Vec<&str> = snap.files.iter().map(|f| f.rel.as_str()).collect();
        assert!(rels.contains(&"works/w1/chain.jsonl") && rels.contains(&"works/w1/chain.sig"));
        assert!(!rels.iter().any(|r| r.starts_with("works/w2/")), "{rels:?}");
        assert!(!into.join("works/w2").exists());
    }

    /// 先端の一覧が最初、結んだ物は後の置き換えで変わらない、`want` の外は写さない、追記の記録は最後の改行まで。
    #[test]
    fn snapshot_links_or_copies_and_cuts_append_only_logs() {
        let root = tempdir();
        let chain = stream_chain(&root);
        let data = chain.paths().data_dir().to_path_buf();
        std::fs::write(data.join(CHAIN_HEADS), b"{\"heads\":1}").unwrap();
        std::fs::create_dir_all(data.join("sessions/s1")).unwrap();
        std::fs::write(data.join("sessions/s1/history.log"), b"a\nb\npart").unwrap();
        std::fs::create_dir_all(data.join("assets")).unwrap();
        std::fs::write(data.join("assets/x.png"), b"old").unwrap();
        std::fs::write(data.join("assets/skip.png"), b"skip").unwrap();
        let into = chain.paths().state_dir().join("backup-snap").join("t2");
        let snap = take(&chain, &into, &|rel, _| rel != "assets/skip.png", &|rel| {
            rel.ends_with("/history.log")
        })
        .unwrap();
        let rels: Vec<&str> = snap.files.iter().map(|f| f.rel.as_str()).collect();
        assert!(rels.contains(&CHAIN_HEADS));
        assert!(!rels.contains(&"assets/skip.png"));
        let log = snap
            .files
            .iter()
            .find(|f| f.rel == "sessions/s1/history.log")
            .unwrap();
        assert!(!log.linked);
        assert_eq!(std::fs::read(&log.path).unwrap(), b"a\nb\n");
        assert_eq!(log.size, 8);
        let x = snap.files.iter().find(|f| f.rel == "assets/x.png").unwrap();
        assert!(x.linked, "hard link on the same file system");
        core_common::atomic::replace_file(&data.join("assets/x.png"), b"new").unwrap();
        assert_eq!(std::fs::read(&x.path).unwrap(), b"old");
        // `state/` の下（写し自身を含む）は歩かない
        assert!(!rels.iter().any(|r| r.starts_with("state/")));
    }

    /// `inspect` は壊れた行を報告するが、隔離もファイルの書き換えもしない（`verify` は隔離する）。
    #[test]
    fn inspect_reports_without_moving() {
        let root = tempdir();
        let chain = stream_chain(&root);
        chain.append("cases/c1/status", body(1)).unwrap();
        let file = chain.paths().data_dir().join("cases/c1/status.jsonl");
        let mut bytes = std::fs::read(&file).unwrap();
        bytes.extend_from_slice(b"{\"not\":\"a row\"}\n");
        std::fs::write(&file, &bytes).unwrap();
        let r = chain.inspect("cases/c1/status").unwrap();
        assert!(!r.quarantined.is_empty() || !r.head_mismatch.is_empty());
        assert_eq!(std::fs::read(&file).unwrap(), bytes);
        assert!(!chain
            .paths()
            .data_dir()
            .join("cases/c1/status/quarantine")
            .exists());
    }
}

pub mod atomic {
    use super::*;
    use crate::atomic::{rename_final, sweep_temps};

    /// 置き換え先に既にあれば上書きしない（STO-011）。
    #[test]
    fn rename_final_does_not_overwrite() {
        let root = tempdir();
        let tmp = root.join("~$out.jpg.tmp");
        let fin = root.join("out.jpg");
        std::fs::write(&tmp, b"new").unwrap();
        std::fs::write(&fin, b"old").unwrap();
        assert!(err_is(&rename_final(&tmp, &fin).unwrap_err(), 11));
        assert_eq!(std::fs::read(&fin).unwrap(), b"old");
        std::fs::remove_file(&fin).unwrap();
        rename_final(&tmp, &fin).unwrap();
        assert_eq!(std::fs::read(&fin).unwrap(), b"new");
    }

    #[test]
    fn sweep_temps_removes_temp_names_except_excluded() {
        let root = tempdir();
        std::fs::create_dir_all(root.join("a/out")).unwrap();
        std::fs::write(root.join("a/~$x.json.tmp"), b"").unwrap();
        std::fs::write(root.join("a/x.json"), b"").unwrap();
        std::fs::write(root.join("a/out/~$y.jpg.tmp"), b"").unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(60);
        let removed = sweep_temps(&root, &[root.join("a/out")], later);
        assert_eq!(removed, vec![root.join("a/~$x.json.tmp")]);
        assert!(root.join("a/x.json").exists() && root.join("a/out/~$y.jpg.tmp").exists());
        core_common::atomic::replace_file(&root.join("a/x.json"), b"{}").unwrap();
        assert_eq!(std::fs::read(root.join("a/x.json")).unwrap(), b"{}");
    }

    /// 段1設計 決め65（第1章 8.4・7.8「起動の時に残った `~$*.tmp`」）：始まりより後に書かれた一時の名（この工程の書き手が
    /// 置き換える前の物）は消さない。始まりより前の物は消す。
    #[test]
    fn sweep_temps_keeps_temps_made_after_start() {
        let root = tempdir();
        std::fs::create_dir_all(&root).unwrap();
        let old = root.join("~$old.json.tmp");
        std::fs::write(&old, b"").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600))
            .unwrap();
        let started = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
        let young = root.join("~$young.json.tmp");
        std::fs::write(&young, b"").unwrap();
        let removed = sweep_temps(&root, &[], started);
        assert_eq!(removed, vec![old.clone()]);
        assert!(young.exists(), "始まりより後の一時の名は残す");
    }
}

pub mod session_lock {
    use super::*;
    use crate::session_lock::SessionLock;

    /// 2つ目は取れない（STO-009）。落とせば取れる。
    #[test]
    fn second_acquire_fails() {
        let root = tempdir();
        let dir = root.join("sessions/S1");
        let first = SessionLock::acquire(&dir).unwrap();
        assert!(err_is(&SessionLock::acquire(&dir).unwrap_err(), 9));
        drop(first);
        SessionLock::acquire(&dir).unwrap();
    }
}

pub mod misc {
    use super::*;
    use crate::run_marker::RunMarker;

    #[test]
    fn run_marker_round_trip() {
        let root = tempdir();
        let paths = paths_in(&root);
        let m = RunMarker::new(&paths);
        assert!(m.last_exit_was_clean());
        m.start().unwrap();
        assert!(!m.last_exit_was_clean());
        m.clean_exit().unwrap();
        assert!(m.last_exit_was_clean());
        m.clean_exit().unwrap();
    }

    #[test]
    fn layout_and_space() {
        let root = tempdir();
        let paths = paths_in(&root);
        for d in crate::paths::DATA_DIRS {
            assert!(paths.data_dir().join(d).is_dir(), "{d}");
        }
        assert!(paths.cache_dir().join("thumbs").is_dir() && paths.log_dir().is_dir());
        assert!(crate::space::free_space(&paths.data_dir().join("not/yet/there")).unwrap() > 0);
        // 第8章 6.1 の空き1GB（1024³）を下回った時だけ知らせる（段1設計 23）
        let gib = crate::space::LOW_SPACE;
        assert_eq!(crate::space::low_with(gib - 1), Some(gib - 1));
        assert_eq!(crate::space::low_with(gib), None);
    }
}

pub mod retention {
    use super::*;
    use crate::retention::{sweep_assets, sweep_with, Limits, Reason};
    use std::time::{Duration, SystemTime};

    fn old_file(p: &Path, days: u64) {
        std::fs::write(p, b"x").unwrap();
        let f = std::fs::File::options().write(true).open(p).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(days * 86400 + 60))
            .unwrap();
    }

    #[test]
    fn sweep_removes_only_what_the_spec_lists() {
        let root = tempdir();
        let paths = paths_in(&root);
        old_file(&paths.log_dir().join("app.log.1"), 91);
        std::fs::write(paths.log_dir().join("app.log"), b"x").unwrap();
        for i in 0..12 {
            let d = paths.data_dir().join("crashes").join(format!("c{i:02}"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("report.json"), b"{}").unwrap();
        }
        let thumbs = paths.cache_dir().join("thumbs/S1");
        std::fs::create_dir_all(&thumbs).unwrap();
        old_file(&thumbs.join("old.jpg"), 2);
        std::fs::write(thumbs.join("new.jpg"), b"xx").unwrap();
        // 移行の写し：済みの印から31日の物は消し、印の無い物（途中で止まった移行）は日数によらず残す（段1設計 19）
        let mb = paths.data_dir().join("migration-backup/1.0.0");
        std::fs::create_dir_all(&mb).unwrap();
        std::fs::write(mb.join("done"), b"").unwrap();
        old_file(&mb.join("done"), 31);
        let interrupted = paths.data_dir().join("migration-backup/1.1.0");
        std::fs::create_dir_all(&interrupted).unwrap();
        std::fs::write(interrupted.join("settings.json"), b"{}").unwrap();
        let f = std::fs::File::open(&interrupted).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(31 * 86400))
            .unwrap();
        std::fs::write(paths.data_dir().join("~$settings.json.tmp"), b"").unwrap();
        std::fs::create_dir_all(paths.data_dir().join("sessions/S1")).unwrap();
        std::fs::write(paths.data_dir().join("sessions/S1/~$session.json.tmp"), b"").unwrap();
        // 始まりを今より後にして、今ある一時の名を「残った」物として消す（段1設計 決め65 の前の言明のまま）
        let removed = sweep_with(
            &paths,
            Limits {
                thumb_cache_bytes: 2,
                ..Limits::default()
            },
            SystemTime::now() + Duration::from_secs(60),
        );
        let count = |r: Reason| removed.iter().filter(|x| x.reason == r).count();
        assert_eq!(count(Reason::LogAge), 1);
        assert!(paths.log_dir().join("app.log").exists());
        assert_eq!(count(Reason::CrashReport), 2);
        assert_eq!(count(Reason::ThumbCache), 1);
        assert!(thumbs.join("new.jpg").exists());
        assert_eq!(count(Reason::MigrationBackup), 1);
        assert!(!mb.exists() && interrupted.join("settings.json").exists());
        assert_eq!(count(Reason::TempFile), 1);
        assert!(paths
            .data_dir()
            .join("sessions/S1/~$session.json.tmp")
            .exists());
    }

    #[test]
    fn sweep_assets_removes_only_listed() {
        let root = tempdir();
        let paths = paths_in(&root);
        let h = [0xabu8; 32];
        let name: String = h.iter().map(|b| format!("{b:02x}")).collect();
        std::fs::write(paths.data_dir().join("assets").join(&name), b"font").unwrap();
        std::fs::write(paths.data_dir().join("assets").join("other"), b"font").unwrap();
        let removed = sweep_assets(&paths, &[h]);
        assert_eq!(removed.len(), 1);
        assert!(paths.data_dir().join("assets/other").exists());
    }
}

pub mod work_index {
    use super::*;
    use crate::work_index::{IndexEntry, Location, SummaryRow, WorkFold, WorkIndex};
    use core_common::ids::WorkId;

    const B1: &str = "works/2026/B1";

    fn work_body(id: &WorkId, orig: &str, out: &str, text: &str) -> Value {
        json!({"schema": TEST_SCHEMA, "n": 1, "id": id.display_compact(), "original": {"sha256": orig}, "output": {"sha256": out}, "rights": {"text_file_hashes": [["common.ja.md", text]]}})
    }

    fn h(n: u8) -> String {
        [n; 32].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn read_json(p: &Path) -> Value {
        serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
    }

    /// 試験の畳み方（段1設計 決め59・SI6）。作品の行の形は試験の本文（`id` は文字）。要約は識別番号と `n`、
    /// `touch` の行が当たった数。
    struct TestFold(&'static str);
    impl WorkFold for TestFold {
        fn id(&self) -> &str {
            self.0
        }
        fn entry(&self, body: &Value, file: &str, line: u64) -> Option<IndexEntry> {
            let id = WorkId::parse(body.get("id")?.as_str()?).ok()?;
            Some(IndexEntry {
                work_id: id,
                location: Location {
                    file: file.to_string(),
                    line,
                },
            })
        }
        fn apply(&self, rows: &mut Vec<SummaryRow>, seq: u64, device: &DeviceId, body: &Value) {
            if let Some(id) = body.get("id").and_then(|v| v.as_str()) {
                let n = body.get("n").cloned().unwrap_or(Value::Null);
                let n = if self.0 == "test/2" {
                    json!(n.as_i64().unwrap_or(0) * 2)
                } else {
                    n
                };
                // 行を書いた端末（決め62）
                rows.push(SummaryRow {
                    seq,
                    value: json!({"id": id, "n": n, "touched": 0, "device": device.display()}),
                });
            } else if let Some(id) = body.get("touch").and_then(|v| v.as_str()) {
                for r in rows.iter_mut().filter(|r| r.value["id"] == id) {
                    let t = r.value["touched"].as_i64().unwrap_or(0);
                    r.value["touched"] = json!(t + 1);
                }
            }
        }
    }

    fn test_fold() -> Arc<dyn WorkFold> {
        Arc::new(TestFold("test/1"))
    }

    /// 連鎖と、その連鎖で開いた索引。
    fn opened(root: &Path) -> (Arc<Chain>, WorkIndex) {
        let c = Arc::new(chain_for(root, Arc::new(TestSigner::new(1)), test_schema()));
        let idx = WorkIndex::open_with(c.clone(), test_fold());
        (c, idx)
    }

    /// 要約は畳み方で当て、`summaries` は流れと seq の順。`apply` は索引の行も入れる。`flush` の後に同じ畳み方で開き
    /// 直すと写しの要約を使う（段1設計 決め59、段2設計 項7 (a)）。
    #[test]
    fn index_summaries_fold_apply_and_flush() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::from_bits(11);
        let b = WorkId::from_bits(12);
        for (id, n) in [(a, 1u8), (b, 2u8)] {
            let body = work_body(&id, &h(n), &h(100 + n), &h(99));
            let row = c.append("works/2026/S1", body.clone()).unwrap();
            idx.apply("works/2026/S1", row.seq, &row.device, &row.body)
                .unwrap();
        }
        let touch = json!({"schema": TEST_SCHEMA, "n": 3, "touch": a.display_compact()});
        let row = c.append("works/2026/S1", touch).unwrap();
        idx.apply("works/2026/S1", row.seq, &row.device, &row.body)
            .unwrap();
        let got: Vec<(u64, i64)> = idx
            .summaries()
            .unwrap()
            .iter()
            .map(|(l, v)| (l.line, v["touched"].as_i64().unwrap()))
            .collect();
        assert_eq!(got, vec![(1, 1), (2, 0)]);
        assert_eq!(
            idx.lookup(b).unwrap().unwrap().line,
            2,
            "索引の行も畳み方で入る"
        );
        idx.flush().unwrap();
        let file = read_json(&c.paths().data_dir().join("works/index.json"));
        assert_eq!(file["summary_fold"], "test/1");
        assert_eq!(
            file["summaries"]["works/2026/S1"].as_array().unwrap().len(),
            2
        );
        let again = WorkIndex::open_with(c.clone(), test_fold());
        assert_eq!(again.summaries().unwrap(), idx.summaries().unwrap());
    }

    /// 決め62：畳み方は行を書いた端末を受ける（記憶への当てと、写しの無い畳み直しの両方）。
    #[test]
    fn fold_gets_row_device() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::from_bits(41);
        let s = "works/2026/S7";
        let row = c.append(s, work_body(&a, &h(1), &h(101), &h(99))).unwrap();
        idx.apply(s, row.seq, &row.device, &row.body).unwrap();
        let me = c.signer().device_id().display();
        let dev = |i: &WorkIndex| -> String {
            i.summaries().unwrap()[0].1["device"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(dev(&idx), me);
        idx.flush().unwrap();
        std::fs::remove_file(c.paths().data_dir().join("works/index.json")).unwrap();
        assert_eq!(dev(&WorkIndex::open_with(c.clone(), test_fold())), me);
    }

    /// 決め61：一括の流れの作品に、別の端末の追記の流れ（`<一括>/<端末>`）の行を当てる。写しを書いて開き直しても、
    /// 写しが無く連鎖から畳んでも同じ。
    #[test]
    fn follow_up_stream_applies_to_batch() {
        let root = tempdir();
        // 同じ人の別の端末（同じ個人のルート。別の人の行は読む側が使わない：STO-017）
        let s1 = TestSigner::new(1);
        let s2 = s1.sibling(2);
        let c = Arc::new(chain_for(&root, Arc::new(s1), test_schema()));
        let idx = WorkIndex::open_with(c.clone(), test_fold());
        let other = chain_for(&root, Arc::new(s2), test_schema());
        let a = WorkId::from_bits(31);
        let s = "works/2026/S9";
        let row = c.append(s, work_body(&a, &h(1), &h(101), &h(99))).unwrap();
        idx.apply(s, row.seq, &row.device, &row.body).unwrap();
        let follow = format!("{s}/{}", other.signer().device_id().display());
        let touch = json!({"schema": TEST_SCHEMA, "n": 3, "touch": a.display_compact()});
        let row = other.append(&follow, touch).unwrap();
        idx.apply(&follow, row.seq, &row.device, &row.body).unwrap();
        let touched = |i: &WorkIndex| -> Vec<i64> {
            i.summaries()
                .unwrap()
                .iter()
                .map(|(_, v)| v["touched"].as_i64().unwrap())
                .collect()
        };
        assert_eq!(
            touched(&idx),
            vec![1],
            "追記の流れの行が一括の流れの作品に当たる"
        );
        idx.flush().unwrap();
        assert_eq!(
            touched(&WorkIndex::open_with(c.clone(), test_fold())),
            vec![1]
        );
        std::fs::remove_file(c.paths().data_dir().join("works/index.json")).unwrap();
        assert_eq!(
            touched(&WorkIndex::open_with(c.clone(), test_fold())),
            vec![1],
            "写しが無くても連鎖から同じに畳む"
        );
    }

    /// 写しの畳み方の名が開く口と違えば、全部の流れを畳み直す（決め59 (b)、項7 (b)）。
    #[test]
    fn index_refolds_when_the_fold_changes() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::from_bits(21);
        let row = c
            .append("works/2026/S2", work_body(&a, &h(1), &h(101), &h(99)))
            .unwrap();
        idx.apply("works/2026/S2", row.seq, &row.device, &row.body)
            .unwrap();
        idx.flush().unwrap();
        let other = WorkIndex::open_with(c.clone(), Arc::new(TestFold("test/2")));
        let v = other.summaries().unwrap();
        assert_eq!(v.len(), 1);
        assert_eq!(v[0].1["n"], 2, "新しい畳み方で畳み直した");
        assert!(other.lookup(a).unwrap().is_some());
    }

    /// 写しの要約が連鎖から畳んだ物と違えば、照合が見つけて直す（決め59 (f)、項7 (c)）。
    #[test]
    fn index_verify_rebuilds_differing_summaries() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::from_bits(31);
        let row = c
            .append("works/2026/S3", work_body(&a, &h(1), &h(101), &h(99)))
            .unwrap();
        idx.apply("works/2026/S3", row.seq, &row.device, &row.body)
            .unwrap();
        idx.flush().unwrap();
        let path = c.paths().data_dir().join("works/index.json");
        let mut file = read_json(&path);
        file["summaries"]["works/2026/S3"][0]["value"]["n"] = json!(77);
        std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();
        let again = WorkIndex::open_with(c.clone(), test_fold());
        assert_eq!(again.summaries().unwrap()[0].1["n"], 77, "写しを読む");
        let rep = again.verify().unwrap();
        assert_eq!(rep.summaries_differ, vec!["works/2026/S3".to_string()]);
        assert!(rep.rebuilt);
        assert_eq!(again.summaries().unwrap()[0].1["n"], 1);
    }

    /// 書き出しと同じ順（連鎖に足してから `add`。行の番号は `seq`）。出力のハッシュは `h(100 + n)`。
    fn append_and_add(c: &Chain, idx: &WorkIndex, stream: &str, id: WorkId, n: u8) -> u64 {
        let row = c
            .append(stream, work_body(&id, &h(n), &h(100 + n), &h(99)))
            .unwrap();
        idx.add(IndexEntry {
            work_id: id,
            location: Location {
                file: stream.into(),
                line: row.seq,
            },
        })
        .unwrap();
        row.seq
    }

    #[test]
    fn add_lookup_and_rebuild_agree() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let ids: Vec<WorkId> = (0..3).map(|_| WorkId::random()).collect();
        for (i, id) in ids.iter().enumerate() {
            append_and_add(&c, &idx, B1, *id, i as u8);
        }
        // 最初の `add` の読み込みが畳み込んだ1行目だけが写しにある。後の `add` は写しを書かない（決め44）
        let file = c.paths().data_dir().join("works/index.json");
        assert_eq!(read_json(&file)["by_work_id"].as_object().unwrap().len(), 1);
        idx.flush().unwrap();
        let before = read_json(&file);
        Schema::new()
            .validate(crate::work_index::SCHEMA, &before)
            .unwrap();
        let len = std::fs::metadata(c.paths().data_dir().join(format!("{B1}.jsonl")))
            .unwrap()
            .len();
        assert_eq!(before["streams"][B1], json!(len));
        assert_eq!(idx.lookup(ids[1]).unwrap().unwrap().line, 2);
        assert_eq!(idx.lookup(ids[2]).unwrap().unwrap().line, 3);
        assert_eq!(idx.rebuild().unwrap(), 3);
        assert_eq!(before, read_json(&file));
    }

    /// 第8章 4（2026-10-11）：索引と連鎖が一致していれば作り直さない。
    #[test]
    fn index_verify_agrees_when_consistent() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        append_and_add(&c, &idx, B1, WorkId::random(), 1);
        // 照合：索引と連鎖が一致していれば作り直さない
        let rep = idx.verify().unwrap();
        assert_eq!(
            (rep.checked, rep.missing.len(), rep.stale.len(), rep.rebuilt),
            (1, 0, 0, false)
        );
    }

    /// 第8章 4（2026-10-11）：索引の行が連鎖を指さない・連鎖にあって索引に無い → 作り直す。
    #[test]
    fn index_mismatch_triggers_rebuild() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        let b = WorkId::random();
        c.append(B1, work_body(&a, &h(1), &h(11), &h(99))).unwrap();
        // 索引には a だけ、しかも行の番号が違う（stale: b、missing: a）。b は `add` を通らずに足された行
        idx.add(IndexEntry {
            work_id: a,
            location: Location {
                file: B1.into(),
                line: 2,
            },
        })
        .unwrap();
        c.append(B1, work_body(&b, &h(2), &h(12), &h(99))).unwrap();
        let rep = idx.verify().unwrap();
        assert_eq!(rep.checked, 1);
        assert_eq!(rep.missing.len(), 1);
        assert_eq!(rep.stale, vec![b.display_compact()]);
        assert!(rep.rebuilt);
        assert_eq!(idx.lookup(a).unwrap().unwrap().line, 1);
        assert_eq!(idx.lookup(b).unwrap().unwrap().line, 2);
        // 起動の全件の検証からも同じ結果が返る
        let srep = crate::startup::verify_all_on_startup(c.paths(), &c, &idx).unwrap();
        assert!(!srep.index.unwrap().rebuilt);
    }

    /// 段1設計 決め43（WI5）：索引の行の番号は連鎖の行の `seq`。途中の行を隔離して作り直しても、3行目は `seq` の3を指す
    /// （stream の中の位置の2でない。`add` は `seq` を入れるので、位置で作ると照合が合わない）。
    #[test]
    fn index_line_is_the_row_seq_after_quarantine() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let ids: Vec<WorkId> = (0..3).map(|_| WorkId::random()).collect();
        for (i, id) in ids.iter().enumerate() {
            let n = i as u8;
            c.append(B1, work_body(id, &h(n), &h(10 + n), &h(99)))
                .unwrap();
        }
        c.quarantine(B1, 2).unwrap();
        idx.rebuild().unwrap();
        assert!(idx.lookup(ids[1]).unwrap().is_none());
        assert_eq!(idx.lookup(ids[2]).unwrap().unwrap().line, 3);
    }

    /// core-sign の段1設計 決め40（CS19）：索引が2万件（第10章 3.4 の「作品1万件」の倍）の時の `add` 1回の時間。
    /// `add` は書き出しの写真ごとに1回、鎖で1つずつ流れる。判定の基準は段1設計 決め40（読み込みの後の1回が100ミリ秒以下）。
    #[test]
    fn add_time_with_twenty_thousand_entries() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let hash = |i: u64, k: u8| format!("{i:062x}{k:02x}");
        let texts: Vec<String> = (0..3u64).map(|t| hash(t, 0xee)).collect();
        let n = 20_000u64;
        let ids: Vec<String> = (1..=n)
            .map(|i| WorkId::from_bits(i).display_compact())
            .collect();
        let mut by_work_id = serde_json::Map::new();
        for (i, id) in ids.iter().enumerate() {
            let i = i as u64;
            by_work_id.insert(
                id.clone(),
                json!({"file": format!("works/2026/B{}", i / 500), "line": i % 500 + 1}),
            );
        }
        let file = c.paths().data_dir().join("works").join("index.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        // 2万件の写し。行が指す stream のファイルは無く `streams` にも無いので、畳み込みは触らない（決め36）
        let value =
            json!({"schema": crate::work_index::SCHEMA, "by_work_id": by_work_id, "streams": {}});
        c.schema()
            .write_record(&file, crate::work_index::SCHEMA, &value)
            .unwrap();
        // 読み込み（写しを読む。プロセスで1回）
        let started = std::time::Instant::now();
        assert!(idx.lookup(WorkId::from_bits(1)).unwrap().is_some());
        let load = started.elapsed();
        // 読み込みの後に本物の連鎖へ3行を足し、書き出しと同じく1行ずつ `add` を測る
        let stream = "works/2026/B40";
        let mut took = Vec::new();
        for k in 0..3u64 {
            let id = WorkId::from_bits(n + 1 + k);
            let texts_json: Vec<Value> = texts.iter().map(|t| json!(["t.md", t])).collect();
            let body = json!({"schema": TEST_SCHEMA, "n": 1, "id": id.display_compact(), "original": {"sha256": hash(n + k, 0)}, "output": {"sha256": hash(n + k, 1)}, "rights": {"text_file_hashes": texts_json}});
            let seq = c.append(stream, body).unwrap().seq;
            let started = std::time::Instant::now();
            idx.add(IndexEntry {
                work_id: id,
                location: Location {
                    file: stream.into(),
                    line: seq,
                },
            })
            .unwrap();
            took.push(started.elapsed());
        }
        took.sort();
        // 写しを書く（一括の終わりに1回）
        let started = std::time::Instant::now();
        idx.flush().unwrap();
        let flushed = started.elapsed();
        eprintln!("WorkIndex with {n} entries: load {load:?}, add {took:?}, flush {flushed:?}");
        assert!(
            took[1] <= std::time::Duration::from_millis(100),
            "add の中央 {:?}",
            took[1]
        );
        assert_eq!(
            idx.lookup(WorkId::from_bits(n + 1)).unwrap().unwrap().line,
            1
        );
        assert_eq!(
            read_json(&file)["by_work_id"].as_object().unwrap().len(),
            20_003
        );
    }

    /// 決め44：`flush` の前に止まっても、次に開いた時に大きさの変わった stream を連鎖から畳み込む。
    #[test]
    fn unflushed_adds_are_folded_on_next_open() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        let b = WorkId::random();
        append_and_add(&c, &idx, B1, a, 1);
        idx.flush().unwrap();
        append_and_add(&c, &idx, B1, b, 2);
        drop(idx);
        let again = WorkIndex::open_with(c.clone(), test_fold());
        assert_eq!(again.lookup(a).unwrap().unwrap().line, 1);
        assert_eq!(again.lookup(b).unwrap().unwrap().line, 2);
    }

    /// 決め36：大きさの記録が今と同じ stream は読み直さない（写しのまま）。行が足されて大きくなれば読み直す。
    #[test]
    fn flushed_streams_are_not_reread_until_they_grow() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        append_and_add(&c, &idx, B1, a, 1);
        idx.flush().unwrap();
        let file = c.paths().data_dir().join("works/index.json");
        let mut v = read_json(&file);
        v["by_work_id"][a.display_compact()]["line"] = json!(7);
        c.schema()
            .write_record(&file, crate::work_index::SCHEMA, &v)
            .unwrap();
        assert_eq!(
            WorkIndex::open_with(c.clone(), test_fold())
                .lookup(a)
                .unwrap()
                .unwrap()
                .line,
            7
        );
        c.append(B1, work_body(&WorkId::random(), &h(2), &h(102), &h(99)))
            .unwrap();
        assert_eq!(
            WorkIndex::open_with(c.clone(), test_fold())
                .lookup(a)
                .unwrap()
                .unwrap()
                .line,
            1
        );
    }

    /// 決め36・43：隔離で stream が縮めば、次に開いた時に読み直す（隔離した行は消え、残りは `seq` のまま）。
    #[test]
    fn quarantine_shrinks_and_refolds() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let ids: Vec<WorkId> = (0..3).map(|_| WorkId::random()).collect();
        for (i, id) in ids.iter().enumerate() {
            append_and_add(&c, &idx, B1, *id, i as u8);
        }
        idx.flush().unwrap();
        c.quarantine(B1, 2).unwrap();
        let again = WorkIndex::open_with(c.clone(), test_fold());
        assert!(again.lookup(ids[1]).unwrap().is_none());
        assert_eq!(again.lookup(ids[2]).unwrap().unwrap().line, 3);
    }

    /// 決め42：別の書き手（同期の取り込み・復元）が連鎖に足した行は、`invalidate` の後の畳み込みで記憶に入る。
    #[test]
    fn invalidate_refolds_rows_added_by_others() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        append_and_add(&c, &idx, B1, a, 1);
        let other = WorkId::random();
        c.append("works/2026/B2", work_body(&other, &h(3), &h(103), &h(99)))
            .unwrap();
        assert!(idx.lookup(other).unwrap().is_none());
        idx.invalidate();
        assert_eq!(idx.lookup(other).unwrap().unwrap().file, "works/2026/B2");
        assert_eq!(idx.lookup(a).unwrap().unwrap().line, 1);
    }

    /// 決め41：`streams` の無い古い写し（開発の機械に残る物）は読み口が形で退け（`.bad`）、連鎖から畳み込む。
    #[test]
    fn snapshot_without_streams_is_refolded() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        c.append(B1, work_body(&a, &h(1), &h(101), &h(99))).unwrap();
        let file = c.paths().data_dir().join("works/index.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            br#"{"schema":"nrsd.work_index/1","by_work_id":{},"by_sha256":{},"by_text_sha256":{}}"#,
        )
        .unwrap();
        assert_eq!(idx.lookup(a).unwrap().unwrap().line, 1);
        assert!(read_json(&file)["streams"].get(B1).is_some());
    }

    /// 決め60：外す前の形（原本と出力・文言のファイルの SHA-256 の引きを持つ写し）は読み口が形で退け、連鎖から畳み
    /// 直す。流れの大きさと畳み方の名は今の物と同じにし、識別番号の行だけを空にした写しで、信じれば引けないことを見る。
    #[test]
    fn old_copy_with_hash_maps_is_refolded() {
        let root = tempdir();
        let (c, idx) = opened(&root);
        let a = WorkId::random();
        c.append(B1, work_body(&a, &h(1), &h(101), &h(99))).unwrap();
        let data = c.paths().data_dir();
        let len = std::fs::metadata(data.join(format!("{B1}.jsonl")))
            .unwrap()
            .len();
        let mut streams = serde_json::Map::new();
        streams.insert(B1.to_string(), json!(len));
        let old = json!({
            "schema": crate::work_index::SCHEMA,
            "by_work_id": {},
            "by_sha256": {},
            "by_text_sha256": {},
            "streams": streams,
            "summaries": {},
            "summary_fold": "test/1",
        });
        let file = data.join("works/index.json");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
        assert_eq!(idx.lookup(a).unwrap().unwrap().line, 1);
    }
}

// ---------------------------------------------------------------------------
// B-034：更新の電子署名の形（minisign）

const KEY_ID: [u8; 8] = [1, 2, 3, 4, 5, 6, 7, 8];

#[test]
fn minisign_sign_verify_and_tamper() {
    use crate::minisign;
    use ed25519_dalek::{Signer as _, SigningKey};
    let key = SigningKey::from_bytes(&[7u8; 32]);
    let pk = minisign::public_key_of(&key, KEY_ID);
    let text = pk.to_tauri_string();
    let parsed = minisign::PublicKey::parse(&text).unwrap();
    assert_eq!(parsed, pk);
    let content = b"distributable bytes";
    let sig = minisign::sign(&key, KEY_ID, content, "timestamp:1 file:app.AppImage");
    let s = minisign::SignatureBox::parse(&sig).unwrap();
    assert!(s.prehashed);
    assert_eq!(s.trusted_comment, "timestamp:1 file:app.AppImage");
    minisign::verify(&pk, &s, content).unwrap();
    assert_eq!(
        minisign::verify(&pk, &s, b"tampered")
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    let other = minisign::public_key_of(&SigningKey::from_bytes(&[8u8; 32]), KEY_ID);
    assert_eq!(
        minisign::verify(&other, &s, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    let wrong_id = minisign::public_key_of(&key, [9; 8]);
    assert_eq!(
        minisign::verify(&wrong_id, &s, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    // trusted comment を書き換えると全体の署名が合わない
    let mut s2 = s.clone();
    s2.trusted_comment = "timestamp:2".into();
    assert_eq!(
        minisign::verify(&pk, &s2, content)
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
    // 生の本文の署名（Ed）も受ける
    let raw_sig = key.sign(content);
    let mut s3 = s.clone();
    s3.prehashed = false;
    s3.signature = raw_sig;
    let mut g = raw_sig.to_bytes().to_vec();
    g.extend_from_slice(s3.trusted_comment.as_bytes());
    s3.global_signature = key.sign(&g);
    minisign::verify(&pk, &s3, content).unwrap();
    assert_eq!(
        minisign::SignatureBox::parse("not base64 !!")
            .unwrap_err()
            .number_text(),
        "UPD-003"
    );
}
