// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! EXIF（TIFF の形のバイト列）の小さな読み手と書き手（第3章 3.6・8.4。段1設計 1・7）。
//! 読むのは撮影情報の除去と色の推定に要る項目だけ。書くのは最小の IFD（Exif 3.0 の UTF-8 の型 129 を使う）。

/// 撮影の項目（残すもの。第3章 8.4）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CaptureFields {
    /// EXIF の DateTimeOriginal（`YYYY:MM:DD HH:MM:SS`）。
    pub date_time_original: Option<String>,
    pub make: Option<String>,
    pub model: Option<String>,
}

/// 読み取りの結果（除去の報告と色の推定に使う）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifSummary {
    pub capture: CaptureFields,
    pub orientation: u16,
    /// 0xa001。0xFFFF は Uncalibrated。
    pub color_space: Option<u16>,
    /// Interop IFD の 0x0001（`R98`・`R03`）。
    pub interop_index: Option<String>,
    pub artist: Option<String>,
    pub copyright: Option<String>,
    pub has_gps: bool,
    pub has_serial: bool,
    pub has_owner_name: bool,
    pub has_maker_note: bool,
}

const T_MAKE: u16 = 0x010f;
const T_MODEL: u16 = 0x0110;
const T_ORIENTATION: u16 = 0x0112;
const T_ARTIST: u16 = 0x013b;
const T_COPYRIGHT: u16 = 0x8298;
const T_EXIF_IFD: u16 = 0x8769;
const T_GPS_IFD: u16 = 0x8825;
const T_DATETIME_ORIGINAL: u16 = 0x9003;
const T_MAKER_NOTE: u16 = 0x927c;
const T_COLOR_SPACE: u16 = 0xa001;
const T_INTEROP_IFD: u16 = 0xa005;
const T_OWNER_NAME: u16 = 0xa430;
const T_SERIAL: u16 = 0xa431;
const T_LENS_SERIAL: u16 = 0xa435;
const T_INTEROP_INDEX: u16 = 0x0001;

const TYPE_ASCII: u16 = 2;
const TYPE_SHORT: u16 = 3;
const TYPE_LONG: u16 = 4;
const TYPE_UNDEFINED: u16 = 7;
/// Exif 3.0（CIPA DC-008-2023）の UTF-8。
const TYPE_UTF8: u16 = 129;

struct Reader<'a> {
    b: &'a [u8],
    le: bool,
}

impl<'a> Reader<'a> {
    fn u16(&self, at: usize) -> Option<u16> {
        let s = self.b.get(at..at + 2)?;
        Some(if self.le {
            u16::from_le_bytes([s[0], s[1]])
        } else {
            u16::from_be_bytes([s[0], s[1]])
        })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let s = self.b.get(at..at + 4)?;
        Some(if self.le {
            u32::from_le_bytes([s[0], s[1], s[2], s[3]])
        } else {
            u32::from_be_bytes([s[0], s[1], s[2], s[3]])
        })
    }
    fn type_size(t: u16) -> usize {
        match t {
            1 | 2 | 6 | 7 | 129 => 1,
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        }
    }
    /// 項目の値のバイト列（4バイト以下は項目の中、超えればオフセット先）。
    fn value_bytes(&self, entry: usize, t: u16, count: u32) -> Option<&'a [u8]> {
        let len = Self::type_size(t).checked_mul(count as usize)?;
        if len <= 4 {
            self.b.get(entry + 8..entry + 8 + len)
        } else {
            let off = self.u32(entry + 8)? as usize;
            self.b.get(off..off + len)
        }
    }
    fn text(&self, entry: usize, t: u16, count: u32) -> Option<String> {
        let v = self.value_bytes(entry, t, count)?;
        let end = v.iter().position(|b| *b == 0).unwrap_or(v.len());
        Some(String::from_utf8_lossy(&v[..end]).trim().to_string())
    }
    fn short(&self, entry: usize, t: u16) -> Option<u16> {
        match t {
            TYPE_SHORT => self.u16(entry + 8),
            TYPE_LONG => self.u32(entry + 8).map(|v| v as u16),
            _ => None,
        }
    }
    /// IFD を歩き、項目ごとに f を呼ぶ。戻りは次の IFD のオフセット。
    fn walk(&self, ifd: usize, depth: u8, f: &mut dyn FnMut(&Reader<'a>, u16, u16, u32, usize)) {
        if depth > 4 {
            return;
        }
        let Some(n) = self.u16(ifd) else { return };
        for i in 0..n.min(512) as usize {
            let e = ifd + 2 + i * 12;
            let (Some(tag), Some(t), Some(count)) = (self.u16(e), self.u16(e + 2), self.u32(e + 4))
            else {
                return;
            };
            f(self, tag, t, count, e);
            if matches!(tag, T_EXIF_IFD | T_GPS_IFD | T_INTEROP_IFD) {
                if let Some(off) = self.u32(e + 8) {
                    if (off as usize) < self.b.len() {
                        self.walk(off as usize, depth + 1, f);
                    }
                }
            }
        }
    }
}

