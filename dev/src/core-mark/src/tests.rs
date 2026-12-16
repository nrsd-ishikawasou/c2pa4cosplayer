// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。同梱の素材（assets/models、assets/runtime/<target>）を使う。無ければ落ちる（穴を隠さない）。

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use core_common::error::Category;
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use core_image::{Image, Pixels};

use crate::manifest::{self, Manifest};
use crate::onnx::{ModelName, Onnx, MAX_CONCURRENT};
use crate::watermark::{work_id_bits, work_id_from_bits, SoftBindingValue, Variant, Watermark};
use crate::Embedder;

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("mark")
}

/// 写真のような画像（なだらかな勾配＋決まった乱数の粒＋円）。
fn photo(width: u32, height: u32, seed: u64) -> Pixels8 {
    let mut s = seed;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f64 / width as f64;
            let fy = y as f64 / height as f64;
            let dx = fx - 0.5;
            let dy = fy - 0.5;
            let disc = if dx * dx + dy * dy < 0.08 { 60.0 } else { 0.0 };
            for c in 0..3 {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let noise = ((s >> 33) % 41) as f64 - 20.0;
                let base = match c {
                    0 => 90.0 + 120.0 * fx,
                    1 => 80.0 + 110.0 * fy,
                    _ => 120.0 + 60.0 * (fx + fy) / 2.0,
                };
                rgb.push((base + noise + disc).clamp(0.0, 255.0) as u8);
            }
        }
    }
    Pixels8 { width, height, rgb }
}

fn onnx() -> Onnx {
    Onnx::new(&assets())
}

fn id(seed: u64) -> WorkId {
    WorkId::from_bits(seed.wrapping_mul(0x9E3779B97F4A7C15) & ((1u64 << 61) - 1))
}

#[test]
fn manifest_is_embedded_and_names_this_target() {
    let m = Manifest::embedded();
    assert_eq!(m.version, manifest::REUSE_VERSION);
    assert_eq!(
        m.items.len(),
        15,
        "モデル3、ランタイム4、フォント7、合言葉の一覧1（P-8）"
    );
    assert!(m
        .items
        .iter()
        .all(|i| i.sha256.len() == 64 && !i.license.is_empty()));
    assert!(m.model("trustmark/encoder_Q").is_some());
    assert!(m.model("trustmark/decoder_Q").is_some());
    for t in [
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
        "aarch64-apple-darwin",
    ] {
        assert!(m.runtime(t).is_some(), "{t}");
    }
    assert_ne!(manifest::target_triple(), "unsupported");
}

/// 同梱の ONNX ランタイムの版は 1.23 以上 1.29 未満（段1設計 決め21：1.22 までは環境を壊す順で macOS の
/// 終わりに落ち、1.29 からは POSIX の遠隔計測が終わりに落ちる）。入手元と置き場の名にも同じ版の字がある。
#[test]
fn runtime_versions_avoid_known_exit_crashes() {
    let m = Manifest::embedded();
    let runtimes: Vec<_> = m.items.iter().filter(|i| i.kind == "runtime").collect();
    assert_eq!(runtimes.len(), 4);
    for r in runtimes {
        let parts: Vec<u32> = r
            .version
            .split('.')
            .map(|p| p.parse().expect("版の数"))
            .collect();
        assert_eq!(parts.len(), 3, "{}", r.version);
        assert_eq!(parts[0], 1, "{}", r.version);
        assert!(
            (23..29).contains(&parts[1]),
            "{:?} の版 {} は 1.23 以上 1.29 未満でない",
            r.target,
            r.version
        );
        assert!(
            r.source.contains(&format!("/v{}/", r.version)),
            "{}",
            r.source
        );
        if r.target.as_deref() != Some("x86_64-pc-windows-msvc")
            && r.target.as_deref() != Some("aarch64-pc-windows-msvc")
        {
            assert!(r.path.contains(&r.version), "{}", r.path);
        }
    }
}

