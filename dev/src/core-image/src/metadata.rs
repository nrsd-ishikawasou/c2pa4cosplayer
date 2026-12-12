// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-066〜B-068：撮影情報の除去と権利の記載の区画（第3章 3.6.1、8.4）。JPEG・PNG・WebP は img-parts、TIFF は encode のタグ。

use core_common::error::Event;
use img_parts::jpeg::{markers, Jpeg, JpegSegment};
use img_parts::png::{Png, PngChunk};
use img_parts::riff::{RiffChunk, RiffContent};
use img_parts::webp::{WebP, CHUNK_XMP};
use img_parts::{Bytes, ImageEXIF, ImageICC};

use crate::exif::{self, CaptureFields, ExifWrite};
use crate::header::Format;
use crate::xmp::{self, RightsFields};
use crate::{component_fault, img};

const WHAT: &str = "segment write";

const XMP_NS: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const EXIF_HEAD: &[u8] = b"Exif\0\0";
const PNG_XMP_KEY: &[u8] = b"XML:com.adobe.xmp\0";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removed {
    Gps,
    PlaceNames,
    Serials,
    OwnerName,
    MakerNote,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripReport {
    pub removed: Vec<Removed>,
}

/// 残す項目（第3章 8.4。利用者が切れる）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeepFields {
    pub date_time: bool,
    pub camera_model: bool,
}

impl Default for KeepFields {
    fn default() -> Self {
        KeepFields {
            date_time: true,
            camera_model: true,
        }
    }
}

fn detect(bytes: &[u8]) -> Result<Format, Event> {
    match bytes {
        [0xFF, 0xD8, ..] => Ok(Format::Jpeg),
        [0x89, b'P', b'N', b'G', ..] => Ok(Format::Png),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Ok(Format::WebP),
        [b'I', b'I', 0x2a, 0x00, ..] | [b'M', b'M', 0x00, 0x2a, ..] => Ok(Format::Tiff),
        _ => Err(img(5)),
    }
}

/// 容器の中の EXIF（TIFF の形）と XMP（文字列）。
pub struct Found {
    pub exif: Option<Vec<u8>>,
    pub xmp: Option<String>,
    pub iptc: bool,
}

fn jpeg_find(j: &Jpeg) -> Found {
    let mut f = Found {
        exif: j.exif().map(|b| b.to_vec()),
        xmp: None,
        iptc: false,
    };
    for s in j.segments() {
        if s.marker() == markers::APP1 && s.contents().starts_with(XMP_NS) {
            f.xmp = Some(String::from_utf8_lossy(&s.contents()[XMP_NS.len()..]).into_owned());
        }
        if s.marker() == markers::APP13 {
            f.iptc = true;
        }
    }
    f
}

fn png_find(p: &Png) -> Found {
    let mut f = Found {
        exif: p.exif().map(|b| b.to_vec()),
        xmp: None,
        iptc: false,
    };
    for c in p.chunks() {
        if &c.kind() == b"iTXt" && c.contents().starts_with(PNG_XMP_KEY) {
            // keyword\0 compression(1) method(1) lang\0 translated\0 text
            let rest = &c.contents()[PNG_XMP_KEY.len() + 2..];
            let mut it = rest.splitn(3, |b| *b == 0);
            let _lang = it.next();
            let _translated = it.next();
            if let Some(text) = it.next() {
                f.xmp = Some(String::from_utf8_lossy(text).into_owned());
            }
        }
    }
    f
}

fn webp_find(w: &WebP) -> Found {
    let xmp = w.chunk_by_id(CHUNK_XMP).and_then(|c| {
        c.content()
            .data()
            .map(|d| String::from_utf8_lossy(d).into_owned())
    });
    Found {
        exif: w.exif().map(|b| b.to_vec()),
        xmp,
        iptc: false,
    }
}

pub fn find(bytes: &[u8]) -> Result<Found, Event> {
    match detect(bytes)? {
        Format::Jpeg => Ok(jpeg_find(
            &Jpeg::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?,
        )),
        Format::Png => Ok(png_find(
            &Png::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?,
        )),
        Format::WebP => Ok(webp_find(
            &WebP::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?,
        )),
        Format::Tiff => {
            let (xmp, _, _) = crate::encode::read_tiff_tags(bytes)?;
            Ok(Found {
                exif: Some(bytes.to_vec()),
                xmp,
                iptc: false,
            })
        }
    }
}

