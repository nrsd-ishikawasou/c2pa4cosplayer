// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 端から端の試験の fixture `ui/e2e/fixtures/other-owner.jpg` を作る（ui の段1設計 決め177）。流れ3 の写真（単色）と
//! 似ていない絵に、知らない識別番号の透かしを書き出しと同じ口で入れ、JPEG（受け渡し用の設定）で書く。G-13 に落とすと
//! 照合の段が「他の人の番号」になり、手がかりの比較（G-24）への道が出る。書いた物を読み直して同じ番号が取れなければ止める。
//!
//! `cd dev/src && cargo run -p core-mark --example e2e_other_owner -- ../../ui/e2e/fixtures/other-owner.jpg`
//! （ONNX ランタイムは assets/runtime。無ければ tools/fetch_onnxruntime.sh）

use std::path::{Path, PathBuf};

use core_common::ids::WorkId;
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Decoder, Format, Image};
use core_mark::{Embedder, Onnx};

/// 斜めの勾配と円と決まった乱数の粒（流れ3 の単色の写真と PDQ で当たらない）。
fn picture(width: u32, height: u32) -> Vec<u8> {
    let mut s: u64 = 0x2545_F491_4F6C_DD1D;
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f64 / width as f64;
            let fy = y as f64 / height as f64;
            let (dx, dy) = (fx - 0.3, fy - 0.6);
            let disc = if dx * dx + dy * dy < 0.04 { 70.0 } else { 0.0 };
            for c in 0..3 {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                let noise = ((s >> 33) % 17) as f64 - 8.0;
                let base = match c {
                    0 => 60.0 + 150.0 * (fx + fy) / 2.0,
                    1 => 170.0 - 100.0 * fx,
                    _ => 90.0 + 90.0 * fy,
                };
                rgb.push((base + noise + disc).clamp(0.0, 255.0) as u8);
            }
        }
    }
    rgb
}

fn main() {
    let out = PathBuf::from(std::env::args().nth(1).expect("出力の道を引数に"));
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets");
    let wm = Onnx::new(&assets).watermark().expect("透かしのモデル");
    let (w, h) = (800, 600);
    let id = WorkId::random();
    let (marked, _) = Embedder::embed_image(wm.as_ref(), &Image::new_rgb8(w, h, picture(w, h)), id)
        .expect("透かしを入れる");
    let bytes = Encoder::encode(
        &marked,
        Format::Jpeg,
        &EncodeSettings::for_delivery(Format::Jpeg),
        None,
    )
    .expect("JPEG に書く");
    std::fs::write(&out, &bytes).expect("書く");
    let back = Decoder::decode(&out).expect("読み直す");
    let got = Embedder::extract_image(wm.as_ref(), &back, false).expect("透かしを読む");
    assert_eq!(got, Some(id), "読み直した番号が違う");
    println!(
        "{}: {} ({} bytes)",
        out.display(),
        id.display(),
        bytes.len()
    );
}