/// TIFF の形（`II*\0` または `MM\0*`）のバイト列を読む。`Exif\0\0` の前置きがあれば外す。
pub fn parse(exif: &[u8]) -> Option<ExifSummary> {
    let b = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let le = match b.get(..4)? {
        b"II*\0" => true,
        b"MM\0*" => false,
        _ => return None,
    };
    let r = Reader { b, le };
    let first = r.u32(4)? as usize;
    let mut s = ExifSummary {
        orientation: 1,
        ..Default::default()
    };
    r.walk(first, 0, &mut |r, tag, t, count, e| match tag {
        T_MAKE => s.capture.make = r.text(e, t, count),
        T_MODEL => s.capture.model = r.text(e, t, count),
        T_DATETIME_ORIGINAL => s.capture.date_time_original = r.text(e, t, count),
        T_ORIENTATION => s.orientation = r.short(e, t).unwrap_or(1),
        T_COLOR_SPACE => s.color_space = r.short(e, t),
        T_INTEROP_INDEX => s.interop_index = r.text(e, t, count),
        T_ARTIST => s.artist = r.text(e, t, count),
        T_COPYRIGHT => s.copyright = r.text(e, t, count),
        T_GPS_IFD => s.has_gps = true,
        T_SERIAL | T_LENS_SERIAL => s.has_serial = true,
        T_OWNER_NAME => s.has_owner_name = true,
        T_MAKER_NOTE => s.has_maker_note = true,
        _ => {}
    });
    Some(s)
}

/// 書く項目（第3章 3.6 の EXIF の行と、残す撮影の項目）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExifWrite {
    pub artist: Option<String>,
    pub copyright: Option<String>,
    pub capture: CaptureFields,
    /// 0xa001（1 = sRGB、0xFFFF = Uncalibrated）。
    pub color_space: Option<u16>,
}

struct Entry {
    tag: u16,
    t: u16,
    data: Vec<u8>,
}

fn ascii_entry(tag: u16, s: &str) -> Entry {
    let mut data = s.as_bytes().to_vec();
    data.push(0);
    let t = if s.is_ascii() { TYPE_ASCII } else { TYPE_UTF8 };
    Entry { tag, t, data }
}
fn utf8_entry(tag: u16, s: &str) -> Entry {
    let mut data = s.as_bytes().to_vec();
    data.push(0);
    Entry {
        tag,
        t: TYPE_UTF8,
        data,
    }
}
fn short_entry(tag: u16, v: u16) -> Entry {
    Entry {
        tag,
        t: TYPE_SHORT,
        data: v.to_le_bytes().to_vec(),
    }
}

/// 1つの IFD を書く（little endian）。`base` は IFD の位置。戻りは IFD と値の列、長さ。
fn write_ifd(entries: &mut [Entry], base: u32, next_ifd: u32) -> Vec<u8> {
    entries.sort_by_key(|e| e.tag);
    let n = entries.len() as u32;
    let mut ifd = Vec::new();
    ifd.extend_from_slice(&(n as u16).to_le_bytes());
    let mut tail: Vec<u8> = Vec::new();
    let tail_start = base + 2 + n * 12 + 4;
    for e in entries.iter() {
        let count = (e.data.len() / Reader::type_size(e.t)) as u32;
        ifd.extend_from_slice(&e.tag.to_le_bytes());
        ifd.extend_from_slice(&e.t.to_le_bytes());
        ifd.extend_from_slice(&count.to_le_bytes());
        if e.data.len() <= 4 {
            let mut v = [0u8; 4];
            v[..e.data.len()].copy_from_slice(&e.data);
            ifd.extend_from_slice(&v);
        } else {
            let off = tail_start + tail.len() as u32;
            ifd.extend_from_slice(&off.to_le_bytes());
            tail.extend_from_slice(&e.data);
            if tail.len() % 2 == 1 {
                tail.push(0);
            }
        }
    }
    ifd.extend_from_slice(&next_ifd.to_le_bytes());
    ifd.extend(tail);
    ifd
}

/// 本番では書かない項目（向きの試験、除去の報告の試験、Adobe RGB の推定の試験に使う）。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ExifExtra {
    /// 0 なら 1。
    pub orientation: u16,
    pub interop_index: Option<String>,
    pub gps: bool,
    pub serial: Option<String>,
    pub owner_name: Option<String>,
    pub maker_note: bool,
}

/// TIFF の形のバイト列（`Exif\0\0` 無し）。IFD0 に Artist・Copyright・Make・Model・Orientation=1、Exif IFD に DateTimeOriginal・ColorSpace。
pub(crate) fn build(w: &ExifWrite) -> Vec<u8> {
    build_with(w, &ExifExtra::default())
}

