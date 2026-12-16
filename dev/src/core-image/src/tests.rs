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
    core_common::testing::tempdir("image")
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
    use super::*;

    #[test]
    fn display_icc_does_not_panic() {
        let _ = crate::display_icc::display_icc(None);
        let _ = crate::display_icc::display_icc(Some("NO-SUCH-1"));
    }

    /// colord の画面の装置ごとの（`XRANDR_name`、主か、最初の profile のファイル）。`colormgr` の出力は地域の言語で訳される
    /// ので `LANG=C` で読む（段1設計 DI3）。装置の塊は `Object Path:` で始まる。
    #[cfg(target_os = "linux")]
    fn colord_displays() -> Vec<(String, bool, Option<String>)> {
        let out = std::process::Command::new("colormgr")
            .args(["get-devices-by-kind", "display"])
            .env("LANG", "C")
            .output()
            .expect("colormgr が要る（colord）");
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        text.split("Object Path:")
            .skip(1)
            .filter_map(|b| {
                let name = b.lines().find_map(|l| {
                    l.trim_start()
                        .strip_prefix("Metadata:")
                        .and_then(|m| m.trim().strip_prefix("XRANDR_name="))
                        .map(str::to_string)
                })?;
                let lines: Vec<&str> = b.lines().collect();
                let profile = lines
                    .iter()
                    .position(|l| l.trim_start().starts_with("Profile 1:"))
                    .and_then(|i| lines.get(i + 1))
                    .map(|l| l.trim().to_string());
                Some((name, b.contains("OutputPriority=primary"), profile))
            })
            .collect()
    }

    /// 段1設計 決め18・19（第4章 14.3、第13章 5.1 の「Linux の画面の ICC」）：画面のある Linux の機械で、窓の画面の接続口の
    /// 名ごとに、colord がその画面に当てた profile のファイルと同じバイト列を返す。名が無い時と、どの道も知らない名の時は
    /// 主の画面（`OutputPriority=primary`）の profile。CI の runner には画面が無いので `--ignored` で開発機で流す。
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn display_icc_follows_colord_per_output() {
        // バイトの並びは長いので SHA-256 で比べる
        let digest =
            |b: Option<Vec<u8>>| b.map(|b| core_common::hash::hex(&core_common::hash::sha256(&b)));
        let devs = colord_displays();
        assert!(!devs.is_empty(), "colord に画面が無い");
        for (name, _, profile) in &devs {
            let got = crate::display_icc::display_icc(Some(name));
            let expected = profile.as_ref().map(|p| std::fs::read(p).unwrap());
            println!(
                "{name}: {:?} bytes; colord: {profile:?}",
                got.as_ref().map(Vec::len)
            );
            // 変換の色の一致（第13章 5.1）：この画面の profile でも moxcms と LittleCMS 2 の差は1以下
            if let Some(icc) = &got {
                let d = max_diff_against_pillow(&adobe_rgb_icc().unwrap(), icc);
                println!("{name}: moxcms と Pillow（LittleCMS 2）の差の最大 {d}");
                assert!(d <= 1, "{name}: {d}");
            }
            assert_eq!(digest(got), digest(expected), "{name}");
        }
        let primary = devs.iter().find(|d| d.1).expect("colord に主の画面が無い");
        let expected = digest(primary.2.as_ref().map(|p| std::fs::read(p).unwrap()));
        assert_eq!(digest(crate::display_icc::display_icc(None)), expected);
        assert_eq!(
            digest(crate::display_icc::display_icc(Some("NO-SUCH-1"))),
            expected
        );
    }

    /// 第4章 14.3 の Wayland の道を本物の compositor で（段1設計 決め23）：この机（GNOME Shell 50.1 の mutter）は色管理の
    /// 規約を出し、SDR の出力の説明を sRGB の数の形（原色 srgb、転送 gamma22）で返すので、Wayland の道は colord へ落とし、
    /// 各画面の ICC は colord の当てた profile と同じバイト列になる。出力の説明の違う机（出力の ICC を返す、HDR）では赤
    /// （この試験は sRGB の説明の机で流す）。画面のある機械で `--ignored` で流す。
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn display_icc_wayland_on_this_desktop() {
        use crate::display_icc::linux::Wl;
        let digest =
            |b: Option<Vec<u8>>| b.map(|b| core_common::hash::hex(&core_common::hash::sha256(&b)));
        let devs = colord_displays();
        assert!(!devs.is_empty(), "colord に画面が無い");
        for (name, _, profile) in &devs {
            let wl = crate::display_icc::linux::wayland::icc(Some(name));
            println!("{name}: Wayland の道 {wl:?}");
            assert_eq!(wl, Some(Wl::Fallback(true)), "{name}: sRGB の説明の出力");
            let expected = profile.as_ref().map(|p| std::fs::read(p).unwrap());
            assert_eq!(
                digest(crate::display_icc::display_icc(Some(name))),
                digest(expected),
                "{name}"
            );
        }
    }

    /// 段2設計 1：名から番号、番号から X11 の属性の名、colord の装置の選び（純な関数）。
    #[cfg(target_os = "linux")]
    #[test]
    fn display_pick_by_name_and_primary() {
        use crate::display_icc::linux::{by_name, colord_pick, x11_atom, ColordDevice};
        let names = vec![Some("DP-1".to_string()), None, Some("HDMI-1".to_string())];
        assert_eq!(by_name(&names, Some("HDMI-1")), Some(2));
        assert_eq!(by_name(&names, Some("NO-SUCH-1")), None);
        assert_eq!(by_name(&names, None), Some(0));
        assert_eq!(by_name(&[], None), None);
        assert_eq!(x11_atom(0), "_ICC_PROFILE");
        assert_eq!(x11_atom(2), "_ICC_PROFILE_2");
        let dev = |name: &str, primary: bool, profile: Option<&str>| ColordDevice {
            xrandr_name: Some(name.to_string()),
            primary,
            profile: profile.map(str::to_string),
        };
        // 主が並びの2番目でも、名が無ければ主（今までの「並びの最初」ではない）
        let devs = vec![
            dev("HDMI-1", false, Some("h.icc")),
            dev("DP-1", true, Some("d.icc")),
        ];
        assert_eq!(colord_pick(&devs, None), Some(1));
        assert_eq!(colord_pick(&devs, Some("HDMI-1")), Some(0));
        assert_eq!(colord_pick(&devs, Some("NO-SUCH-1")), None);
        // 名の画面に profile が無ければ None（ほかの画面の profile で代えない）
        let devs = vec![dev("DP-1", true, Some("d.icc")), dev("HDMI-1", false, None)];
        assert_eq!(colord_pick(&devs, Some("HDMI-1")), None);
        // 主の印が無ければ最初の装置
        let devs = vec![
            dev("A-1", false, Some("a.icc")),
            dev("B-1", false, Some("b.icc")),
        ];
        assert_eq!(colord_pick(&devs, None), Some(0));
        assert_eq!(colord_pick(&[], None), None);
    }

    /// 第4章 14.3 の道の選び：Wayland の表示に繋がる時は X11 の道を通さない（XWayland を起こさない）。繋がらない時は X11。
    /// 名を知っている道があって ICC が無ければ sRGB（名を使わない道の ICC で代えない）、どの道も知らない名は名を使わずに。
    #[cfg(target_os = "linux")]
    #[test]
    fn display_routes_and_name_fallback() {
        use crate::display_icc::linux::{by, pick, Found, Wl};
        let calls = std::cell::RefCell::new(Vec::<String>::new());
        let log = |what: &str, o: Option<&str>| {
            calls
                .borrow_mut()
                .push(format!("{what}:{}", o.unwrap_or("-")))
        };
        let x11 = |o: Option<&str>| -> Found {
            log("x11", o);
            (Some(b"x11".to_vec()), true)
        };
        let colord = |o: Option<&str>| -> Found {
            log("colord", o);
            (Some(b"colord".to_vec()), true)
        };
        // Wayland に繋がる（規約が無いか出力の説明が sRGB で、名の出力はある）：X11 を通さず colord
        let wayland = |o: Option<&str>| -> Option<Wl> {
            log("wayland", o);
            Some(Wl::Fallback(o.is_some()))
        };
        assert_eq!(
            by(Some("DP-1"), &wayland, &x11, &colord).0,
            Some(b"colord".to_vec())
        );
        assert_eq!(*calls.borrow(), ["wayland:DP-1", "colord:DP-1"]);
        // compositor が出力の色を変える（出力の説明が ICC か sRGB でない）：sRGB のまま。colord も X11 も通さない（決め23）
        calls.borrow_mut().clear();
        let managed = |o: Option<&str>| -> Option<Wl> {
            log("wayland", o);
            Some(Wl::Managed)
        };
        assert_eq!(by(Some("DP-1"), &managed, &x11, &colord), (None, true));
        assert_eq!(*calls.borrow(), ["wayland:DP-1"]);
        assert_eq!(
            pick(Some("DP-1"), &|o| by(o, &managed, &x11, &colord)),
            None
        );
        // Wayland に繋がらない：X11 の道
        calls.borrow_mut().clear();
        let no_wayland = |o: Option<&str>| -> Option<Wl> {
            log("wayland", o);
            None
        };
        assert_eq!(
            by(Some("DP-1"), &no_wayland, &x11, &colord).0,
            Some(b"x11".to_vec())
        );
        assert_eq!(*calls.borrow(), ["wayland:DP-1", "x11:DP-1"]);
        // 名の扱い
        let primary = Some(b"primary".to_vec());
        let known_without_icc = |o: Option<&str>| -> Found {
            match o {
                Some(_) => (None, true),
                None => (Some(b"primary".to_vec()), false),
            }
        };
        assert_eq!(pick(Some("HDMI-1"), &known_without_icc), None);
        assert_eq!(pick(None, &known_without_icc), primary);
        let unknown_name = |o: Option<&str>| -> Found {
            match o {
                Some(_) => (None, false),
                None => (Some(b"primary".to_vec()), false),
            }
        };
        assert_eq!(pick(Some("NO-SUCH-1"), &unknown_name), primary);
    }

    /// 一般の道具の Python（試験の設計書 04 の E-10。`NRSD_TOOLS_PYTHON`、無ければ `python3`）。
    fn tools_python() -> String {
        std::env::var("NRSD_TOOLS_PYTHON").unwrap_or_else(|_| "python3".to_string())
    }

    /// Pillow の ImageCms（LittleCMS 2）で、8ビットの RGB の並びを元の ICC から先の ICC へ（知覚的）。
    const PILLOW_CONVERT: &str = r#"
