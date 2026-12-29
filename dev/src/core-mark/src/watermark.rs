// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-100・B-101：TrustMark の埋め込みと読み出し（第3章 5、DD-3-2）。crate は代理の画像（長辺1024以下）で動かす（段1設計 5）。

use std::path::Path;
use std::sync::Arc;

use core_common::error::Event;
use core_common::ids::WorkId;
use core_common::qr::Pixels8;
use image::{imageops, DynamicImage, RgbImage};

use crate::manifest::Manifest;
use crate::onnx::Slots;
use crate::sig;

/// 代理の画像の長辺（段1設計 5）。
pub(crate) const PROXY_LONG_SIDE: u32 = 1024;
/// 埋め込みの強さ（crate の既定）。
pub(crate) const STRENGTH: f32 = 0.95;
pub(crate) const DATA_BITS: usize = 61;
pub(crate) const MODEL_VERSION: &str = "trustmark 0.4.0";
/// C2PA のソフトバインディングの一覧の名前（第3章 3.1）。
pub const SOFT_BINDING_ALG: &str = "com.adobe.trustmark.Q";
/// soft-binding の値の頭の schema の番号（TrustMark の `Encoding.BCH_5`。python/trustmark/trustmark.py。段1設計 決め25）。
pub const SOFT_BINDING_SCHEMA: char = '1';

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Q,
    P,
    C,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelInfo {
    pub variant: Variant,
    pub model_version: String,
    pub encoder_sha256: String,
    pub decoder_sha256: String,
}

/// `c2pa.soft-binding` の値：TrustMark が C2PA で示す形（c2pa/c2pa_watermark_example.py の
/// `str(schema) + "*" + ID`）で、schema の番号と「*」と、埋めた61ビットの字（上位から）を UTF-8 にした物（段1設計 決め25）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoftBindingValue {
    pub bits: Vec<u8>,
}

impl SoftBindingValue {
    pub fn from_work_id(id: WorkId) -> SoftBindingValue {
        SoftBindingValue {
            bits: format!("{SOFT_BINDING_SCHEMA}*{}", work_id_bits(id)).into_bytes(),
        }
    }
    pub fn work_id(&self) -> Option<WorkId> {
        let s = std::str::from_utf8(&self.bits).ok()?;
        let rest = s.strip_prefix(SOFT_BINDING_SCHEMA)?.strip_prefix('*')?;
        work_id_from_bits(rest)
    }
}

/// 61ビットを上位から '0'/'1' に（段1設計 8）。
pub(crate) fn work_id_bits(id: WorkId) -> String {
    let v = id.to_bits();
    (0..DATA_BITS)
        .map(|i| {
            if (v >> (DATA_BITS - 1 - i)) & 1 == 1 {
                '1'
            } else {
                '0'
            }
        })
        .collect()
}

pub(crate) fn work_id_from_bits(s: &str) -> Option<WorkId> {
    if s.len() != DATA_BITS {
        return None;
    }
    let mut v: u64 = 0;
    for c in s.chars() {
        v = (v << 1)
            | match c {
                '0' => 0,
                '1' => 1,
                _ => return None,
            };
    }
    Some(WorkId::from_bits(v))
}

pub trait Watermark: Send + Sync {
    fn embed(&self, pixels: &Pixels8, id: WorkId) -> Result<(Pixels8, SoftBindingValue), Event>;
    /// `all_orientations` が真なら8方向で試す（第3章 5）。読めなければ None。
    fn extract(&self, pixels: &Pixels8, all_orientations: bool) -> Result<Option<WorkId>, Event>;
    fn model_info(&self) -> ModelInfo;
}

pub struct TrustMark {
    inner: trustmark::Trustmark,
    info: ModelInfo,
    slots: Arc<Slots>,
}

impl TrustMark {
    pub(crate) fn load(
        models_dir: &Path,
        slots: Arc<Slots>,
        manifest: &Manifest,
    ) -> Result<TrustMark, trustmark::Error> {
        let inner =
            trustmark::Trustmark::new(models_dir, trustmark::Variant::Q, trustmark::Version::Bch5)?;
        let sha = |name: &str| {
            manifest
                .model(name)
                .map(|i| i.sha256.clone())
                .unwrap_or_default()
        };
        Ok(TrustMark {
            inner,
            info: ModelInfo {
                variant: Variant::Q,
                model_version: MODEL_VERSION.to_string(),
                encoder_sha256: sha("trustmark/encoder_Q"),
                decoder_sha256: sha("trustmark/decoder_Q"),
            },
            slots,
        })
    }
}

fn to_rgb(p: &Pixels8) -> Option<RgbImage> {
    RgbImage::from_raw(p.width, p.height, p.rgb.clone())
}

/// 長辺が `PROXY_LONG_SIDE` を超えれば縮めた写し、そうでなければ元の写し。
fn proxy(p: &Pixels8) -> Option<RgbImage> {
    let img = to_rgb(p)?;
    let long = p.width.max(p.height);
    if long <= PROXY_LONG_SIDE {
        return Some(img);
    }
    let scale = PROXY_LONG_SIDE as f64 / long as f64;
    let w = ((p.width as f64 * scale).round() as u32).max(1);
    let h = ((p.height as f64 * scale).round() as u32).max(1);
    Some(imageops::resize(&img, w, h, imageops::FilterType::Triangle))
}