#[test]
fn bits_mapping_is_msb_first_61() {
    let w = id(7);
    let s = work_id_bits(w);
    assert_eq!(s.len(), 61);
    assert_eq!(work_id_from_bits(&s), Some(w));
    assert_eq!(
        work_id_bits(WorkId::from_bits(1)),
        format!("{}1", "0".repeat(60))
    );
    assert_eq!(
        work_id_bits(WorkId::from_bits(1 << 60)),
        format!("1{}", "0".repeat(60))
    );
    assert!(work_id_from_bits("01").is_none());
    // c2pa.soft-binding の値は TrustMark が C2PA で示す形：schema の番号（BCH_5 は 1）と「*」と埋めた ID の字（段1設計
    // 決め25。TrustMark の c2pa/c2pa_watermark_example.py）
    let v = SoftBindingValue::from_work_id(w);
    assert_eq!(
        String::from_utf8(v.bits.clone()).unwrap(),
        format!("1*{}", work_id_bits(w))
    );
    assert_eq!(v.work_id(), Some(w));
    for bad in [
        w.to_bits().to_be_bytes().to_vec(),
        format!("2*{}", work_id_bits(w)).into_bytes(),
        format!("1*{}", &work_id_bits(w)[1..]).into_bytes(),
        vec![0xFF; 63],
    ] {
        assert!(SoftBindingValue { bits: bad }.work_id().is_none());
    }
}

/// 同梱のランタイムとモデルの SHA-256 が目録と合う（DD-11-14）。runtime は tools/fetch_onnxruntime.sh で置く。
#[test]
fn verify_runtime_passes_with_bundled_assets() {
    let o = onnx();
    o.verify_runtime().unwrap();
    o.verify_runtime().unwrap();
}

fn copy_assets(to: &Path) {
    let from = assets();
    let m = Manifest::embedded();
    for item in &m.items {
        if item.kind == "runtime" && item.target.as_deref() != Some(manifest::target_triple()) {
            continue;
        }
        let dst = to.join(&item.path);
        std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
        std::fs::copy(from.join(&item.path), &dst).unwrap();
    }
}

#[test]
fn verify_runtime_detects_a_replaced_model() {
    let d = tempdir();
    copy_assets(&d);
    let p = d.join("models/decoder_Q.onnx");
    let mut bytes = std::fs::read(&p).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0x01;
    std::fs::write(&p, bytes).unwrap();
    let f = Onnx::new(&d).verify_runtime().unwrap_err();
    assert_eq!((f.category, f.number), (Category::SIG, 3));
    assert!(f.detail.contains("decoder_Q"));
    assert_eq!(
        Onnx::new(&d).watermark().err().unwrap().number,
        3,
        "透かしのない出力はしない"
    );
}

/// 自動配置のモデル（u2netp）も起動の照合に入る（DD-11-14「同梱の ONNX ランタイムとモデル」。段1設計 決め17）。
#[test]
fn verify_runtime_detects_a_replaced_u2netp() {
    let d = tempdir();
    copy_assets(&d);
    let p = d.join("models/u2netp.onnx");
    let mut bytes = std::fs::read(&p).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0x01;
    std::fs::write(&p, bytes).unwrap();
    let f = Onnx::new(&d).verify_runtime().unwrap_err();
    assert_eq!((f.category, f.number), (Category::SIG, 3));
    assert!(f.detail.contains("u2netp"), "{}", f.detail);
    assert_eq!(
        Onnx::new(&d)
            .session(ModelName::U2netp)
            .err()
            .unwrap()
            .number,
        3
    );
}

#[test]
fn verify_runtime_fails_without_the_runtime_file() {
    let d = tempdir();
    copy_assets(&d);
    let m = Manifest::embedded();
    std::fs::remove_file(d.join(&m.runtime(manifest::target_triple()).unwrap().path)).unwrap();
    let f = Onnx::new(&d).verify_runtime().unwrap_err();
    assert_eq!((f.category, f.number), (Category::SIG, 3));
}

/// ランタイムを差し替えると止める（DD-11-14）。試験の実行物は Team ID を持たないので、macOS でも Team ID の道に入らない
/// （段2設計 決め22 の4 (e)）。
#[test]
fn verify_runtime_detects_a_replaced_runtime() {
    let d = tempdir();
    copy_assets(&d);
    let m = Manifest::embedded();
    let rel = m.runtime(manifest::target_triple()).unwrap().path.clone();
    let p = d.join(&rel);
    let mut bytes = std::fs::read(&p).unwrap();
    let mid = bytes.len() / 2;
    bytes[mid] ^= 0x01;
    std::fs::write(&p, bytes).unwrap();
    let f = Onnx::new(&d).verify_runtime().unwrap_err();
    assert_eq!((f.category, f.number), (Category::SIG, 3));
    assert!(f.detail.contains(&rel), "{}", f.detail);
}

