// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-143 の算法：目立つ領域（u2netp）と候補の総当たり（第4章 7.2。段1設計 2・3）。

use std::sync::Arc;

use core_common::error::Event;
use core_image::resample::{Lanczos3, Resampler, Size};
use core_image::Image;
use core_mark::{ModelName, Onnx};
use core_render::layout::Rect;
use core_render::style::Anchor;

use crate::limits;

pub(crate) const MODEL_SIDE: u32 = 320;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

/// 0〜1 の確率の地図（320×320。写真の縦横比には合わせず、読む時に引き延ばす）。
#[derive(Clone, Debug, PartialEq)]
pub struct ProbMap {
    pub width: u32,
    pub height: u32,
    pub values: Vec<f32>,
}

impl ProbMap {
    /// 写真の座標の枠の中の確率の合計（枠を地図の座標に引き延ばす）。
    pub(crate) fn sum_in(&self, rect: Rect, photo: (u32, u32)) -> f32 {
        let sx = self.width as f32 / photo.0.max(1) as f32;
        let sy = self.height as f32 / photo.1.max(1) as f32;
        let x0 = ((rect.x * sx).floor().max(0.0)) as u32;
        let y0 = ((rect.y * sy).floor().max(0.0)) as u32;
        let x1 = (((rect.x + rect.w) * sx).ceil().min(self.width as f32)) as u32;
        let y1 = (((rect.y + rect.h) * sy).ceil().min(self.height as f32)) as u32;
        let mut s = 0.0;
        for y in y0..y1 {
            for x in x0..x1 {
                s += self.values[(y * self.width + x) as usize];
            }
        }
        s
    }
}

pub trait SaliencyModel: Send + Sync {
    fn saliency(&self, image: &Image) -> Result<ProbMap, Event>;
}

/// u2netp（core-mark の `Onnx::session`）。
pub struct U2netp {
    onnx: Arc<Onnx>,
}

impl U2netp {
    pub fn new(onnx: Arc<Onnx>) -> U2netp {
        U2netp { onnx }
    }

    /// 前処理：320×320 に縮め（縦横比を保たない）、正規化して NCHW。
    pub(crate) fn preprocess(image: &Image) -> Vec<f32> {
        let small = Lanczos3.resize(
            image,
            Size {
                width: MODEL_SIDE,
                height: MODEL_SIDE,
            },
        );
        let px = small.to_pixels8();
        let n = (MODEL_SIDE * MODEL_SIDE) as usize;
        let mut out = vec![0f32; 3 * n];
        for i in 0..n {
            for c in 0..3 {
                let v = px.rgb[i * 3 + c] as f32 / 255.0;
                out[c * n + i] = (v - MEAN[c]) / STD[c];
            }
        }
        out
    }

    /// 後処理：先頭の出力を最小・最大で 0〜1 に。
    pub(crate) fn postprocess(values: &[f32]) -> ProbMap {
        let n = (MODEL_SIDE * MODEL_SIDE) as usize;
        let v = &values[..n.min(values.len())];
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for &x in v {
            lo = lo.min(x);
            hi = hi.max(x);
        }
        let range = (hi - lo).max(1e-6);
        ProbMap {
            width: MODEL_SIDE,
            height: MODEL_SIDE,
            values: v.iter().map(|x| (x - lo) / range).collect(),
        }
    }
}

impl SaliencyModel for U2netp {
    fn saliency(&self, image: &Image) -> Result<ProbMap, Event> {
        let session = self.onnx.session(ModelName::U2netp)?;
        let input = Self::preprocess(image);
        let shape = [1usize, 3, MODEL_SIDE as usize, MODEL_SIDE as usize];
        let outputs = session.run_f32(&[("input.1", &shape, &input)])?;
        let first = outputs
            .first()
            .ok_or_else(|| core_common::error::Event::new(core_common::error::Category::SIG, 1))?;
        Ok(Self::postprocess(&first.2))
    }
}

/// 候補の位置の1つ。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Candidate {
    pub anchor: Anchor,
    pub inset: (f32, f32),
    /// 縦書きの辺の位置（左右の辺の 1/4・3/4）は基準点の中心からの縦の割合でずらす。
    pub dy_ratio: f32,
}

pub trait Placer: Send + Sync {
    /// `blocks`：（まとまりの枠の大きさ（画素）、縦書きか、元の基準点）。返すのは各まとまりの候補。
    fn place(
        &self,
        blocks: &[(f32, f32, bool, Anchor)],
        map: &ProbMap,
        photo: (u32, u32),
    ) -> Vec<Candidate>;
}

pub struct SimplePlacer;

const ANCHORS: [Anchor; 9] = [
    Anchor::TopLeft,
    Anchor::Top,
    Anchor::TopRight,
    Anchor::Left,
    Anchor::Center,
    Anchor::Right,
    Anchor::BottomLeft,
    Anchor::Bottom,
    Anchor::BottomRight,
];