import sys
from PIL import Image, ImageCms
w, h, src, dst, raw, flags = int(sys.argv[1]), int(sys.argv[2]), sys.argv[3], sys.argv[4], sys.argv[5], int(sys.argv[6])
im = Image.frombytes('RGB', (w, h), open(raw, 'rb').read())
out = ImageCms.profileToProfile(im, ImageCms.ImageCmsProfile(src), ImageCms.ImageCmsProfile(dst), renderingIntent=0, outputMode='RGB', flags=flags)
sys.stdout.buffer.write(out.tobytes())
"#;

    /// プレビューの変換（`convert_to`、moxcms）と、Pillow の ImageCms（LittleCMS 2）の同じ変換の差の最大（6段の値の全部の
    /// 組み合わせ）。LittleCMS は最適化を切る（`cmsFLAGS_NOOPTIMIZE`＝0x0100。全精度の道）：既定の8ビットの最適化は、純粋な
    /// 冪の曲線の0の近くでそれ自身がずれる（この機械の HDMI-1 の profile で、Adobe RGB の (40,40,0) の青は float64 の
    /// 計算で 1.596、既定の LittleCMS は 0。段1設計 決め20）。
    fn max_diff_against_pillow(src_icc: &[u8], dst_icc: &[u8]) -> i32 {
        let px = grid(&[0u8, 40, 100, 160, 220, 255]);
        let w = (px.len() / 3) as u32;
        let img = Image {
            pixels: Pixels::Rgb8(px.clone()),
            icc: Some(src_icc.to_vec()),
            icc_source: IccSource::Embedded,
            ..pattern(w, 1)
        };
        let ours = Moxcms.convert_to(&img, dst_icc).unwrap();
        let Pixels::Rgb8(ours) = ours.pixels else {
            panic!("8ビットの並びのまま");
        };
        let theirs = pillow_rgb8(src_icc, dst_icc, &px);
        assert_eq!(theirs.len(), ours.len());
        ours.iter()
            .zip(&theirs)
            .map(|(a, b)| (*a as i32 - *b as i32).abs())
            .max()
            .unwrap()
    }

    /// 値の段の全部の組み合わせ（RGB の8ビットの並び）。
    fn grid(levels: &[u8]) -> Vec<u8> {
        let mut px = Vec::new();
        for &r in levels {
            for &g in levels {
                for &b in levels {
                    px.extend([r, g, b]);
                }
            }
        }
        px
    }

    /// Pillow の ImageCms（LittleCMS 2。最適化なし）で、8ビットの並びを `src_icc` から `dst_icc` へ変えた値。
    fn pillow_rgb8(src_icc: &[u8], dst_icc: &[u8], px: &[u8]) -> Vec<u8> {
        let w = (px.len() / 3) as u32;
        let dir = tempdir();
        let (src, dst, raw) = (
            dir.join("src.icc"),
            dir.join("dst.icc"),
            dir.join("raw.bin"),
        );
        std::fs::write(&src, src_icc).unwrap();
        std::fs::write(&dst, dst_icc).unwrap();
        std::fs::write(&raw, px).unwrap();
        let out = std::process::Command::new(tools_python())
            .arg("-I")
            .arg("-c")
            .arg(PILLOW_CONVERT)
            .arg(w.to_string())
            .arg("1")
            .args([&src, &dst, &raw])
            .arg("256")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    /// sRGB の8ビットの値 → CIE Lab（D65。sRGB の白）。IEC 61966-2-1 の曲線と行列。
    fn srgb8_to_lab(c: &[u8]) -> [f64; 3] {
        let lin = |v: u8| {
            let x = v as f64 / 255.0;
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
        let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
        let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
        let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
        let e = (6.0f64 / 29.0).powi(3);
        let f = |t: f64| {
            if t > e {
                t.cbrt()
            } else {
                t / (3.0 * (6.0f64 / 29.0).powi(2)) + 4.0 / 29.0
            }
        };
        let (fx, fy, fz) = (f(x / 0.95047), f(y), f(z / 1.08883));
        [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
    }

    /// CIEDE2000（Sharma・Wu・Dalal 2005 の式。kL＝kC＝kH＝1）。
    fn delta_e_2000(p: [f64; 3], q: [f64; 3]) -> f64 {
        let (l1, a1, b1) = (p[0], p[1], p[2]);
        let (l2, a2, b2) = (q[0], q[1], q[2]);
        let p7 = |x: f64| x.powi(7);
        let c_bar = ((a1 * a1 + b1 * b1).sqrt() + (a2 * a2 + b2 * b2).sqrt()) / 2.0;
        let g = 0.5 * (1.0 - (p7(c_bar) / (p7(c_bar) + p7(25.0))).sqrt());
        let (a1p, a2p) = ((1.0 + g) * a1, (1.0 + g) * a2);
        let (c1p, c2p) = ((a1p * a1p + b1 * b1).sqrt(), (a2p * a2p + b2 * b2).sqrt());
        let hue = |b: f64, a: f64| {
            if a == 0.0 && b == 0.0 {
                0.0
            } else {
                b.atan2(a).to_degrees().rem_euclid(360.0)
            }
        };
        let (h1p, h2p) = (hue(b1, a1p), hue(b2, a2p));
        let dlp = l2 - l1;
        let dcp = c2p - c1p;
        let dhp = if c1p * c2p == 0.0 {
            0.0
        } else if (h2p - h1p).abs() <= 180.0 {
            h2p - h1p
        } else if h2p - h1p > 180.0 {
            h2p - h1p - 360.0
        } else {
            h2p - h1p + 360.0
        };
        let d_hp = 2.0 * (c1p * c2p).sqrt() * (dhp.to_radians() / 2.0).sin();
        let lbp = (l1 + l2) / 2.0;
        let cbp = (c1p + c2p) / 2.0;
        let hbp = if c1p * c2p == 0.0 {
            h1p + h2p
        } else if (h1p - h2p).abs() <= 180.0 {
            (h1p + h2p) / 2.0
        } else if h1p + h2p < 360.0 {
            (h1p + h2p + 360.0) / 2.0
        } else {
            (h1p + h2p - 360.0) / 2.0
        };
        let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
            + 0.24 * (2.0 * hbp).to_radians().cos()
            + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
            - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
        let dtheta = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
        let rc = 2.0 * (p7(cbp) / (p7(cbp) + p7(25.0))).sqrt();
        let sl = 1.0 + 0.015 * (lbp - 50.0).powi(2) / (20.0 + (lbp - 50.0).powi(2)).sqrt();
        let sc = 1.0 + 0.045 * cbp;
        let sh = 1.0 + 0.015 * cbp * t;
        let rt = -(2.0 * dtheta).to_radians().sin() * rc;
        ((dlp / sl).powi(2)
            + (dcp / sc).powi(2)
            + (d_hp / sh).powi(2)
            + rt * (dcp / sc) * (d_hp / sh))
            .sqrt()
    }

    /// 第4章 14.1 の SNS 用の sRGB への変換（段1設計 決め24）：Adobe RGB と Display P3 の値の格子（9段の3乗）を、製品の
    /// moxcms と、一般の道具（Pillow の ImageCms＝LittleCMS 2。最適化なし）で sRGB へ変えた2つの出力の色差 ΔE2000 の最大が
    /// 1未満。ΔE2000 の式は Sharma・Wu・Dalal（2005）の検査の値（表1の1行目と17行目）で確かめる。
    #[test]
    fn srgb_conversion_matches_lcms2_within_delta_e_1() {
        let de = delta_e_2000([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485]);
        assert!((de - 2.0425).abs() < 1e-4, "{de}");
        let de = delta_e_2000([50.0, 2.5, 0.0], [73.0, 25.0, -18.0]);
        assert!((de - 27.1492).abs() < 1e-4, "{de}");
        let p3 = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        let px = grid(&[0u8, 32, 64, 96, 128, 160, 192, 224, 255]);
        let w = (px.len() / 3) as u32;
        for (src, what) in [(adobe_rgb_icc().unwrap(), "Adobe RGB"), (p3, "Display P3")] {
            let img = Image {
                pixels: Pixels::Rgb8(px.clone()),
                icc: Some(src.clone()),
                icc_source: IccSource::Embedded,
                ..pattern(w, 1)
            };
            let Pixels::Rgb8(ours) = Moxcms.to_srgb(&img).unwrap().pixels else {
                panic!("8ビットの並びのまま");
            };
            let theirs = pillow_rgb8(&src, &srgb_icc().unwrap(), &px);
            assert_eq!(theirs.len(), ours.len());
            let (worst, at) = ours
                .chunks(3)
                .zip(theirs.chunks(3))
                .zip(px.chunks(3))
                .map(|((a, b), s)| (delta_e_2000(srgb8_to_lab(a), srgb8_to_lab(b)), s))
                .fold(
                    (0.0f64, &px[0..3]),
                    |m, (d, s)| if d > m.0 { (d, s) } else { m },
                );
            assert!(
                worst < 1.0,
                "{what}：ΔE2000 の最大 {worst:.3}（元の値 {at:?}）"
            );
        }
    }

    /// 第13章 5.1 の「変換したプレビューの色の一致」：画面の ICC への変換（moxcms）は、一般の道具（Pillow の ImageCms＝
    /// LittleCMS 2。darktable・GIMP と同じ CMS）で同じ元から同じ profile へ変えた値と1以内で合う。0の近くが直線の曲線
    /// （Display P3）と、純粋な冪の曲線（Adobe RGB。colord が EDID から作る画面の profile と同じ形）の2つ。
    #[test]
    fn display_conversion_matches_lcms2_via_pillow() {
        let p3 = moxcms::ColorProfile::new_display_p3().encode().unwrap();
        for (src, dst, what) in [
            (adobe_rgb_icc().unwrap(), p3, "Adobe RGB から Display P3"),
            (
                srgb_icc().unwrap(),
                adobe_rgb_icc().unwrap(),
                "sRGB から Adobe RGB",
            ),
        ] {
            let d = max_diff_against_pillow(&src, &dst);
            assert!(d <= 1, "{what}：moxcms と LittleCMS 2 の差の最大 {d}");
        }
    }

    /// 試験が立てた Xvfb（Drop で止める。CLAUDE.local.md 8.6 の 2026-10-14）。
    #[cfg(target_os = "linux")]
    struct Xvfb(std::process::Child, String);

    #[cfg(target_os = "linux")]
    impl Drop for Xvfb {
        fn drop(&mut self) {
            // SIGTERM で止める（Xvfb が表示の socket と錠のファイルを片付ける。`Child::kill` の SIGKILL では残る）
            let _ = std::process::Command::new("kill")
                .arg(self.0.id().to_string())
                .status();
            let _ = self.0.wait();
        }
    }

    #[cfg(target_os = "linux")]
    fn xvfb() -> Xvfb {
        let n = (90..100)
            .find(|n| {
                !std::path::Path::new(&format!("/tmp/.X11-unix/X{n}")).exists()
                    && !std::path::Path::new(&format!("/tmp/.X{n}-lock")).exists()
            })
            .expect("空いた表示の番号が無い");
        // `-noreset`：最後の接続が閉じても作り直さない（作り直すと root の属性が消える）
        let child = std::process::Command::new("Xvfb")
            .args([
                &format!(":{n}"),
                "-screen",
                "0",
                "640x480x24",
                "-nolisten",
                "tcp",
                "-noreset",
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .expect("Xvfb が要る");
        let x = Xvfb(child, format!(":{n}"));
        let sock = format!("/tmp/.X11-unix/X{n}");
        for _ in 0..100 {
            if std::path::Path::new(&sock).exists() {
                return x;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("Xvfb が立たない");
    }

    /// 第4章 14.3 の X11 の道：試験の X サーバー（Xvfb。RandR の画面は `screen` の1つ）の root の `_ICC_PROFILE` を、型を
    /// 問わずに読む（型 STRING で置く）。`_ICC_PROFILE_1` は番号1の画面の物で、0番目の `screen` には使わない。知らない名は
    /// 知らないと答える（名を使わない道へ落とすため）。Xvfb の要る機械で `--ignored` で流す。
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn display_icc_x11_reads_root_property_on_xvfb() {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
        use x11rb::wrapper::ConnectionExt as _;
        let x = xvfb();
        {
            let (conn, screen) = x11rb::connect(Some(&x.1)).unwrap();
            let root = conn.setup().roots[screen].root;
            for (name, value) in [
                ("_ICC_PROFILE", &b"icc-of-screen-0"[..]),
                ("_ICC_PROFILE_1", b"icc-of-screen-1"),
            ] {
                let atom = conn
                    .intern_atom(false, name.as_bytes())
                    .unwrap()
                    .reply()
                    .unwrap()
                    .atom;
                conn.change_property8(PropMode::REPLACE, root, atom, AtomEnum::STRING, value)
                    .unwrap();
            }
            conn.sync().unwrap();
        }
        use crate::display_icc::linux::x11::icc;
        assert_eq!(
            icc(Some(&x.1), Some("screen")),
            (Some(b"icc-of-screen-0".to_vec()), true)
        );
        assert_eq!(icc(Some(&x.1), Some("NO-SUCH-1")), (None, false));
        assert_eq!(
            icc(Some(&x.1), None),
            (Some(b"icc-of-screen-0".to_vec()), false)
        );
    }

    /// Wayland の色管理（wp_color_management_v1）の受け手を、試験の中の偽の compositor（wayland-server）と socketpair で
    /// 繋いで試す（段1設計 決め22・23）。出力の説明が ICC か sRGB でない数の形（HDR の BT.2020・PQ）なら compositor が
    /// 変える（`Managed`）。sRGB の数の形（mutter の SDR の出力の形）、説明が取れない（failed）、色管理の物が無い時は
    /// colord へ落とす。知らない名は名を知らない答え、名なしは最初の出力。
    #[cfg(target_os = "linux")]
    #[test]
    fn display_icc_wayland_decides_who_converts() {
        use crate::display_icc::linux::Wl;
        use fake_wayland::{with_fake, Desc, Fake};
        use wayland_protocols::wp::color_management::v1::server::wp_color_manager_v1::{
            Primaries, TransferFunction,
        };
        let dir = super::tempdir();
        let srgb = || Desc::Params(Primaries::Srgb, TransferFunction::Gamma22);
        let hdr = || Desc::Params(Primaries::Bt2020, TransferFunction::St2084Pq);
        let icc = || Desc::Icc(b"icc-of-HDMI-1".to_vec());
        let fake = |manager, outputs: Vec<(&'static str, Desc)>| Fake::new(&dir, outputs, manager);
        assert_eq!(
            with_fake(
                fake(true, vec![("DP-1", srgb()), ("HDMI-1", icc())]),
                Some("HDMI-1")
            ),
            Some(Wl::Managed)
        );
        assert_eq!(
            with_fake(
                fake(true, vec![("DP-1", srgb()), ("HDMI-1", hdr())]),
                Some("HDMI-1")
            ),
            Some(Wl::Managed)
        );
        assert_eq!(
            with_fake(
                fake(true, vec![("DP-1", srgb()), ("HDMI-1", icc())]),
                Some("DP-1")
            ),
            Some(Wl::Fallback(true))
        );
        assert_eq!(
            with_fake(fake(true, vec![("DP-1", srgb()), ("HDMI-1", icc())]), None),
            Some(Wl::Fallback(false))
        );
        assert_eq!(
            with_fake(fake(true, vec![("DP-1", hdr())]), None),
            Some(Wl::Managed)
        );
        assert_eq!(
            with_fake(fake(true, vec![("DP-1", srgb())]), Some("NO-SUCH-1")),
            Some(Wl::Fallback(false))
        );
        assert_eq!(
            with_fake(fake(false, vec![("DP-1", hdr())]), Some("DP-1")),
            Some(Wl::Fallback(true))
        );
        assert_eq!(
            with_fake(fake(true, vec![("DP-1", Desc::Fail)]), Some("DP-1")),
            Some(Wl::Fallback(true))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(target_os = "linux")]
    mod fake_wayland {
        use std::io::{Seek, SeekFrom, Write};
        use std::os::fd::AsFd;
        use std::os::unix::net::UnixStream;
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        use wayland_protocols::wp::color_management::v1::server::{
            wp_color_management_output_v1::{self, WpColorManagementOutputV1},
            wp_color_manager_v1::{self, Primaries, TransferFunction, WpColorManagerV1},
            wp_image_description_info_v1::{self, WpImageDescriptionInfoV1},
            wp_image_description_v1::{self, WpImageDescriptionV1},
        };
        use wayland_server::protocol::wl_output::{self, WlOutput};
        use wayland_server::{
            Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource,
        };

        /// 出力の像の説明：ICC（書いた fd の位置を戻さずに送る）、名の付いた原色と転送の関数、failed。
        pub(super) enum Desc {
            Icc(Vec<u8>),
            Params(Primaries, TransferFunction),
            Fail,
        }

        /// 偽の compositor の状態：出力（名と説明）と、色管理の物を出すか。送った fd の元のファイルは終わりまで持つ。情報の
        /// 物への送り（`done` は壊す印の事件）は頼みの受けの後に回す（wayland-server は受けの中で壊れた新しい物に値を
        /// 置けずに落ちる。wayland-backend 0.3.17 の common_poll.rs 284行）。
        pub(super) struct Fake {
            outputs: Vec<(&'static str, Desc)>,
            manager: bool,
            dir: PathBuf,
            sent: Vec<std::fs::File>,
            infos: Vec<(WpImageDescriptionInfoV1, usize)>,
        }

        impl Fake {
            pub(super) fn new(
                dir: &Path,
                outputs: Vec<(&'static str, Desc)>,
                manager: bool,
            ) -> Fake {
                Fake {
                    outputs,
                    manager,
                    dir: dir.to_path_buf(),
                    sent: Vec::new(),
                    infos: Vec::new(),
                }
            }

            /// 受けの後：説明を送り、`done` で終える。ICC は書いたファイルを読むだけで開き、位置を終わりに置いて送る。
            fn send_infos(&mut self) {
                for (info, i) in std::mem::take(&mut self.infos) {
                    match &self.outputs[i].1 {
                        Desc::Icc(icc) => {
                            let path = self.dir.join(format!("icc-{i}-{}", self.sent.len()));
                            std::fs::File::create(&path)
                                .unwrap()
                                .write_all(icc)
                                .unwrap();
                            let mut ro = std::fs::File::open(&path).unwrap();
                            ro.seek(SeekFrom::End(0)).unwrap();
                            info.icc_file(ro.as_fd(), icc.len() as u32);
                            self.sent.push(ro);
                        }
                        Desc::Params(p, t) => {
                            info.primaries_named(*p);
                            info.tf_named(*t);
                        }
                        Desc::Fail => {}
                    }
                    info.done();
                }
            }
        }

        struct NoData;
        impl wayland_server::backend::ClientData for NoData {}

        /// 偽を裏の糸で回し、受け手（`icc_with`）を socketpair の向こうで呼ぶ。
        pub(super) fn with_fake(
            fake: Fake,
            output: Option<&str>,
        ) -> Option<crate::display_icc::linux::Wl> {
            let (srv, cli) = UnixStream::pair().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let th = {
                let stop = stop.clone();
                std::thread::spawn(move || {
                    let mut display = Display::<Fake>::new().unwrap();
                    let mut dh = display.handle();
                    for i in 0..fake.outputs.len() {
                        dh.create_global::<Fake, WlOutput, usize>(4, i);
                    }
                    if fake.manager {
                        dh.create_global::<Fake, WpColorManagerV1, ()>(1, ());
                    }
                    dh.insert_client(srv, Arc::new(NoData)).unwrap();
                    let mut st = fake;
                    while !stop.load(Ordering::Relaxed) {
                        let _ = display.dispatch_clients(&mut st);
                        st.send_infos();
                        let _ = display.flush_clients();
                        std::thread::sleep(std::time::Duration::from_millis(1));
                    }
                })
            };
            let conn = wayland_client::Connection::from_socket(cli).unwrap();
            let got = crate::display_icc::linux::wayland::icc_with(conn, output);
            stop.store(true, Ordering::Relaxed);
            th.join().unwrap();
            got
        }

        impl GlobalDispatch<WlOutput, usize> for Fake {
            fn bind(
                st: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                res: New<WlOutput>,
                i: &usize,
                di: &mut DataInit<'_, Self>,
            ) {
                let out = di.init(res, *i);
                if out.version() >= 4 {
                    out.name(st.outputs[*i].0.to_string());
                }
                if out.version() >= 2 {
                    out.done();
                }
            }
        }
        impl Dispatch<WlOutput, usize> for Fake {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &WlOutput,
                _: wl_output::Request,
                _: &usize,
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
        impl GlobalDispatch<WpColorManagerV1, ()> for Fake {
            fn bind(
                _: &mut Self,
                _: &DisplayHandle,
                _: &Client,
                res: New<WpColorManagerV1>,
                _: &(),
                di: &mut DataInit<'_, Self>,
            ) {
                di.init(res, ()).done();
            }
        }
        impl Dispatch<WpColorManagerV1, ()> for Fake {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &WpColorManagerV1,
                req: wp_color_manager_v1::Request,
                _: &(),
                _: &DisplayHandle,
                di: &mut DataInit<'_, Self>,
            ) {
                if let wp_color_manager_v1::Request::GetOutput { id, output } = req {
                    let i = *output.data::<usize>().expect("出力の番号");
                    di.init(id, i);
                }
            }
        }
        impl Dispatch<WpColorManagementOutputV1, usize> for Fake {
            fn request(
                st: &mut Self,
                _: &Client,
                _: &WpColorManagementOutputV1,
                req: wp_color_management_output_v1::Request,
                i: &usize,
                _: &DisplayHandle,
                di: &mut DataInit<'_, Self>,
            ) {
                if let wp_color_management_output_v1::Request::GetImageDescription {
                    image_description,
                } = req
                {
                    let d = di.init(image_description, *i);
                    if matches!(st.outputs[*i].1, Desc::Fail) {
                        d.failed(wp_image_description_v1::Cause::Unsupported, "fake".into());
                    } else {
                        d.ready(1);
                    }
                }
            }
        }
        impl Dispatch<WpImageDescriptionV1, usize> for Fake {
            fn request(
                st: &mut Self,
                _: &Client,
                _: &WpImageDescriptionV1,
                req: wp_image_description_v1::Request,
                i: &usize,
                _: &DisplayHandle,
                di: &mut DataInit<'_, Self>,
            ) {
                if let wp_image_description_v1::Request::GetInformation { information } = req {
                    let info = di.init(information, ());
                    st.infos.push((info, *i));
                }
            }
        }
        impl Dispatch<WpImageDescriptionInfoV1, ()> for Fake {
            fn request(
                _: &mut Self,
                _: &Client,
                _: &WpImageDescriptionInfoV1,
                _: wp_image_description_info_v1::Request,
                _: &(),
                _: &DisplayHandle,
                _: &mut DataInit<'_, Self>,
            ) {
            }
        }
    }

    /// 第4章 14.3 の X11 の2つ目の画面（段1設計 決め21）：Xvfb の出力 `screen` を主にし、RandR 1.5 の利用者の画面
    /// `SECOND` を足す。`RRGetMonitors` の並びは主、利用者の画面、CRTC の画面の順（xserver の randr/rrmonitor.c）なので
    /// `SECOND` は番号1で、`_ICC_PROFILE_1` を読む。Xvfb の要る機械で `--ignored` で流す。
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore]
    fn display_icc_x11_second_monitor_on_xvfb() {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::randr::{ConnectionExt as _, MonitorInfo};
        use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _, PropMode};
        use x11rb::wrapper::ConnectionExt as _;
        let x = xvfb();
        {
            let (conn, screen) = x11rb::connect(Some(&x.1)).unwrap();
            let root = conn.setup().roots[screen].root;
            conn.randr_query_version(1, 5).unwrap().reply().unwrap();
            let res = conn
                .randr_get_screen_resources(root)
                .unwrap()
                .reply()
                .unwrap();
            let out = res
                .outputs
                .iter()
                .copied()
                .find(|o| {
                    conn.randr_get_output_info(*o, res.config_timestamp)
                        .unwrap()
                        .reply()
                        .unwrap()
                        .name
                        == b"screen"
                })
                .expect("Xvfb の出力 screen");
            conn.randr_set_output_primary(root, out)
                .unwrap()
                .check()
                .unwrap();
            let name = conn
                .intern_atom(false, b"SECOND")
                .unwrap()
                .reply()
                .unwrap()
                .atom;
            conn.randr_set_monitor(
                root,
                MonitorInfo {
                    name,
                    primary: false,
                    automatic: false,
                    x: 0,
                    y: 0,
                    width: 320,
                    height: 240,
                    width_in_millimeters: 80,
                    height_in_millimeters: 60,
                    outputs: vec![],
                },
            )
            .unwrap()
            .check()
            .unwrap();
            let names: Vec<Vec<u8>> = conn
                .randr_get_monitors(root, true)
                .unwrap()
                .reply()
                .unwrap()
                .monitors
                .iter()
                .map(|m| conn.get_atom_name(m.name).unwrap().reply().unwrap().name)
                .collect();
            assert_eq!(names, vec![b"screen".to_vec(), b"SECOND".to_vec()]);
            for (prop, value) in [
                ("_ICC_PROFILE", &b"icc-of-screen-0"[..]),
                ("_ICC_PROFILE_1", b"icc-of-screen-1"),
            ] {
                let atom = conn
                    .intern_atom(false, prop.as_bytes())
                    .unwrap()
                    .reply()
                    .unwrap()
                    .atom;
                conn.change_property8(PropMode::REPLACE, root, atom, AtomEnum::STRING, value)
                    .unwrap();
            }
            conn.sync().unwrap();
        }
        use crate::display_icc::linux::x11::icc;
        assert_eq!(
            icc(Some(&x.1), Some("SECOND")),
            (Some(b"icc-of-screen-1".to_vec()), true)
        );
        assert_eq!(
            icc(Some(&x.1), Some("screen")),
            (Some(b"icc-of-screen-0".to_vec()), true)
        );
    }
}