/// 試験の中で組む薄い 64 ビットの Mach-O（見出し、LC_CODE_SIGNATURE、SuperBlob、版 `version` の CodeDirectory。xnu の
/// cs_blobs.h の形。段2設計 決め22 の4）。CodeDirectory の見出しは版 0x20400 の 88 バイトで、teamOffset は48バイト目。
fn macho(team: Option<&str>, flags: u32, version: u32) -> Vec<u8> {
    let ident = b"x\0".to_vec();
    let team = team
        .map(|t| [t.as_bytes(), &[0u8]].concat())
        .unwrap_or_default();
    let head = 88u32;
    let team_off = if team.is_empty() {
        0
    } else {
        head + ident.len() as u32
    };
    let mut cd = Vec::new();
    for v in [0xfade_0c02u32, 0, version, flags, 0, head, 0, 0, 0] {
        cd.extend_from_slice(&v.to_be_bytes());
    }
    cd.extend_from_slice(&[32, 2, 0, 12]);
    for v in [0u32, 0, team_off, 0] {
        cd.extend_from_slice(&v.to_be_bytes());
    }
    cd.extend_from_slice(&[0u8; 32]);
    assert_eq!(cd.len(), head as usize);
    cd.extend_from_slice(&ident);
    cd.extend_from_slice(&team);
    let len = cd.len() as u32;
    cd[4..8].copy_from_slice(&len.to_be_bytes());
    let mut sb = Vec::new();
    for v in [0xfade_0cc0u32, 20 + len, 1, 0, 20] {
        sb.extend_from_slice(&v.to_be_bytes());
    }
    sb.extend_from_slice(&cd);
    let mut f = Vec::new();
    for v in [0xfeed_facfu32, 0x0100_000c, 0, 6, 1, 16, 0, 0] {
        f.extend_from_slice(&v.to_le_bytes());
    }
    for v in [0x1du32, 16, 48, sb.len() as u32] {
        f.extend_from_slice(&v.to_le_bytes());
    }
    f.extend_from_slice(&sb);
    f
}

/// 署名の命令（LC_CODE_SIGNATURE）の無い薄い Mach-O（命令は LC_UUID の1つ）。
fn macho_unsigned() -> Vec<u8> {
    let mut f = Vec::new();
    for v in [0xfeed_facfu32, 0x0100_000c, 0, 6, 1, 24, 0, 0, 0x1b, 24] {
        f.extend_from_slice(&v.to_le_bytes());
    }
    f.extend_from_slice(&[0u8; 16]);
    f
}

#[test]
fn codesign_reads_team_and_flags() {
    use crate::codesign::{read, Signature, CS_RUNTIME};
    let d = tempdir();
    let p = d.join("signed");
    std::fs::write(&p, macho(Some("TEAM123456"), CS_RUNTIME | 0x2, 0x20400)).unwrap();
    assert_eq!(
        read(&p),
        Some(Signature {
            team: Some("TEAM123456".into()),
            flags: CS_RUNTIME | 0x2,
        })
    );
    // 版 0x20200 より前の CodeDirectory は teamOffset を持たない
    let old = d.join("old");
    std::fs::write(&old, macho(Some("TEAM123456"), 0, 0x20100)).unwrap();
    assert_eq!(
        read(&old),
        Some(Signature {
            team: None,
            flags: 0
        })
    );
}