fn ifd_len(entries: &[Entry]) -> u32 {
    let tails: usize = entries
        .iter()
        .map(|e| {
            if e.data.len() > 4 {
                e.data.len() + e.data.len() % 2
            } else {
                0
            }
        })
        .sum();
    (2 + entries.len() * 12 + 4 + tails) as u32
}

pub(crate) fn build_with(w: &ExifWrite, x: &ExifExtra) -> Vec<u8> {
    let mut exif_entries: Vec<Entry> = Vec::new();
    if let Some(d) = &w.capture.date_time_original {
        exif_entries.push(ascii_entry(T_DATETIME_ORIGINAL, d));
    }
    if let Some(c) = w.color_space {
        exif_entries.push(short_entry(T_COLOR_SPACE, c));
    }
    if let Some(s) = &x.serial {
        exif_entries.push(ascii_entry(T_SERIAL, s));
    }
    if let Some(o) = &x.owner_name {
        exif_entries.push(ascii_entry(T_OWNER_NAME, o));
    }
    if x.maker_note {
        exif_entries.push(Entry {
            tag: T_MAKER_NOTE,
            t: TYPE_UNDEFINED,
            data: vec![1, 2, 3, 4, 5, 6],
        });
    }
    let interop: Vec<Entry> = x
        .interop_index
        .as_ref()
        .map(|i| vec![ascii_entry(T_INTEROP_INDEX, i)])
        .unwrap_or_default();
    let gps: Vec<Entry> = if x.gps {
        vec![Entry {
            tag: 0x0000,
            t: 1,
            data: vec![2, 3, 0, 0],
        }]
    } else {
        Vec::new()
    };
    let mut ifd0: Vec<Entry> = vec![short_entry(
        T_ORIENTATION,
        if x.orientation == 0 { 1 } else { x.orientation },
    )];
    if let Some(m) = &w.capture.make {
        ifd0.push(ascii_entry(T_MAKE, m));
    }
    if let Some(m) = &w.capture.model {
        ifd0.push(ascii_entry(T_MODEL, m));
    }
    if let Some(a) = &w.artist {
        ifd0.push(utf8_entry(T_ARTIST, a));
    }
    if let Some(c) = &w.copyright {
        ifd0.push(utf8_entry(T_COPYRIGHT, c));
    }
    // 並び：IFD0 → GPS IFD → Exif IFD → Interop IFD。各 IFD の位置は長さから先に求める（ポインタの項目は4バイトで長さに影響しない）
    let has_interop = !interop.is_empty();
    if has_interop {
        exif_entries.push(Entry {
            tag: T_INTEROP_IFD,
            t: TYPE_LONG,
            data: vec![0; 4],
        });
    }
    let has_exif_ifd = !exif_entries.is_empty();
    let has_gps = !gps.is_empty();
    if has_gps {
        ifd0.push(Entry {
            tag: T_GPS_IFD,
            t: TYPE_LONG,
            data: vec![0; 4],
        });
    }
    if has_exif_ifd {
        ifd0.push(Entry {
            tag: T_EXIF_IFD,
            t: TYPE_LONG,
            data: vec![0; 4],
        });
    }
    let ifd0_off = 8u32;
    let gps_off = ifd0_off + ifd_len(&ifd0);
    let exif_off = gps_off + if has_gps { ifd_len(&gps) } else { 0 };
    let interop_off = exif_off
        + if has_exif_ifd {
            ifd_len(&exif_entries)
        } else {
            0
        };
    for e in ifd0.iter_mut() {
        if e.tag == T_GPS_IFD {
            e.data = gps_off.to_le_bytes().to_vec();
        }
        if e.tag == T_EXIF_IFD {
            e.data = exif_off.to_le_bytes().to_vec();
        }
    }
    for e in exif_entries.iter_mut() {
        if e.tag == T_INTEROP_IFD {
            e.data = interop_off.to_le_bytes().to_vec();
        }
    }
    let mut out = vec![b'I', b'I', 0x2a, 0x00, 8, 0, 0, 0];
    out.extend(write_ifd(&mut ifd0, ifd0_off, 0));
    if has_gps {
        let mut g = gps;
        out.extend(write_ifd(&mut g, gps_off, 0));
    }
    if has_exif_ifd {
        out.extend(write_ifd(&mut exif_entries, exif_off, 0));
    }
    if has_interop {
        let mut i = interop;
        out.extend(write_ifd(&mut i, interop_off, 0));
    }
    out
}

/// 型 129 の Artist があるか（試験。読み戻しの確かめは `Metadata::read_rights_metadata`）。
#[cfg(test)]
pub(crate) fn has_utf8_artist(exif: &[u8]) -> bool {
    let b = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let le = matches!(b.get(..4), Some(b"II*\0"));
    let r = Reader { b, le };
    let mut found = false;
    if let Some(first) = r.u32(4) {
        r.walk(first as usize, 0, &mut |_, tag, t, _, _| {
            if tag == T_ARTIST && t == TYPE_UTF8 {
                found = true;
            }
        });
    }
    found
}
