// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。台帳 dev/errors.yaml の test の欄と名前を合わせる。4形式の画像は試験の中で作る。

use std::path::{Path, PathBuf};

use core_common::error::Category;

use crate::color::{adobe_rgb_icc, srgb_icc, ColorEngine, Moxcms};
use crate::encode::{EncodeSettings, Encoder};
use crate::exif::{CaptureFields, ExifExtra, ExifWrite};
use crate::header::{Format, InputKind};
use crate::image::{Decoder, IccSource, Image, Pixels};
use crate::metadata::{KeepFields, Metadata, Removed};
use crate::resample::{Lanczos3, Resampler, Size};
use crate::xmp::RightsFields;

fn tempdir() -> PathBuf {
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-image-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// 決まった模様（RGB 8ビット）。
fn pattern(w: u32, h: u32) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            rgb.push(((x * 255) / w.max(1)) as u8);
            rgb.push(((y * 255) / h.max(1)) as u8);
            rgb.push((((x + y) * 7) % 256) as u8);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

fn pattern16(w: u32, h: u32) -> Image {
    let p = pattern(w, h);
    let v = match &p.pixels {
        Pixels::Rgb8(v) => v.iter().map(|x| (*x as u16) << 8 | *x as u16).collect(),
        _ => unreachable!(),
    };
    Image {
        pixels: Pixels::Rgb16(v),
        ..p
    }
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn delivery(format: Format) -> EncodeSettings {
    EncodeSettings::for_delivery(format).with_icc(Some(srgb_icc().unwrap()))
}

fn fields() -> RightsFields {
    RightsFields {
        dc_creator: vec!["花子".into(), "Taro".into()],
        photoshop_credit: "花子（https://x.com/hanako）".into(),
        dc_rights: "© 2026 花子".into(),
        xmp_rights_web_statement: "https://nrsd-ishikawasou.github.io/c2pa4cosplayer/rights/"
            .into(),
        xmp_rights_usage_terms: vec![
            ("en".into(), "View only & no reposting".into()),
            ("ja".into(), "閲覧のみ（転載禁止）".into()),
        ],
        plus_licensor: vec![
            "https://x.com/hanako".into(),
            "https://www.instagram.com/hanako/".into(),
        ],
        dc_title: "作品 <1>".into(),
        exif_artist: "花子".into(),
        exif_copyright: "© 2026 花子".into(),
    }
}

fn keep() -> CaptureFields {
    CaptureFields {
        date_time_original: Some("2026:10:02 12:34:56".into()),
        make: Some("NRSD".into()),
        model: Some("Cam 1".into()),
    }
}

pub mod header {
    use super::*;

    #[test]
    fn probe_reads_header_of_four_formats_and_memory_estimate() {
        let dir = tempdir();
        let img = pattern(64, 48);
        for (f, bits) in [
            (Format::Jpeg, 8u8),
            (Format::Png, 8),
            (Format::Tiff, 8),
            (Format::WebP, 8),
        ] {
            let bytes = Encoder::encode(&img, f, &delivery(f), None).unwrap();
            let p = write(&dir, &format!("a.{}", f.extension()), &bytes);
            let h = Decoder::probe(&p).unwrap();
            assert_eq!(
                (h.format, h.width, h.height, h.bit_depth, h.kind),
                (Some(f), 64, 48, bits, InputKind::Decodable),
                "{f:?}"
            );
            assert_eq!(h.memory_estimate(), 64 * 48 * 4);
        }
        let p16 = write(
            &dir,
            "b.png",
            &Encoder::encode(
                &pattern16(10, 10),
                Format::Png,
                &EncodeSettings::for_delivery(Format::Png),
                None,
            )
            .unwrap(),
        );
        let h = Decoder::probe(&p16).unwrap();
        assert_eq!((h.bit_depth, h.memory_estimate()), (16, 10 * 10 * 8));
    }

    /// 画素を読めない入力は指紋だけ（誤りではない）。
    #[test]
    fn unknown_format_is_fingerprint_only() {
        let dir = tempdir();
        let p = write(&dir, "x.raw", b"not an image at all, just bytes");
        let h = Decoder::probe(&p).unwrap();
        assert_eq!(h.kind, InputKind::FingerprintOnly);
        assert_eq!(Decoder::decode(&p).unwrap_err().number, 6);
    }

    /// 壊れた画像（IMG-005）。
    #[test]
    fn broken_image_is_img_005() {
        let dir = tempdir();
        let p = write(&dir, "broken.png", b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR");
        let e = Decoder::probe(&p).unwrap_err();
        assert_eq!((e.category, e.number), (Category::IMG, 5));
    }

    /// 上限（IMG-003・004・006）。
    #[test]
    fn validate_image_enforces_limits() {
        let dir = tempdir();
        let bytes =
            Encoder::encode(&pattern(40, 30), Format::Png, &delivery(Format::Png), None).unwrap();
        let p = write(&dir, "layer.png", &bytes);
        assert!(crate::header::validate_image(
            &p,
            &[Format::Png, Format::Jpeg],
            20 * 1024 * 1024,
            8000
        )
        .is_ok());
        assert_eq!(
            crate::header::validate_image(&p, &[Format::Jpeg], 20 * 1024 * 1024, 8000)
                .unwrap_err()
                .number,
            6
        );
        assert_eq!(
            crate::header::validate_image(&p, &[Format::Png], 10, 8000)
                .unwrap_err()
                .number,
            3
        );
        assert_eq!(
            crate::header::validate_image(&p, &[Format::Png], 1 << 20, 30)
                .unwrap_err()
                .number,
            4
        );
    }
}

pub mod decode {
    use super::*;

    #[test]
    fn decode_round_trips_lossless_formats_exactly() {
        let dir = tempdir();
        let img = pattern(64, 48);
        for f in [Format::Png, Format::Tiff, Format::WebP] {
            let bytes = Encoder::encode(&img, f, &delivery(f), None).unwrap();
            let p = write(&dir, &format!("a.{}", f.extension()), &bytes);
            let d = Decoder::decode(&p).unwrap();
            assert_eq!((d.width, d.height), (64, 48));
            assert_eq!(d.pixels, img.pixels, "{f:?}");
            assert_eq!(d.icc_source, IccSource::Embedded, "{f:?}");
            assert!(d.orientation_applied);
        }
        let jpg = Encoder::encode(&img, Format::Jpeg, &delivery(Format::Jpeg), None).unwrap();
        let d = Decoder::decode(&write(&dir, "a.jpg", &jpg)).unwrap();
        let (Pixels::Rgb8(a), Pixels::Rgb8(b)) = (&d.pixels, &img.pixels) else {
            panic!()
        };
        let max = a
            .iter()
            .zip(b)
            .map(|(x, y)| (*x as i32 - *y as i32).abs())
            .max()
            .unwrap();
        assert!(max <= 24, "jpeg max diff {max}");
        let p16 = write(
            &dir,
            "b16.tif",
            &Encoder::encode(
                &pattern16(20, 10),
                Format::Tiff,
                &EncodeSettings::for_delivery(Format::Tiff),
                None,
            )
            .unwrap(),
        );
        let d16 = Decoder::decode(&p16).unwrap();
        assert_eq!(d16.pixels, pattern16(20, 10).pixels);
        assert_eq!(d16.to_pixels8().rgb, pattern(20, 10).to_pixels8().rgb);
    }

    /// EXIF の向きを画素に当てる（第3章 2）。
    #[test]
    fn orientation_is_applied_to_pixels() {
        let dir = tempdir();
        let img = pattern(40, 20);
        let jpg = Encoder::encode(&img, Format::Jpeg, &delivery(Format::Jpeg), None).unwrap();
        let exif = crate::exif::build_with(
            &ExifWrite::default(),
            &ExifExtra {
                orientation: 6,
                ..Default::default()
            },
        );
        let with = crate::metadata::put(&jpg, Some(&exif), None).unwrap();
        let p = write(&dir, "rot.jpg", &with);
        let d = Decoder::decode(&p).unwrap();
        assert_eq!((d.width, d.height), (20, 40));
    }

    /// ICC が無く EXIF が Uncalibrated かつ R03 なら Adobe RGB とみなす（第3章 2）。
    #[test]
    fn adobe_rgb_is_inferred_from_exif() {
        let dir = tempdir();
        let img = pattern(16, 16);
        let jpg = Encoder::encode(
            &img,
            Format::Jpeg,
            &EncodeSettings::for_delivery(Format::Jpeg),
            None,
        )
        .unwrap();
        let exif = crate::exif::build_with(
            &ExifWrite {
                color_space: Some(0xFFFF),
                ..Default::default()
            },
            &ExifExtra {
                interop_index: Some("R03".into()),
                ..Default::default()
            },
        );
        let with = crate::metadata::put(&jpg, Some(&exif), None).unwrap();
        let d = Decoder::decode(&write(&dir, "adobe.jpg", &with)).unwrap();
        assert_eq!(d.icc_source, IccSource::InferredAdobeRgb);
        assert!(d.icc.is_some());
        let plain = Decoder::decode(&write(&dir, "plain.jpg", &jpg)).unwrap();
        assert_eq!(plain.icc_source, IccSource::AssumedSrgb);
    }
}

pub mod resample {
    use super::*;

    #[test]
    fn lanczos_resizes_8_and_16_bit_and_keeps_alpha() {
        let img = pattern(64, 48);
        let small = Lanczos3.resize(&img, Size::fit_long(64, 48, 32));
        assert_eq!((small.width, small.height), (32, 24));
        assert_eq!(
            Size::fit_short(640, 480, 512),
            Size {
                width: 640,
                height: 480
            }
        );
        assert_eq!(
            Size::fit_short(4000, 3000, 512),
            Size {
                width: 683,
                height: 512
            }
        );
        let big16 = Lanczos3.resize(
            &pattern16(64, 48),
            Size {
                width: 16,
                height: 12,
            },
        );
        assert!(matches!(big16.pixels, Pixels::Rgb16(ref v) if v.len() == 16 * 12 * 3));
        let rgba = Image {
            pixels: Pixels::Rgba8([10, 20, 30, 128].repeat(64 * 48)),
            ..pattern(64, 48)
        };
        let s = Lanczos3.resize(
            &rgba,
            Size {
                width: 8,
                height: 6,
            },
        );
        match s.pixels {
            Pixels::Rgba8(v) => assert!(v
                .as_chunks::<4>()
                .0
                .iter()
                .all(|p| (p[3] as i32 - 128).abs() <= 1)),
            _ => panic!(),
        }
    }
}

pub mod color {
    use super::*;

    #[test]
    fn srgb_to_srgb_is_near_identity_and_adobe_changes_saturated_red() {
        let img = Image {
            icc: Some(srgb_icc().unwrap()),
            icc_source: IccSource::Embedded,
            ..pattern(16, 16)
        };
        let out = Moxcms.to_srgb(&img).unwrap();
        let (Pixels::Rgb8(a), Pixels::Rgb8(b)) = (&img.pixels, &out.pixels) else {
            panic!()
        };
        assert!(a
            .iter()
            .zip(b)
            .all(|(x, y)| (*x as i32 - *y as i32).abs() <= 2));
        assert!(out.icc.is_some());
        let red = Image {
            pixels: Pixels::Rgb8([200, 30, 30].repeat(4)),
            icc: Some(adobe_rgb_icc().unwrap()),
            icc_source: IccSource::Embedded,
            ..pattern(2, 2)
        };
        let conv = Moxcms.to_srgb(&red).unwrap();
        let Pixels::Rgb8(c) = &conv.pixels else {
            panic!()
        };
        assert!(c[0] > 200 && c[1] < 30, "{:?}", &c[..3]);
        let red16 = Image {
            pixels: Pixels::Rgb16([200 << 8, 30 << 8, 30 << 8].repeat(4)),
            ..red.clone()
        };
        let conv16 = Moxcms.to_srgb(&red16).unwrap();
        let Pixels::Rgb16(c16) = &conv16.pixels else {
            panic!()
        };
        assert!((c16[0] >> 8) as i32 - c[0] as i32 <= 2);
        let disp = Moxcms.convert_to(&red, &adobe_rgb_icc().unwrap()).unwrap();
        let Pixels::Rgb8(d) = &disp.pixels else {
            panic!()
        };
        assert!((d[0] as i32 - 200).abs() <= 2);
    }

    /// IMG-009：写真に埋め込まれた ICC が読めない・色の空間が RGB でない時は、無いものとみなし sRGB として扱い、
    /// 知らせを返す（段1設計 決め15・Q1。先例は Chromium の Blink）。バイト列は受け渡し用のために残す。
    /// 画面の ICC が読めない時は画面の ICC が無い時と同じく sRGB へ。
    #[test]
    fn unusable_icc_is_treated_as_srgb_with_notice() {
        let dir = tempdir();
        let gray = moxcms::ColorProfile::new_gray_with_gamma(2.2)
            .encode()
            .unwrap();
        for (name, icc) in [("bad", b"not an icc profile ".repeat(8)), ("gray", gray)] {
            let png = Encoder::encode(
                &pattern(16, 16),
                Format::Png,
                &EncodeSettings::for_delivery(Format::Png).with_icc(Some(icc.clone())),
                None,
            )
            .unwrap();
            let d = Decoder::decode(&write(&dir, &format!("{name}.png"), &png)).unwrap();
            assert_eq!(d.icc_source, IccSource::Unusable, "{name}");
            assert_eq!(d.icc.as_deref(), Some(&icc[..]), "{name}");
            let e = d.color_notice().unwrap();
            assert_eq!((e.category, e.number), (Category::IMG, 9));
            let out = Moxcms.to_srgb(&d).unwrap();
            let (Pixels::Rgb8(a), Pixels::Rgb8(b)) = (&d.pixels, &out.pixels) else {
                panic!()
            };
            assert!(a
                .iter()
                .zip(b)
                .all(|(x, y)| (*x as i32 - *y as i32).abs() <= 2));
        }
        assert!(pattern(2, 2).color_notice().is_none());
        let out = Moxcms
            .convert_to(&pattern(4, 4), b"not a display profile")
            .unwrap();
        assert_eq!(out.color_converted, Some(crate::image::ColorSpace::Srgb));
    }

    #[cfg(feature = "lcms2")]
    #[test]
    fn lcms2_and_moxcms_agree_within_two() {
        let red = Image {
            pixels: Pixels::Rgb8([200, 30, 30, 10, 120, 240].repeat(2)),
            icc: Some(adobe_rgb_icc().unwrap()),
            icc_source: IccSource::Embedded,
            ..pattern(2, 2)
        };
        let a = Moxcms.to_srgb(&red).unwrap();
        let b = crate::color::Lcms2.to_srgb(&red).unwrap();
        let (Pixels::Rgb8(x), Pixels::Rgb8(y)) = (&a.pixels, &b.pixels) else {
            panic!()
        };
        assert!(x
            .iter()
            .zip(y)
            .all(|(p, q)| (*p as i32 - *q as i32).abs() <= 2));
    }
}

pub mod encode {
    use super::*;

    #[test]
    fn settings_follow_spec_tables() {
        let d = EncodeSettings::for_delivery(Format::Jpeg);
        assert_eq!(
            (
                d.jpeg_quality,
                d.chroma_subsampling,
                d.progressive,
                d.webp_lossless
            ),
            (95, false, true, true)
        );
        assert_eq!(EncodeSettings::for_social().jpeg_quality, 92);
    }

    #[test]
    fn jpeg_is_progressive_444_with_icc() {
        let bytes = Encoder::encode(
            &pattern(32, 32),
            Format::Jpeg,
            &delivery(Format::Jpeg),
            None,
        )
        .unwrap();
        // SOF2（段階表示）と APP2 の ICC_PROFILE
        assert!(bytes.windows(2).any(|w| w == [0xFF, 0xC2]));
        assert!(bytes.windows(11).any(|w| w == b"ICC_PROFILE"));
        assert!(crate::metadata::icc_of(&bytes).is_some());
        // 16ビットも 8 に落として書ける
        assert!(Encoder::encode(
            &pattern16(8, 8),
            Format::Jpeg,
            &delivery(Format::Jpeg),
            None
        )
        .is_ok());
    }

    #[test]
    fn png_tiff_webp_keep_icc() {
        for f in [Format::Png, Format::Tiff, Format::WebP] {
            let bytes = Encoder::encode(&pattern(16, 16), f, &delivery(f), None).unwrap();
            let dir = tempdir();
            let d = Decoder::decode(&write(&dir, &format!("i.{}", f.extension()), &bytes)).unwrap();
            assert_eq!(d.icc_source, IccSource::Embedded, "{f:?}");
        }
    }

    /// IMG-007：部品の誤り（JPEG の縦横は 65535 まで。jpeg-encoder の縦横は u16）は検出した所で異常検出として記録し、
    /// IMG-007 を返す（段1設計 決め14）。黙って切り詰めない。
    #[test]
    fn component_failure_is_img_007() {
        let wide = Image::new_rgb8(70_000, 1, vec![0; 70_000 * 3]);
        let e = Encoder::encode(&wide, Format::Jpeg, &delivery(Format::Jpeg), None).unwrap_err();
        assert_eq!((e.category, e.number), (Category::IMG, 7));
    }
}

pub mod metadata {
    use super::*;

    fn with_capture(bytes: &[u8]) -> Vec<u8> {
        let exif = crate::exif::build_with(
            &ExifWrite {
                capture: keep(),
                color_space: Some(1),
                ..Default::default()
            },
            &ExifExtra {
                gps: true,
                serial: Some("SN123".into()),
                owner_name: Some("Owner".into()),
                maker_note: true,
                ..Default::default()
            },
        );
        let xmp = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\"><photoshop:City>Tokyo</photoshop:City></rdf:Description></rdf:RDF></x:xmpmeta>";
        crate::metadata::put(bytes, Some(&exif), Some(xmp)).unwrap()
    }

    /// 撮影情報の除去（第3章 8.4）：3つの容器。
    #[test]
    fn strip_removes_private_fields_and_keeps_date_model_and_icc() {
        for f in [Format::Jpeg, Format::Png, Format::WebP] {
            let bytes =
                with_capture(&Encoder::encode(&pattern(16, 16), f, &delivery(f), None).unwrap());
            let before = crate::metadata::find(&bytes).unwrap();
            assert!(before.xmp.is_some(), "{f:?}");
            let (out, report, capture) =
                Metadata::strip_capture_metadata(&bytes, KeepFields::default()).unwrap();
            for r in [
                Removed::Gps,
                Removed::Serials,
                Removed::OwnerName,
                Removed::MakerNote,
                Removed::PlaceNames,
            ] {
                assert!(report.removed.contains(&r), "{f:?} {r:?}");
            }
            assert_eq!(capture, keep());
            let after = crate::metadata::find(&out).unwrap();
            assert!(after.xmp.is_none(), "{f:?}");
            let e = crate::exif::parse(after.exif.as_deref().unwrap()).unwrap();
            assert!(!e.has_gps && !e.has_serial && !e.has_owner_name && !e.has_maker_note);
            assert_eq!(e.capture, keep());
            assert_eq!(e.orientation, 1);
            assert!(crate::metadata::icc_of(&out).is_some(), "{f:?}");
            let (out2, _, c2) = Metadata::strip_capture_metadata(
                &bytes,
                KeepFields {
                    date_time: false,
                    camera_model: false,
                },
            )
            .unwrap();
            assert_eq!(c2, CaptureFields::default());
            assert!(crate::exif::parse(
                crate::metadata::find(&out2)
                    .unwrap()
                    .exif
                    .as_deref()
                    .unwrap()
            )
            .unwrap()
            .capture
            .make
            .is_none());
        }
    }

    /// 権利の記載と読み戻し（第3章 3.6、8.1 段13）：JPEG・PNG・WebP。
    #[test]
    fn rights_metadata_round_trips_in_three_containers() {
        for f in [Format::Jpeg, Format::Png, Format::WebP] {
            let bytes = Encoder::encode(&pattern(16, 16), f, &delivery(f), None).unwrap();
            let out = Metadata::write_rights_metadata(&bytes, &fields(), &keep()).unwrap();
            let (got, kept) = Metadata::read_rights_metadata(&out).unwrap();
            assert_eq!(got, fields(), "{f:?}");
            assert_eq!(kept.make, keep().make);
            assert_eq!(kept.model, keep().model);
            assert_eq!(
                kept.date_time_original.as_deref(),
                Some("2026-10-02T12:34:56")
            );
            let exif = crate::metadata::find(&out).unwrap().exif.unwrap();
            assert!(crate::exif::has_utf8_artist(&exif), "{f:?}");
            assert!(crate::metadata::icc_of(&out).is_some());
            let dir = tempdir();
            assert!(Decoder::decode(&write(&dir, &format!("r.{}", f.extension()), &out)).is_ok());
        }
    }

    /// TIFF はタグ 700・315・33432（第3章 3.6.1）。
    #[test]
    fn tiff_tags_round_trip() {
        let tags = crate::encode::tiff_tags_of(&fields(), &keep());
        let bytes = Encoder::encode(
            &pattern16(8, 8),
            Format::Tiff,
            &delivery(Format::Tiff),
            Some(&tags),
        )
        .unwrap();
        let (got, kept) = Metadata::read_rights_metadata(&bytes).unwrap();
        assert_eq!(got, fields());
        assert_eq!(kept.make, keep().make);
        let (xmp, artist, copyright) = crate::encode::read_tiff_tags(&bytes).unwrap();
        assert!(xmp.unwrap().contains("xmpRights:WebStatement"));
        assert_eq!(artist.as_deref(), Some("花子"));
        assert_eq!(copyright.as_deref(), Some("© 2026 花子"));
    }

    #[test]
    fn xmp_escapes_and_parses_special_characters() {
        let f = RightsFields {
            dc_title: "a & b <c> \"d\"".into(),
            ..fields()
        };
        let x = crate::xmp::build(&f, &keep());
        assert!(x.contains("a &amp; b &lt;c&gt; &quot;d&quot;"));
        let (p, _) = crate::xmp::parse(&x);
        assert_eq!(p.dc_title, "a & b <c> \"d\"");
        assert_eq!(p.xmp_rights_usage_terms, fields().xmp_rights_usage_terms);
    }
}

pub mod thumbs {
    use super::*;
    use crate::thumbs::Thumbs;

    #[test]
    fn thumbnail_and_preview_are_cached_by_sha256() {
        let dir = tempdir();
        let bytes = Encoder::encode(
            &pattern(1200, 600),
            Format::Png,
            &delivery(Format::Png),
            None,
        )
        .unwrap();
        let p = write(&dir, "photo.png", &bytes);
        let cache = dir.join("thumbs");
        let (img, path) = Thumbs::thumbnail(&p, 512, &cache).unwrap();
        assert_eq!((img.width, img.height), (1024, 512));
        let sha = core_common::hash::hex(&core_common::hash::sha256_file(&p).unwrap());
        assert_eq!(
            path.file_name().unwrap().to_str().unwrap(),
            format!("{sha}.jpg")
        );
        let h = Decoder::probe(&path).unwrap();
        assert_eq!(
            (h.format, h.width, h.height),
            (Some(Format::Jpeg), 1024, 512)
        );
        let prev = Thumbs::preview_jpeg(&p, 600, &cache, None).unwrap();
        assert_eq!(Decoder::probe(&prev).unwrap().width, 600);
        assert_eq!(Thumbs::preview_jpeg(&p, 600, &cache, None).unwrap(), prev);
        let prev2 = Thumbs::preview_jpeg(&p, 600, &cache, Some(&adobe_rgb_icc().unwrap())).unwrap();
        assert_ne!(prev2, prev);
    }

    /// キャッシュを書けない時は書き込みの失敗の正常系（STO-006）で、部品の異常（IMG-007）にしない（実装の監査 R1）。
    #[test]
    fn cache_write_failure_is_sto_006() {
        let dir = tempdir();
        let bytes =
            Encoder::encode(&pattern(64, 32), Format::Png, &delivery(Format::Png), None).unwrap();
        let p = write(&dir, "photo.png", &bytes);
        let not_a_dir = write(&dir, "file", b"x");
        let e = Thumbs::thumbnail(&p, 16, &not_a_dir.join("thumbs")).unwrap_err();
        assert_eq!((e.category, e.number), (Category::STO, 6));
    }
}

pub mod display {
    #[test]
    fn display_icc_does_not_panic() {
        let _ = crate::display_icc::display_icc();
    }
}