#[test]
fn codesign_unsigned_or_malformed_is_none() {
    use crate::codesign::read;
    let d = tempdir();
    let put = |name: &str, bytes: &[u8]| {
        let p = d.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    assert_eq!(read(&put("unsigned", &macho_unsigned())), None);
    let mut elf = b"\x7fELF".to_vec();
    elf.resize(64, 0);
    assert_eq!(read(&put("elf", &elf)), None);
    assert_eq!(
        read(&put("short", &macho(Some("T"), 0, 0x20400)[..10])),
        None
    );
    let mut far = macho(Some("TEAM123456"), 0, 0x20400);
    far[40..44].copy_from_slice(&0x7fff_0000u32.to_le_bytes());
    assert_eq!(read(&put("far", &far)), None);
    let mut magic = macho(Some("TEAM123456"), 0, 0x20400);
    magic[48] ^= 0xff;
    assert_eq!(read(&put("magic", &magic)), None);
    assert_eq!(read(&d.join("missing")), None);
}

#[test]
fn runtime_accepted_by_team_only_when_both_signed_by_it() {
    use crate::codesign::{same_team_hardened, CS_RUNTIME};
    let d = tempdir();
    let put = |name: &str, bytes: Vec<u8>| {
        let p = d.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    };
    let exe = put("exe", macho(Some("TEAM123456"), CS_RUNTIME, 0x20400));
    let same = put("same", macho(Some("TEAM123456"), 0, 0x20400));
    let other = put("other", macho(Some("UBF8T346G9"), 0, 0x20400));
    let unsigned = put("unsigned", macho_unsigned());
    let soft = put("soft", macho(Some("TEAM123456"), 0, 0x20400));
    let noteam = put("noteam", macho(None, CS_RUNTIME, 0x20400));
    assert!(same_team_hardened(&exe, &same));
    assert!(!same_team_hardened(&exe, &other), "別の Team ID");
    assert!(!same_team_hardened(&exe, &unsigned), "署名なし");
    assert!(
        !same_team_hardened(&soft, &same),
        "本体に Hardened Runtime が無い"
    );
    assert!(!same_team_hardened(&noteam, &same), "本体に Team ID が無い");
}

#[test]
fn runtime_file_prefers_the_bundle_frameworks() {
    use crate::onnx::runtime_file;
    let d = tempdir();
    let rel = "runtime/aarch64-apple-darwin/libonnxruntime.1.23.2.dylib";
    let exe = d.join("X.app/Contents/MacOS/c2pa4cosplayer");
    std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
    std::fs::write(&exe, b"").unwrap();
    let assets = d.join("X.app/Contents/Resources/assets");
    assert_eq!(
        runtime_file(&assets, rel, Some(&exe)),
        assets.join(rel),
        "Frameworks に無い"
    );
    let fw = d.join("X.app/Contents/Frameworks/libonnxruntime.1.23.2.dylib");
    std::fs::create_dir_all(fw.parent().unwrap()).unwrap();
    std::fs::write(&fw, b"x").unwrap();
    assert_eq!(runtime_file(&assets, rel, Some(&exe)), fw);
    assert_eq!(
        runtime_file(&assets, rel, None),
        assets.join(rel),
        "開発・試験・他の OS"
    );
}

/// macOS だけ：自前の読みの Team ID が Apple の `codesign -dv` と同じ（段2設計 決め22 の4 (f)）。
#[cfg(target_os = "macos")]
#[test]
fn bundled_runtime_team_matches_codesign() {
    let m = Manifest::embedded();
    let p = assets().join(&m.runtime(manifest::target_triple()).unwrap().path);
    let out = std::process::Command::new("codesign")
        .args(["-dv", "--verbose=2"])
        .arg(&p)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stderr);
    let team = text
        .lines()
        .find_map(|l| l.strip_prefix("TeamIdentifier="))
        .filter(|t| *t != "not set")
        .map(str::to_string);
    let got = crate::codesign::read(&p).and_then(|s| s.team);
    assert!(got.is_some(), "取り元の dylib は署名されている：{text}");
    assert_eq!(got, team, "{text}");
}

/// 決め23：x86_64 の CPU の水準（x86-64-v2）の確かめ。CI の cpu-baseline は qemu の CPU の型ごとに期待を
/// `NRSD_EXPECT_CPU_V2` で渡す（Westmere は 1、core2duo は 0）。無い時は、AVX2 を持つ機械（x86-64-v3 は v2 を含む）で真。
#[test]
fn cpu_level_matches_the_expectation() {
    let got = crate::cpu::supported();
    match std::env::var("NRSD_EXPECT_CPU_V2").as_deref() {
        Ok("1") => assert!(got, "x86-64-v2 を持つ CPU の型"),
        Ok("0") => assert!(!got, "x86-64-v2 を持たない CPU の型"),
        _ => {
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx2") {
                assert!(got, "AVX2 を持つ機械");
            }
            #[cfg(not(target_arch = "x86_64"))]
            assert!(got, "x86_64 でない CPU は通す");
        }
    }
}

#[test]
fn roundtrip_small_image() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let w = id(1);
    let img = photo(640, 480, 1);
    let (out, value) = wm.embed(&img, w).unwrap();
    assert_eq!((out.width, out.height), (640, 480));
    assert_ne!(out.rgb, img.rgb);
    let diff = out
        .rgb
        .iter()
        .zip(&img.rgb)
        .map(|(a, b)| (*a as i32 - *b as i32).unsigned_abs())
        .max()
        .unwrap();
    assert!(diff <= 60, "残差は小さい: {diff}");
    assert_eq!(value.work_id(), Some(w));
    assert_eq!(wm.extract(&out, false).unwrap(), Some(w));
    assert_eq!(wm.extract(&img, false).unwrap(), None, "埋める前は読めない");
    let info = wm.model_info();
    assert_eq!(info.variant, Variant::Q);
    assert_eq!(info.encoder_sha256.len(), 64);
    assert_eq!(info.decoder_sha256.len(), 64);
}

/// 長辺が1024を超える画像は代理で埋め、残差を広げて足す（段1設計 5）。
#[test]
fn roundtrip_large_image_through_proxy() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let w = id(2);
    let img = photo(2200, 1500, 2);
    let (out, _) = wm.embed(&img, w).unwrap();
    assert_eq!((out.width, out.height), (2200, 1500));
    assert_eq!(wm.extract(&out, false).unwrap(), Some(w));
}

