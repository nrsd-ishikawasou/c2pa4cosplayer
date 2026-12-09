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
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-mark-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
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
    let v = SoftBindingValue::from_work_id(w);
    assert_eq!(v.bits.len(), 8);
    assert_eq!(v.work_id(), Some(w));
    assert!(SoftBindingValue {
        bits: vec![0xFF; 8]
    }
    .work_id()
    .is_none());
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