/// 元の基準点からの近さ（基準点の係数の距離。縦書きの辺の位置は縦のずれを足す）。
fn anchor_distance(c: &Candidate, orig: Anchor) -> f32 {
    let (ax, ay) = c.anchor.factors();
    let (ox, oy) = orig.factors();
    let dy = ay + c.dy_ratio - oy;
    ((ax - ox).powi(2) + dy.powi(2)).sqrt()
}

/// 候補の枠（画素）。
pub(crate) fn candidate_rect(c: &Candidate, size: (f32, f32), photo: (u32, u32)) -> Rect {
    let (pw, ph) = (photo.0 as f32, photo.1 as f32);
    let short = pw.min(ph);
    let (fx, fy) = c.anchor.factors();
    let ix = c.inset.0 * short;
    let iy = c.inset.1 * short;
    let x = fx * (pw - size.0) + (1.0 - 2.0 * fx) * ix;
    let mut y = fy * (ph - size.1) + (1.0 - 2.0 * fy) * iy;
    y += c.dy_ratio * ph;
    Rect {
        x: x.clamp(0.0, (pw - size.0).max(0.0)),
        y: y.clamp(0.0, (ph - size.1).max(0.0)),
        w: size.0,
        h: size.1,
    }
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

impl Placer for SimplePlacer {
    fn place(
        &self,
        blocks: &[(f32, f32, bool, Anchor)],
        map: &ProbMap,
        photo: (u32, u32),
    ) -> Vec<Candidate> {
        let inset = (limits::DEFAULT_INSET, limits::DEFAULT_INSET);
        // まとまりごとの候補と、その確率の合計。
        let per_block: Vec<Vec<(Candidate, Rect, f32, f32)>> = blocks
            .iter()
            .map(|&(w, h, vertical, orig)| {
                let mut cands: Vec<Candidate> = ANCHORS
                    .iter()
                    .map(|&a| Candidate {
                        anchor: a,
                        inset,
                        dy_ratio: 0.0,
                    })
                    .collect();
                if vertical {
                    for a in [Anchor::Left, Anchor::Right] {
                        for dy in [-0.25f32, 0.25] {
                            cands.push(Candidate {
                                anchor: a,
                                inset,
                                dy_ratio: dy,
                            });
                        }
                    }
                }
                cands
                    .into_iter()
                    .map(|c| {
                        let r = candidate_rect(&c, (w, h), photo);
                        let dist = anchor_distance(&c, orig);
                        (c, r, map.sum_in(r, photo), dist)
                    })
                    .collect()
            })
            .collect();
        // 総当たり（4まで×13）。重ならない組み合わせの合計の最小、同点は元の基準点に近い順。
        let n = per_block.len();
        let mut best: Option<(f32, f32, Vec<usize>)> = None;
        let mut idx = vec![0usize; n];
        if n == 0 {
            return Vec::new();
        }
        loop {
            let rects: Vec<Rect> = idx
                .iter()
                .enumerate()
                .map(|(b, &i)| per_block[b][i].1)
                .collect();
            let mut ok = true;
            'o: for i in 0..n {
                for j in (i + 1)..n {
                    if overlaps(rects[i], rects[j]) {
                        ok = false;
                        break 'o;
                    }
                }
            }
            if ok {
                let total: f32 = idx
                    .iter()
                    .enumerate()
                    .map(|(b, &i)| per_block[b][i].2)
                    .sum();
                let dist: f32 = idx
                    .iter()
                    .enumerate()
                    .map(|(b, &i)| per_block[b][i].3)
                    .sum();
                let better = match &best {
                    None => true,
                    Some((bt, bd, _)) => {
                        total < *bt - 1e-6 || ((total - *bt).abs() <= 1e-6 && dist < *bd)
                    }
                };
                if better {
                    best = Some((total, dist, idx.clone()));
                }
            }
            // 次の組み合わせ。
            let mut k = n;
            loop {
                if k == 0 {
                    break;
                }
                k -= 1;
                idx[k] += 1;
                if idx[k] < per_block[k].len() {
                    break;
                }
                idx[k] = 0;
                if k == 0 {
                    k = usize::MAX;
                    break;
                }
            }
            if k == usize::MAX {
                break;
            }
        }
        match best {
            Some((_, _, chosen)) => chosen
                .iter()
                .enumerate()
                .map(|(b, &i)| per_block[b][i].0)
                .collect(),
            // 重ならない組み合わせが無ければ各まとまりの最小だけ。
            None => per_block
                .iter()
                .map(|c| {
                    c.iter()
                        .min_by(|a, b| {
                            a.2.partial_cmp(&b.2)
                                .unwrap()
                                .then(a.3.partial_cmp(&b.3).unwrap())
                        })
                        .map(|x| x.0)
                        .unwrap()
                })
                .collect(),
        }
    }
}