/// 照合は8方向（第3章 5、第6章 4）。
#[test]
fn extract_finds_rotated_and_flipped_copies() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let w = id(3);
    let img = photo(800, 600, 3);
    let (out, _) = wm.embed(&img, w).unwrap();
    let rgb = image::RgbImage::from_raw(out.width, out.height, out.rgb.clone()).unwrap();
    let rotated = image::imageops::rotate90(&rgb);
    let flipped = image::imageops::flip_horizontal(&rgb);
    for (name, t) in [("rot90", rotated), ("flipH", flipped)] {
        let p = Pixels8 {
            width: t.width(),
            height: t.height(),
            rgb: t.into_raw(),
        };
        assert_eq!(wm.extract(&p, true).unwrap(), Some(w), "{name}");
    }
}

/// 16ビット：残差×257、透過は保つ（第3章 5）。
#[test]
fn embedder_keeps_16bit_and_alpha() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let w = id(4);
    let p = photo(512, 384, 4);
    let n = (p.width * p.height) as usize;
    let rgba16: Vec<u16> = (0..n)
        .flat_map(|i| {
            let r = (p.rgb[i * 3] as u16) << 8 | 0x12;
            let g = (p.rgb[i * 3 + 1] as u16) << 8 | 0x34;
            let b = (p.rgb[i * 3 + 2] as u16) << 8 | 0x56;
            [r, g, b, (i % 65536) as u16]
        })
        .collect();
    let mut img = Image::new_rgb8(p.width, p.height, p.rgb.clone());
    img.pixels = Pixels::Rgba16(rgba16.clone());
    img.icc = Some(vec![1, 2, 3]);
    img.orientation_applied = true;
    let (out, value) = Embedder::embed_image(wm.as_ref(), &img, w).unwrap();
    assert_eq!(out.bit_depth(), 16);
    assert_eq!(value.work_id(), Some(w));
    // 画素の他の欄はそのまま写る（欄ごとに組む。段1設計 決め16）
    assert_eq!((out.width, out.height), (img.width, img.height));
    assert_eq!(out.icc, img.icc);
    assert_eq!(out.icc_source, img.icc_source);
    assert!(out.orientation_applied);
    assert_eq!(out.color_converted, img.color_converted);
    assert_eq!(format!("{:?}", out.capture), format!("{:?}", img.capture));
    let Pixels::Rgba16(v) = &out.pixels else {
        panic!("16ビットのまま")
    };
    for (i, px) in v.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(px[3], (i % 65536) as u16, "透過");
    }
    let (out8, _) = wm.embed(&p, w).unwrap();
    let mut max_diff = 0i32;
    for (i, px) in v.as_chunks::<4>().0.iter().enumerate() {
        for c in 0..3 {
            let expect = out8.rgb[i * 3 + c] as i32;
            let got = (px[c] >> 8) as i32;
            max_diff = max_diff.max((expect - got).abs());
            let residual16 = px[c] as i32 - rgba16[i * 4 + c] as i32;
            let residual8 = out8.rgb[i * 3 + c] as i32 - p.rgb[i * 3 + c] as i32;
            if (0..=65535 - 257 * 60).contains(&(rgba16[i * 4 + c] as i32)) {
                assert_eq!(residual16, residual8 * 257, "×257");
            }
        }
    }
    assert!(max_diff <= 1, "上位バイトは8ビットの結果と同じ: {max_diff}");
    assert_eq!(
        Embedder::extract_image(wm.as_ref(), &out, false).unwrap(),
        Some(w)
    );
    // 8ビットの透過
    let mut img8 = Image::new_rgb8(p.width, p.height, p.rgb.clone());
    img8.pixels = Pixels::Rgba8(
        (0..n)
            .flat_map(|i| {
                [
                    p.rgb[i * 3],
                    p.rgb[i * 3 + 1],
                    p.rgb[i * 3 + 2],
                    (i % 256) as u8,
                ]
            })
            .collect(),
    );
    let (o8, _) = Embedder::embed_image(wm.as_ref(), &img8, w).unwrap();
    let Pixels::Rgba8(v8) = &o8.pixels else {
        panic!()
    };
    assert!(v8
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .all(|(i, px)| px[3] == (i % 256) as u8));
    assert_eq!(
        Embedder::extract_image(wm.as_ref(), &o8, false).unwrap(),
        Some(w)
    );
}