/// 代理の残差（`after − before`）を双一次で `w×h` に広げて `base` に足す。
fn add_residual_upscaled(base: &mut [u8], w: u32, h: u32, before: &RgbImage, after: &RgbImage) {
    let (pw, ph) = (before.width() as usize, before.height() as usize);
    let residual: Vec<i16> = after
        .as_raw()
        .iter()
        .zip(before.as_raw())
        .map(|(a, b)| *a as i16 - *b as i16)
        .collect();
    let sx = pw as f64 / w as f64;
    let sy = ph as f64 / h as f64;
    let axis = |n: usize, size: usize, s: f64| -> Vec<(usize, usize, f64)> {
        (0..n)
            .map(|i| {
                let c = ((i as f64 + 0.5) * s - 0.5).max(0.0);
                let i0 = (c.floor() as usize).min(size - 1);
                let i1 = (i0 + 1).min(size - 1);
                (i0, i1, c - i0 as f64)
            })
            .collect()
    };
    let xs = axis(w as usize, pw, sx);
    let ys = axis(h as usize, ph, sy);
    for (y, &(y0, y1, fy)) in ys.iter().enumerate() {
        let row = y * w as usize * 3;
        for (x, &(x0, x1, fx)) in xs.iter().enumerate() {
            for c in 0..3 {
                let r00 = residual[(y0 * pw + x0) * 3 + c] as f64;
                let r01 = residual[(y0 * pw + x1) * 3 + c] as f64;
                let r10 = residual[(y1 * pw + x0) * 3 + c] as f64;
                let r11 = residual[(y1 * pw + x1) * 3 + c] as f64;
                let r =
                    (r00 * (1.0 - fx) + r01 * fx) * (1.0 - fy) + (r10 * (1.0 - fx) + r11 * fx) * fy;
                let i = row + x * 3 + c;
                base[i] = (base[i] as f64 + r).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// 二面体群の8通り（PDQ と同じ。段1設計 9）。
fn orientations(img: &RgbImage) -> Vec<RgbImage> {
    let flipped = imageops::flip_horizontal(img);
    vec![
        img.clone(),
        imageops::rotate90(img),
        imageops::rotate180(img),
        imageops::rotate270(img),
        flipped.clone(),
        imageops::rotate90(&flipped),
        imageops::rotate180(&flipped),
        imageops::rotate270(&flipped),
    ]
}

impl TrustMark {
    fn decode_one(&self, img: RgbImage) -> Result<Option<WorkId>, Event> {
        match self.inner.decode(DynamicImage::ImageRgb8(img)) {
            Ok(bits) => Ok(work_id_from_bits(&bits)),
            Err(trustmark::Error::CorruptWatermark) => Ok(None),
            Err(e) => {
                tracing::warn!(error = %e, "trustmark decode");
                // 誤りの種類を引数に（文は入れない：ort の文は道を含み得る。core-sign の段1設計 決め71）
                let kind = match e {
                    trustmark::Error::Ort(_) => "ort",
                    trustmark::Error::ImageProcessing(_) => "image",
                    trustmark::Error::Bits(_) => "bits",
                    trustmark::Error::InvalidModelVariant => "variant",
                    trustmark::Error::SessionLockPoisoned => "lock",
                    trustmark::Error::CorruptWatermark => "corrupt",
                };
                let mut ev = sig(1);
                ev.args.push(core_common::error::Arg::Text(kind.into()));
                Err(ev)
            }
        }
    }
}

impl Watermark for TrustMark {
    fn embed(&self, pixels: &Pixels8, id: WorkId) -> Result<(Pixels8, SoftBindingValue), Event> {
        let p = proxy(pixels).ok_or_else(|| sig(1))?;
        let _slot = self.slots.acquire();
        let stego = self
            .inner
            .encode(
                work_id_bits(id),
                DynamicImage::ImageRgb8(p.clone()),
                STRENGTH,
            )
            .map_err(|e| {
                tracing::warn!(error = %e, "trustmark encode");
                sig(1)
            })?
            .to_rgb8();
        drop(_slot);
        let out = if p.width() == pixels.width && p.height() == pixels.height {
            stego.into_raw()
        } else {
            let mut base = pixels.rgb.clone();
            add_residual_upscaled(&mut base, pixels.width, pixels.height, &p, &stego);
            base
        };
        Ok((
            Pixels8 {
                width: pixels.width,
                height: pixels.height,
                rgb: out,
            },
            SoftBindingValue::from_work_id(id),
        ))
    }

    fn extract(&self, pixels: &Pixels8, all_orientations: bool) -> Result<Option<WorkId>, Event> {
        let p = proxy(pixels).ok_or_else(|| sig(1))?;
        let _slot = self.slots.acquire();
        if !all_orientations {
            return self.decode_one(p);
        }
        for o in orientations(&p) {
            if let Some(id) = self.decode_one(o)? {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }

    fn model_info(&self) -> ModelInfo {
        self.info.clone()
    }
}