fn report_of(found: &Found) -> StripReport {
    let mut r = StripReport::default();
    if let Some(e) = found.exif.as_deref().and_then(exif::parse) {
        if e.has_gps {
            r.removed.push(Removed::Gps);
        }
        if e.has_serial {
            r.removed.push(Removed::Serials);
        }
        if e.has_owner_name {
            r.removed.push(Removed::OwnerName);
        }
        if e.has_maker_note {
            r.removed.push(Removed::MakerNote);
        }
    }
    if found.iptc
        || found
            .xmp
            .as_deref()
            .map(xmp::has_place_names)
            .unwrap_or(false)
    {
        r.removed.push(Removed::PlaceNames);
    }
    r
}

fn kept(found: &Found, keep: KeepFields) -> CaptureFields {
    let c = found
        .exif
        .as_deref()
        .and_then(exif::parse)
        .map(|e| e.capture)
        .unwrap_or_default();
    CaptureFields {
        date_time_original: if keep.date_time {
            c.date_time_original
        } else {
            None
        },
        make: if keep.camera_model { c.make } else { None },
        model: if keep.camera_model { c.model } else { None },
    }
}

/// 容器に EXIF と XMP を置き直す（既存の EXIF・XMP・IPTC は外す。ICC は保つ）。
pub(crate) fn put(
    bytes: &[u8],
    exif_tiff: Option<&[u8]>,
    xmp_text: Option<&str>,
) -> Result<Vec<u8>, Event> {
    match detect(bytes)? {
        Format::Jpeg => {
            let mut j = Jpeg::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?;
            j.segments_mut().retain(|s| {
                !(s.marker() == markers::APP13
                    || (s.marker() == markers::APP1
                        && (s.contents().starts_with(XMP_NS)
                            || s.contents().starts_with(EXIF_HEAD))))
            });
            if let Some(e) = exif_tiff {
                j.set_exif(Some(Bytes::copy_from_slice(e)));
            }
            if let Some(x) = xmp_text {
                let mut c = XMP_NS.to_vec();
                c.extend_from_slice(x.as_bytes());
                // SOI の直後（APP0・EXIF の後、画像の前）
                let pos = j
                    .segments()
                    .iter()
                    .position(|s| !matches!(s.marker(), markers::APP0 | markers::APP1))
                    .unwrap_or(j.segments().len());
                j.segments_mut().insert(
                    pos,
                    JpegSegment::new_with_contents(markers::APP1, Bytes::from(c)),
                );
            }
            let mut out = Vec::new();
            j.encoder()
                .write_to(&mut out)
                .map_err(|_| component_fault(WHAT))?;
            Ok(out)
        }
        Format::Png => {
            let mut p = Png::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?;
            p.chunks_mut().retain(|c| {
                !(&c.kind() == b"eXIf"
                    || (matches!(&c.kind(), b"iTXt" | b"tEXt" | b"zTXt")
                        && c.contents().starts_with(PNG_XMP_KEY)))
            });
            if let Some(e) = exif_tiff {
                p.set_exif(Some(Bytes::copy_from_slice(e)));
            }
            if let Some(x) = xmp_text {
                let mut c = PNG_XMP_KEY.to_vec();
                c.extend_from_slice(&[0, 0]); // 圧縮なし
                c.extend_from_slice(b"\0\0"); // 言語・訳した鍵
                c.extend_from_slice(x.as_bytes());
                let pos = p
                    .chunks()
                    .iter()
                    .position(|c| &c.kind() == b"IDAT")
                    .unwrap_or(1);
                p.chunks_mut()
                    .insert(pos, PngChunk::new(*b"iTXt", Bytes::from(c)));
            }
            let mut out = Vec::new();
            p.encoder()
                .write_to(&mut out)
                .map_err(|_| component_fault(WHAT))?;
            Ok(out)
        }
        Format::WebP => {
            let mut w = WebP::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?;
            w.remove_chunks_by_id(CHUNK_XMP);
            w.set_exif(exif_tiff.map(Bytes::copy_from_slice));
            if let Some(x) = xmp_text {
                let chunk = RiffChunk::new(
                    CHUNK_XMP,
                    RiffContent::Data(Bytes::copy_from_slice(x.as_bytes())),
                );
                w.chunks_mut().push(chunk);
            }
            let mut out = Vec::new();
            w.encoder()
                .write_to(&mut out)
                .map_err(|_| component_fault(WHAT))?;
            Ok(out)
        }
        Format::Tiff => Err(img(6)),
    }
}