/// 同時の推論は2枚まで（第3章 5）。
#[test]
fn at_most_two_inferences_run_at_once() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let wm: Arc<dyn Watermark> = wm;
    let img = Arc::new(photo(700, 500, 5));
    let handles: Vec<_> = (0..4)
        .map(|i| {
            let wm = wm.clone();
            let img = img.clone();
            std::thread::spawn(move || wm.embed(&img, id(10 + i)).unwrap())
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let seen = *o.slots().max_seen.lock().unwrap();
    assert!((1..=MAX_CONCURRENT).contains(&seen), "{seen}");
}

/// 使う方だけ読む・5分で落とす（第4章 14.4、第3章 5）。u2netp のモデルは core-work が置いた（assets/models/u2netp.onnx、4,574,861 バイト）。
#[test]
fn models_are_exclusive_and_released_when_idle() {
    let o = onnx();
    assert!(!o.usage().watermark_loaded);
    let _wm = o.watermark().unwrap();
    let u = o.usage();
    assert!(u.watermark_loaded && !u.u2netp_loaded);
    assert_eq!(u.bytes, 17312208 + 47401222);
    assert!(!o.release_if_idle(Duration::from_secs(3600)));
    assert!(o.release_if_idle(Duration::ZERO));
    assert!(!o.usage().watermark_loaded);
    let _wm = o.watermark().unwrap();
    let _s = o.session(ModelName::U2netp).unwrap();
    let u = o.usage();
    assert!(
        u.u2netp_loaded && !u.watermark_loaded,
        "他方を読む前に落とす"
    );
    assert_eq!(u.bytes, 4574861);
    // 透かしのモデルは watermark() でしか開かない。
    let e = o.session(ModelName::TrustMark).err().unwrap();
    assert_eq!((e.category, e.number), (Category::SIG, 2));
    let _wm = o.watermark().unwrap();
    let u = o.usage();
    assert!(u.watermark_loaded && !u.u2netp_loaded, "逆向きも先に落とす");
    o.release_all();
    assert_eq!(o.usage().bytes, 0);
}

/// 形を種で変えた合成の写真（円の中心と半径、明暗の向き、雑音の幅）。読み出しの率を測る（段1設計 決め19）。
fn shaped_photo(width: u32, height: u32, seed: u64) -> Pixels8 {
    let mut s = seed.wrapping_mul(0x9E3779B97F4A7C15) | 1;
    let mut next = || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 33) as f64 / (1u64 << 31) as f64
    };
    let (cx, cy, r2) = (0.2 + 0.6 * next(), 0.2 + 0.6 * next(), 0.01 + 0.08 * next());
    let amp = 10.0 + 20.0 * next();
    let dir = seed % 4;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let (mut fx, mut fy) = (x as f64 / width as f64, y as f64 / height as f64);
            let (dx, dy) = (fx - cx, fy - cy);
            match dir {
                1 => fx = 1.0 - fx,
                2 => fy = 1.0 - fy,
                3 => std::mem::swap(&mut fx, &mut fy),
                _ => {}
            }
            let disc = if dx * dx + dy * dy < r2 { 60.0 } else { 0.0 };
            for c in 0..3 {
                let noise = (next() * 2.0 - 1.0) * amp;
                let base = match c {
                    0 => 90.0 + 120.0 * fx,
                    1 => 80.0 + 110.0 * fy,
                    _ => 120.0 + 60.0 * (fx + fy) / 2.0,
                };
                rgb.push((base + noise + disc).clamp(0.0, 255.0) as u8);
            }
        }
    }
    Pixels8 { width, height, rgb }
}

/// 本物の16ビット：上位のバイトは写真、下位のバイトは乱数（×257 で広げた物は下位が上位と同じで本物にならない）。
fn sixteen(p: &Pixels8, seed: u64) -> Image {
    let mut s = seed | 1;
    let v: Vec<u16> = p
        .rgb
        .iter()
        .map(|x| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (*x as u16) << 8 | (s >> 56) as u16
        })
        .collect();
    let mut img = Image::new_rgb8(p.width, p.height, p.rgb.clone());
    img.pixels = Pixels::Rgb16(v);
    img
}

