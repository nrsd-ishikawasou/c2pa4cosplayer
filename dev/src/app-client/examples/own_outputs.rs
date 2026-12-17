// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 自分の出力を試験のデータに置く（試験の設計書 01 の DT-1-8、core-sign の段1設計 決め68）。試験の写真を JPEG・PNG・TIFF・
//! WebP で作り、SNS 用と受け渡し用で書き出し、公開の試験ファイルの名の規則（`nrsd-<YYYYMMDD>-<説明>.<拡張子>`）で置く。
//! 置くのは SNS 用の JPEG 1つと受け渡し用の4形式（受け渡し用は元の形式のまま。第3章 8）。網は切り、時刻証明は保留のまま。
//!
//! `cd dev/src && cargo run -p app-client --features test-support --example own_outputs -- core-sign/tests/own-outputs`
//! （モデルと ONNX ランタイムが要る。無ければ tools/fetch_onnxruntime.sh）

use std::path::{Path, PathBuf};

use app_client::commands::{editor, exporting as ex, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Decoder, Format};

fn images(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .and_then(|x| x.to_str())
                .is_some_and(|x| ["jpg", "jpeg", "png", "tif", "tiff", "webp"].contains(&x))
        })
        .collect();
    out.sort();
    out
}

fn main() {
    let dest = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("使い方：own_outputs <置き場>"),
    );
    std::fs::create_dir_all(&dest).unwrap();
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    // 写真：JPEG を1つ作り、同じ絵を PNG・TIFF・WebP でも書く（受け渡し用は元の形式で書き出す）
    let photos_dir = f.root.join(PHOTOS);
    let jpg = photo_jpeg(&photos_dir, "a.jpg", 480, 360);
    let img = Decoder::decode(&jpg).unwrap();
    let mut photos = vec![jpg];
    for (fmt, name) in [
        (Format::Png, "b.png"),
        (Format::Tiff, "c.tif"),
        (Format::WebP, "d.webp"),
    ] {
        let p = photos_dir.join(name);
        std::fs::write(
            &p,
            Encoder::encode(&img, fmt, &EncodeSettings::for_delivery(fmt), None).unwrap(),
        )
        .unwrap();
        photos.push(p);
    }
    let t = editor::templates_create(&f.app).unwrap();
    let s = ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "own outputs".into(),
            photos,
            template_id: t.id,
            purpose: ex::Purpose::Both,
            shoot: None,
            id_in_filename: false,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap();
    ex::auto_place_all(&f.app, &s.id).unwrap();
    let opts = ex::get_scope_options(&f.app).unwrap();
    ex::set_scope(&f.app, &s.id, &opts.bases[0].id, &["JP".to_string()]).unwrap();
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    for _ in 0..900 {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let r = ex::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    let d = core_common::clock::local_today();
    let stamp = format!("{:04}{:02}{:02}", d.year(), u8::from(d.month()), d.day());
    let mut written = 0;
    for dir in &r.output_dirs {
        if dir.join("00_INDEX.txt").exists() {
            for p in images(dir) {
                let ext = p.extension().unwrap().to_str().unwrap();
                std::fs::copy(&p, dest.join(format!("nrsd-{stamp}-delivery.{ext}"))).unwrap();
                written += 1;
            }
        } else if let Some(p) = images(dir).into_iter().next() {
            std::fs::copy(&p, dest.join(format!("nrsd-{stamp}-sns.jpg"))).unwrap();
            written += 1;
        }
    }
    assert_eq!(written, 5, "SNS 用1つと受け渡し用4形式");
    println!("{} {written}", dest.display());
    cleanup(f);
}