/// WebP に ICC を足す（encode から）。
pub(crate) fn webp_set_icc(bytes: &[u8], icc: &[u8]) -> Result<Vec<u8>, Event> {
    let mut w = WebP::from_bytes(Bytes::copy_from_slice(bytes)).map_err(|_| img(5))?;
    w.set_icc_profile(Some(Bytes::copy_from_slice(icc)));
    let mut out = Vec::new();
    w.encoder()
        .write_to(&mut out)
        .map_err(|_| component_fault(WHAT))?;
    Ok(out)
}

/// 区画の ICC（試験）。
#[cfg(test)]
pub(crate) fn icc_of(bytes: &[u8]) -> Option<Vec<u8>> {
    match detect(bytes).ok()? {
        Format::Jpeg => Jpeg::from_bytes(Bytes::copy_from_slice(bytes))
            .ok()?
            .icc_profile()
            .map(|b| b.to_vec()),
        Format::Png => Png::from_bytes(Bytes::copy_from_slice(bytes))
            .ok()?
            .icc_profile()
            .map(|b| b.to_vec()),
        Format::WebP => WebP::from_bytes(Bytes::copy_from_slice(bytes))
            .ok()?
            .chunk_by_id(img_parts::webp::CHUNK_ICCP)
            .and_then(|c| c.content().data().map(|d| d.to_vec())),
        Format::Tiff => None,
    }
}

pub struct Metadata;

impl Metadata {
    /// 撮影情報の除去（第3章 8.4）。残す項目だけの EXIF を入れ直し、XMP・IPTC は外す。TIFF は符号化で新しく書くため対象外（IMG-006）。
    pub fn strip_capture_metadata(
        bytes: &[u8],
        keep: KeepFields,
    ) -> Result<(Vec<u8>, StripReport, CaptureFields), Event> {
        let found = find(bytes)?;
        let report = report_of(&found);
        let capture = kept(&found, keep);
        let color_space = found
            .exif
            .as_deref()
            .and_then(exif::parse)
            .and_then(|e| e.color_space);
        let e = exif::build(&ExifWrite {
            artist: None,
            copyright: None,
            capture: capture.clone(),
            color_space,
        });
        let out = put(bytes, Some(&e), None)?;
        Ok((out, report, capture))
    }

    /// 権利の記載（第3章 3.6）。XMP と EXIF（Artist・Copyright は UTF-8 の型）を入れる。`keep` は除去で残した項目。
    pub fn write_rights_metadata(
        bytes: &[u8],
        fields: &RightsFields,
        keep: &CaptureFields,
    ) -> Result<Vec<u8>, Event> {
        let color_space = find(bytes)?
            .exif
            .as_deref()
            .and_then(exif::parse)
            .and_then(|e| e.color_space);
        let e = exif::build(&ExifWrite {
            artist: Some(fields.exif_artist.clone()).filter(|s| !s.is_empty()),
            copyright: Some(fields.exif_copyright.clone()).filter(|s| !s.is_empty()),
            capture: keep.clone(),
            color_space,
        });
        let x = xmp::build(fields, keep);
        put(bytes, Some(&e), Some(&x))
    }

    /// 読み戻し（第3章 8.1 段13）。XMP の項目と EXIF の Artist・Copyright。
    pub fn read_rights_metadata(bytes: &[u8]) -> Result<(RightsFields, CaptureFields), Event> {
        let found = find(bytes)?;
        let (mut f, keep) = found.xmp.as_deref().map(xmp::parse).unwrap_or_default();
        if let Some(e) = found.exif.as_deref().and_then(exif::parse) {
            f.exif_artist = e.artist.unwrap_or_default();
            f.exif_copyright = e.copyright.unwrap_or_default();
        }
        if detect(bytes)? == Format::Tiff {
            let (_, artist, copyright) = crate::encode::read_tiff_tags(bytes)?;
            f.exif_artist = artist.unwrap_or_default();
            f.exif_copyright = copyright.unwrap_or_default();
        }
        Ok((f, keep))
    }
}