/// 3つの条件で識別番号を正しく読めた数：(i) 8ビットに埋めて読む、(ii) 16ビットに残差×257 で埋めて8ビットに落として
/// 読む、(iii) (ii) を8ビットの JPEG（品質90。受け取った者が保存し直す形）にして読み直す。
fn read_rates(wm: &dyn Watermark, photos: &[Pixels8]) -> [usize; 3] {
    let dir = tempdir();
    let mut ok = [0usize; 3];
    for (i, p) in photos.iter().enumerate() {
        let w = id(1000 + i as u64);
        let (out8, _) = wm.embed(p, w).unwrap();
        ok[0] += usize::from(wm.extract(&out8, false).unwrap() == Some(w));
        let (out16, _) = Embedder::embed_image(wm, &sixteen(p, i as u64), w).unwrap();
        ok[1] += usize::from(Embedder::extract_image(wm, &out16, false).unwrap() == Some(w));
        let mut settings = core_image::encode::EncodeSettings::for_social();
        settings.jpeg_quality = 90;
        let bytes = core_image::encode::Encoder::encode(
            &out16.to_8bit(),
            core_image::Format::Jpeg,
            &settings,
            None,
        )
        .unwrap();
        let path = dir.join(format!("resaved-{i}.jpg"));
        std::fs::write(&path, bytes).unwrap();
        let back = core_image::Decoder::decode(&path).unwrap();
        ok[2] += usize::from(Embedder::extract_image(wm, &back, false).unwrap() == Some(w));
    }
    ok
}

/// 段1設計 決め19（第13章 5.1 の「16ビットの透かしの読み出しの率」、第3章 5）：形を変えた合成の写真12枚で、3つの条件の
/// 読み出しの率。判定は第3章 5 の「各条件で90%以上」に揃え、16ビットは8ビットを下回らない。
#[test]
fn watermark_read_rate_16bit() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    let photos: Vec<Pixels8> = (0..12).map(|s| shaped_photo(1024, 768, s)).collect();
    let started = std::time::Instant::now();
    let [a, b, c] = read_rates(wm.as_ref(), &photos);
    println!(
        "watermark read rate (12 shaped photos): 8bit {a}/12, 16bit {b}/12, 16bit to JPEG90 {c}/12 ({:?})",
        started.elapsed()
    );
    assert!(b >= 11 && c >= 11 && b >= a, "{a} {b} {c}");
}

/// 第3章 5 の［要実測］のうち手元でできる3つの加工（段1設計 決め24）：8ビットに埋めた写真を (i) JPEG 品質70 で保存し直す、
/// (ii) 1/2 に縮める（Lanczos3）、(iii) 中央の幅と高さの 80% を切り抜く（周りを 10% ずつ落とす）。各条件で識別番号を正しく
/// 読めた数を印字する。判定は第3章 5 の「各条件で90%以上」。
#[test]
fn watermark_read_rate_jpeg70_half_crop20() {
    let o = onnx();
    let photos: Vec<Pixels8> = (0..12).map(|s| shaped_photo(1024, 768, s)).collect();
    let [a, b, c] = transform_rates(o.watermark().unwrap().as_ref(), &photos);
    println!(
        "watermark read rate (12 shaped photos): JPEG q70 {a}/12, half {b}/12, center crop 80% {c}/12"
    );
    assert!(a >= 11 && b >= 11 && c >= 11, "{a} {b} {c}");
}

/// 同じ3つの加工を本物の写真で（`NRSD_PHOTO_SAMPLES` の置き場の JPEG。長辺1024に縮める。見本は Git に入れない）。
#[test]
#[ignore]
fn watermark_read_rate_jpeg70_half_crop20_on_photos() {
    let photos = sample_photos();
    let n = photos.len();
    let o = onnx();
    let [a, b, c] = transform_rates(o.watermark().unwrap().as_ref(), &photos);
    println!(
        "watermark read rate ({n} photos): JPEG q70 {a}/{n}, half {b}/{n}, center crop 80% {c}/{n}"
    );
    assert!(
        a * 10 >= n * 9 && b * 10 >= n * 9 && c * 10 >= n * 9,
        "{a} {b} {c}"
    );
}

