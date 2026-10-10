// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。

use core_common::error::Category;
use core_common::qr::Pixels8;

/// 決まった模様（PIL の参照と同じ式）：r=(x*7+y*3)%256、g=(x*y)%256、b=(255-x*2)%256。
fn pattern(w: u32, h: u32) -> Pixels8 {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            rgb.push(((x * 7 + y * 3) % 256) as u8);
            rgb.push(((x * y) % 256) as u8);
            rgb.push(((255 + 256 * 4 - x * 2) % 256) as u8);
        }
    }
    Pixels8 {
        width: w,
        height: h,
        rgb,
    }
}

fn sha_hex(bytes: &[u8]) -> String {
    crate::sha256::hex(&crate::sha256::sha256_bytes(bytes))
}

pub mod sha256 {
    use super::*;

    /// FIPS 180-4 の既知の値。
    #[test]
    fn known_vectors_and_file_streaming() {
        assert_eq!(
            sha_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let dir = std::env::temp_dir().join(format!("c2pa4cosplayer-hash-{}", getrandom_u64()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("big.bin");
        let data = vec![0xa5u8; 3 * 1024 * 1024 + 7];
        std::fs::write(&p, &data).unwrap();
        assert_eq!(
            crate::sha256::sha256_file(&p).unwrap(),
            crate::sha256::sha256_bytes(&data)
        );
    }

    fn getrandom_u64() -> u64 {
        let mut b = [0u8; 8];
        getrandom_fill(&mut b);
        u64::from_le_bytes(b)
    }
    fn getrandom_fill(b: &mut [u8]) {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        for (i, x) in b.iter_mut().enumerate() {
            *x = (t >> (i * 8)) as u8 ^ (std::process::id() as u8);
        }
    }
}

pub mod pdq {
    use super::*;
    use crate::pdq::{Pdq, PdqHash, ORIENTATIONS};
    use crate::{Fingerprint, PerceptualHash, Similarity};

    #[test]
    fn hash_is_deterministic_and_has_quality() {
        let px = pattern(96, 64);
        let a = Pdq::hash(&px).unwrap();
        let b = Pdq::hash(&px).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.to_hex().len(), 64);
        assert!(a.quality <= 100);
        assert_eq!(PdqHash::from_hex(&a.to_hex(), a.quality).unwrap(), a);
        assert_eq!(Pdq::distance(&a, &b), 0);
        assert_eq!(Pdq::quality(&px).unwrap(), a.quality);
    }

    /// 本家の dihedral：回した画素の指紋は、元の画素から出した8方向の指紋と一致する。
    #[test]
    fn dihedral_matches_rotated_pixels() {
        let px = pattern(90, 60);
        let all = Pdq::hash_all_orientations(&px).unwrap();
        assert_eq!(ORIENTATIONS.len(), 8);
        assert_eq!(all[0], Pdq::hash(&px).unwrap());
        let r180 = {
            let mut rgb = px.rgb.clone();
            let n = rgb.len() / 3;
            let mut out = Vec::with_capacity(rgb.len());
            for i in (0..n).rev() {
                out.extend_from_slice(&rgb[i * 3..i * 3 + 3]);
            }
            rgb.clear();
            Pixels8 {
                width: px.width,
                height: px.height,
                rgb: out,
            }
        };
        let h180 = Pdq::hash(&r180).unwrap();
        // 回した画素から直に計算した値と、dihedral の値は本家の実装でも数ビット違い得る（縮小の経路が違う）ため、距離で見る
        assert!(
            Pdq::distance(&h180, &all[2]) <= 8,
            "{}",
            Pdq::distance(&h180, &all[2])
        );
        assert!(Pdq::distance(&all[0], &all[2]) > 20);
    }

    /// 5画素未満の辺（IMG-001）。
    #[test]
    fn too_small_is_img_001() {
        let e = Pdq::hash(&pattern(4, 40)).unwrap_err();
        assert_eq!((e.category, e.number), (Category::IMG, 1));
        let bad = Pixels8 {
            width: 10,
            height: 10,
            rgb: vec![0; 10],
        };
        assert_eq!(Pdq::hash(&bad).unwrap_err().number, 1);
    }

    #[test]
    fn trait_gives_distance() {
        let p = Pdq;
        let a = p.fingerprint(&pattern(64, 64)).unwrap();
        let b = p.fingerprint(&pattern(64, 65)).unwrap();
        assert!(matches!(
            p.similarity(&a, &b),
            Some(Similarity::Distance(_))
        ));
        assert!(p.similarity(&a, &Fingerprint::Iscc("x".into())).is_none());
    }
}

pub mod iscc {
    use super::*;
    use crate::iscc::{normalize, resize_gray, to_gray, Iscc};

    /// PIL 10.2.0 の `convert("L")` と `resize((32,32), BICUBIC)` の結果（SHA-256 で比べる。2026-10-02 に作った）。
    #[test]
    fn normalization_matches_pil() {
        let px = pattern(61, 47);
        let gray = to_gray(&px);
        assert_eq!(&gray[..8], &[29, 31, 33, 35, 37, 38, 40, 42]);
        assert_eq!(
            sha_hex(&gray),
            "d3090db0b3611768b782d7a2118a93a54fb8208ccd3e3f3fae378e916c546c40"
        );
        let norm = normalize(&px).unwrap();
        assert_eq!(
            sha_hex(&norm),
            "052497998954704ea89da3c433c31166cc8b569685779c681a6bc755e3e861b5"
        );
        let up = resize_gray(&gray, 61, 47, 80, 70);
        assert_eq!(
            sha_hex(&up),
            "90685f0d3655b2079db99e85f71654c7f92c283654ee381035437fece9beb999"
        );
    }

    /// ISO 24138 の適合の試験ベクトル（iscc-lib 同梱）。
    #[test]
    fn iso_conformance_vectors_pass() {
        assert!(Iscc::conformance_selftest());
    }

    #[test]
    fn codes_have_iscc_prefix_and_match_rule() {
        let px = pattern(100, 80);
        let bytes = b"file bytes of the output image".repeat(100);
        let c = Iscc::compute(&px, &bytes).unwrap();
        for s in [&c.content, &c.data, &c.instance, &c.composite] {
            assert!(s.starts_with("ISCC:"), "{s}");
        }
        let same_pixels_other_file = Iscc::compute(&px, b"other").unwrap();
        assert!(Iscc::content_match(&c, &same_pixels_other_file));
        assert_ne!(c.instance, same_pixels_other_file.instance);
        let other = Iscc::compute(&pattern(80, 100), &bytes).unwrap();
        assert!(!Iscc::content_match(&c, &other));
        assert_eq!(c.data, other.data);
        let e = Iscc::compute(
            &Pixels8 {
                width: 0,
                height: 0,
                rgb: vec![],
            },
            &bytes,
        )
        .unwrap_err();
        assert_eq!((e.category, e.number), (Category::IMG, 1));
    }
}
