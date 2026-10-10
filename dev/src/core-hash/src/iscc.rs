// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-052：ISCC（ISO 24138:2024。第3章 6）。iscc-lib。正規化は iscc-sdk の `image_normalize` と同じ手順（PIL の L と BICUBIC）。

use core_common::error::{Category, Event};
use core_common::qr::Pixels8;

use crate::{Fingerprint, PerceptualHash, Similarity};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsccCode {
    /// Content-Code（画像）。`ISCC:` 付き。
    pub content: String,
    pub data: String,
    pub instance: String,
    /// 3つを組んだ ISCC-CODE。
    pub composite: String,
}

/// 64ビット（ISO 24138 の既定）。
pub const BITS: u32 = 64;

fn hsh(n: u16) -> Event {
    Event::new(Category::IMG, n)
}

/// PIL の `convert("L")`：L = R*299/1000 + G*587/1000 + B*114/1000（整数の係数 19595・38470・7471、丸めは +0x8000 >> 16）。
pub fn to_gray(pixels: &Pixels8) -> Vec<u8> {
    pixels
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| {
            ((p[0] as u32 * 19595 + p[1] as u32 * 38470 + p[2] as u32 * 7471 + 0x8000) >> 16) as u8
        })
        .collect()
}

/// PIL の bicubic（a = −0.5）。
fn cubic(x: f64) -> f64 {
    let a = -0.5;
    let x = x.abs();
    if x < 1.0 {
        ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * a
    } else {
        0.0
    }
}

/// PIL の固定小数点（Resample.c の PRECISION_BITS = 32 − 8 − 2）。
const PRECISION_BITS: i32 = 22;

/// PIL の `ImagingResampleHorizontal/Vertical` と同じ係数（縮小では support を倍率で広げる。係数は和で割り、固定小数点の整数にする）。
fn coeffs(in_size: u32, out_size: u32) -> Vec<(usize, Vec<i32>)> {
    let scale = in_size as f64 / out_size as f64;
    let filterscale = scale.max(1.0);
    let support = 2.0 * filterscale;
    let ss = 1.0 / filterscale;
    (0..out_size)
        .map(|xx| {
            let center = (xx as f64 + 0.5) * scale;
            let xmin = ((center - support + 0.5) as i64).max(0) as usize;
            let xmax = (((center + support + 0.5) as i64) as usize).min(in_size as usize);
            let mut w: Vec<f64> = (xmin..xmax)
                .map(|x| cubic((x as f64 - center + 0.5) * ss))
                .collect();
            let sum: f64 = w.iter().sum();
            if sum != 0.0 {
                for v in w.iter_mut() {
                    *v /= sum;
                }
            }
            // normalize_coeffs_8bpc：±0.5 を足して整数へ切り捨て
            let scale_bits = (1i64 << PRECISION_BITS) as f64;
            let k: Vec<i32> = w
                .iter()
                .map(|v| {
                    if *v < 0.0 {
                        (-0.5 + v * scale_bits) as i32
                    } else {
                        (0.5 + v * scale_bits) as i32
                    }
                })
                .collect();
            (xmin, k)
        })
        .collect()
}

/// 1画素の畳み込み（PIL と同じ：初期値 1 << (PRECISION_BITS − 1)、算術シフト、0〜255 に収める）。
fn convolve(k: &[i32], sample: impl Fn(usize) -> u8) -> u8 {
    let mut ss: i32 = 1 << (PRECISION_BITS - 1);
    for (i, c) in k.iter().enumerate() {
        ss = ss.wrapping_add(sample(i) as i32 * c);
    }
    (ss >> PRECISION_BITS).clamp(0, 255) as u8
}

/// 灰色の面を `w × h` に縮める（横→縦の順。PIL と同じ）。
pub fn resize_gray(gray: &[u8], width: u32, height: u32, out_w: u32, out_h: u32) -> Vec<u8> {
    let cx = coeffs(width, out_w);
    let mut tmp = vec![0u8; (out_w * height) as usize];
    for y in 0..height as usize {
        let row = &gray[y * width as usize..(y + 1) * width as usize];
        for (ox, (xmin, k)) in cx.iter().enumerate() {
            tmp[y * out_w as usize + ox] = convolve(k, |i| row[xmin + i]);
        }
    }
    let cy = coeffs(height, out_h);
    let mut out = vec![0u8; (out_w * out_h) as usize];
    for (oy, (ymin, k)) in cy.iter().enumerate() {
        for x in 0..out_w as usize {
            out[oy * out_w as usize + x] = convolve(k, |i| tmp[(ymin + i) * out_w as usize + x]);
        }
    }
    out
}

/// 32×32 の灰色（1024画素）。EXIF の向き・透明の白埋め・縁の切り落としは core-image の事柄。
pub fn normalize(pixels: &Pixels8) -> Result<[u8; 1024], Event> {
    if pixels.width == 0
        || pixels.height == 0
        || pixels.rgb.len() != (pixels.width * pixels.height * 3) as usize
    {
        return Err(hsh(1));
    }
    let gray = to_gray(pixels);
    let small = resize_gray(&gray, pixels.width, pixels.height, 32, 32);
    let mut out = [0u8; 1024];
    out.copy_from_slice(&small);
    Ok(out)
}

pub struct Iscc;

impl Iscc {
    /// 画素（Content-Code）とファイルのバイト列（Data-Code・Instance-Code）。
    pub fn compute(pixels: &Pixels8, bytes: &[u8]) -> Result<IsccCode, Event> {
        let norm = normalize(pixels)?;
        Self::compute_from_normalized(&norm, bytes)
    }

    pub fn compute_from_normalized(gray32: &[u8; 1024], bytes: &[u8]) -> Result<IsccCode, Event> {
        let content = iscc_lib::gen_image_code_v0(gray32, BITS)
            .map_err(|_| hsh(2))?
            .iscc;
        let data = iscc_lib::gen_data_code_v0(bytes, BITS)
            .map_err(|_| hsh(2))?
            .iscc;
        let instance = iscc_lib::gen_instance_code_v0(bytes, BITS)
            .map_err(|_| hsh(2))?
            .iscc;
        let composite = iscc_lib::gen_iscc_code_v0(&[&content, &data, &instance], false)
            .map_err(|_| hsh(2))?
            .iscc;
        Ok(IsccCode {
            content,
            data,
            instance,
            composite,
        })
    }

    /// Content-Code の完全な一致（第6章 4.1）。
    pub fn content_match(a: &IsccCode, b: &IsccCode) -> bool {
        a.content == b.content
    }

    /// ISO の適合の試験ベクトル（iscc-lib 同梱）を全部通すか。
    pub fn conformance_selftest() -> bool {
        iscc_lib::conformance_selftest()
    }
}

impl PerceptualHash for Iscc {
    fn fingerprint(&self, pixels: &Pixels8) -> Result<Fingerprint, Event> {
        let norm = normalize(pixels)?;
        Ok(Fingerprint::Iscc(
            iscc_lib::gen_image_code_v0(&norm, BITS)
                .map_err(|_| hsh(2))?
                .iscc,
        ))
    }
    fn similarity(&self, a: &Fingerprint, b: &Fingerprint) -> Option<Similarity> {
        match (a, b) {
            (Fingerprint::Iscc(x), Fingerprint::Iscc(y)) => Some(Similarity::Match(x == y)),
            _ => None,
        }
    }
}