/// 写真ごとに8ビットに埋め、3つの加工の後に識別番号を正しく読めた数。
fn transform_rates(wm: &dyn Watermark, photos: &[Pixels8]) -> [usize; 3] {
    use core_image::resample::{Lanczos3, Resampler, Size};
    let dir = tempdir();
    let mut ok = [0usize; 3];
    for (s, p) in photos.iter().enumerate() {
        let w = id(2000 + s as u64);
        let (out8, _) = wm.embed(p, w).unwrap();
        let img = Image::new_rgb8(out8.width, out8.height, out8.rgb.clone());
        // (i) JPEG 品質70
        let mut settings = core_image::encode::EncodeSettings::for_social();
        settings.jpeg_quality = 70;
        let bytes =
            core_image::encode::Encoder::encode(&img, core_image::Format::Jpeg, &settings, None)
                .unwrap();
        let path = dir.join(format!("q70-{s}.jpg"));
        std::fs::write(&path, bytes).unwrap();
        let back = core_image::Decoder::decode(&path).unwrap();
        ok[0] += usize::from(Embedder::extract_image(wm, &back, false).unwrap() == Some(w));
        // (ii) 1/2 に縮める（長辺を元の半分に）
        let half = Lanczos3.resize(
            &img,
            Size::fit_long(img.width, img.height, img.width.max(img.height) / 2),
        );
        ok[1] += usize::from(Embedder::extract_image(wm, &half, false).unwrap() == Some(w));
        // (iii) 中央の 80%×80%
        let (cw, ch) = (out8.width * 8 / 10, out8.height * 8 / 10);
        let (x0, y0) = ((out8.width - cw) / 2, (out8.height - ch) / 2);
        let mut rgb = Vec::with_capacity((cw * ch * 3) as usize);
        for y in y0..y0 + ch {
            let row = ((y * out8.width + x0) * 3) as usize;
            rgb.extend_from_slice(&out8.rgb[row..row + (cw * 3) as usize]);
        }
        let crop = Image::new_rgb8(cw, ch, rgb);
        ok[2] += usize::from(Embedder::extract_image(wm, &crop, false).unwrap() == Some(w));
    }
    ok
}

/// `NRSD_PHOTO_SAMPLES` の置き場の JPEG を長辺1024に縮めた写し。
fn sample_photos() -> Vec<Pixels8> {
    use core_image::resample::{Lanczos3, Resampler, Size};
    let dir = PathBuf::from(
        std::env::var("NRSD_PHOTO_SAMPLES").expect("NRSD_PHOTO_SAMPLES に写真の置き場"),
    );
    let mut paths: Vec<PathBuf> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
            ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg")
        })
        .collect();
    paths.sort();
    let photos: Vec<Pixels8> = paths
        .iter()
        .map(|p| {
            let img = core_image::Decoder::decode(p).unwrap();
            Lanczos3
                .resize(&img, Size::fit_long(img.width, img.height, 1024))
                .to_pixels8()
        })
        .collect();
    assert!(!photos.is_empty(), "写真が無い");
    photos
}

/// 同じ率を本物の写真で（`NRSD_PHOTO_SAMPLES` の置き場の JPEG。長辺1024に縮める。見本は Git に入れない）。
#[test]
#[ignore]
fn watermark_read_rate_16bit_on_photos() {
    let photos = sample_photos();
    let n = photos.len();
    let o = onnx();
    let [a, b, c] = read_rates(o.watermark().unwrap().as_ref(), &photos);
    println!(
        "watermark read rate ({n} photos): 8bit {a}/{n}, 16bit {b}/{n}, 16bit to JPEG90 {c}/{n}"
    );
    assert!(b * 10 >= n * 9 && c * 10 >= n * 9, "{a} {b} {c}");
}

/// 段1設計 決め20（第13章 5.1 の「TrustMark の CPU の処理時間、1億画素での時間」、第3章 5 の［要実測］）：代理の大きさ
/// （推論が主）、2,400万画素、1億画素で、埋め（8ビット・16ビット）と読み（元の向き・8方向）の時間。release で流す：
/// `cargo test --release -p core-mark --lib perf_trustmark_time -- --ignored --nocapture`。
#[test]
#[ignore]
fn perf_trustmark_time() {
    let o = onnx();
    let wm = o.watermark().unwrap();
    for (name, w, h) in [
        ("proxy", 1024u32, 683u32),
        ("24MP", 6000, 4000),
        ("100MP", 10000, 10000),
    ] {
        let p = shaped_photo(w, h, 7);
        let img8 = Image::new_rgb8(w, h, p.rgb.clone());
        let img16 = sixteen(&p, 7);
        let wid = id(7);
        let t = std::time::Instant::now();
        let (out8, _) = Embedder::embed_image(wm.as_ref(), &img8, wid).unwrap();
        let embed8 = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let (out16, _) = Embedder::embed_image(wm.as_ref(), &img16, wid).unwrap();
        let embed16 = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let got1 = Embedder::extract_image(wm.as_ref(), &out8, false).unwrap();
        let extract1 = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        let got8 = Embedder::extract_image(wm.as_ref(), &out16, true).unwrap();
        let extract8 = t.elapsed().as_secs_f64();
        eprintln!(
            "perf: trustmark {name} embed8={embed8:.2} embed16={embed16:.2} extract1={extract1:.2} extract8={extract8:.2}"
        );
        assert_eq!((got1, got8), (Some(wid), Some(wid)), "{name}");
        if name == "24MP" {
            assert!(embed8 + extract1 <= 10.0, "{embed8} {extract1}");
        }
    }
}
