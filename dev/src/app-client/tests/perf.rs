// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 性能（試験設計書 03 の T-P-02〜T-P-07。第1章 14.1、第13章 5.3。計画 WP-10）。
//! 重いので `#[ignore]`：CI の `perf` の workflow が `cargo test --test perf -- --ignored` で回す（時間は eprintln で記録し、CI の上限で赤）。
//! この機械で手で回す時：`cargo test -p app-client --test perf -- --ignored --nocapture`。

use std::path::PathBuf;
use std::time::Instant;

use app_client::commands::{backup, editor, exporting as ex, startup as st, works};
use app_client::testing::{build, cleanup, create_identity, photo_jpeg, Fx};
use core_backup::destinations::DestKind;

fn fx() -> Fx {
    let f = build("0.1.0", true);
    st::record_consent(&f.app, "1", true).unwrap();
    create_identity(&f);
    f
}

/// 2,400万画素（6000×4000）の試験の写真を n 枚（D-1 の「中」）。
fn photos_24mp(f: &Fx, n: usize) -> Vec<PathBuf> {
    let dir = f.root.join("photos");
    (0..n)
        .map(|i| photo_jpeg(&dir, &format!("p{i:04}.jpg"), 6000, 4000))
        .collect()
}

fn session_for(f: &Fx, photos: Vec<PathBuf>, purpose: ex::Purpose) -> ex::SessionView {
    let t = editor::templates_create(&f.app).unwrap();
    ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "性能".into(),
            photos,
            template_id: t.id,
            purpose,
            shoot: None,
            id_in_filename: true,
            presets: vec![],
            coholder: None,
            grant_id: None,
            dest: None,
            editing: false,
            role: None,
        },
    )
    .unwrap()
}

fn export_and_wait(f: &Fx, s: &ex::SessionView) -> f64 {
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let t0 = Instant::now();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    loop {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    let r = ex::export_result(&f.app, &s.id).unwrap();
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    t0.elapsed().as_secs_f64()
}

/// T-P-03：1枚（2,400万画素）の処理が10秒以内（第3章 5）。
#[test]
#[ignore]
fn t_p_03_one_photo_within_10s() {
    let f = fx();
    let s = session_for(&f, photos_24mp(&f, 1), ex::Purpose::Sns);
    ex::auto_place_all(&f.app, &s.id).unwrap();
    let secs = export_and_wait(&f, &s);
    eprintln!("perf: T-P-03 one_photo_secs={secs:.2}");
    // CI の runner の赤は目安の1.5倍（試験の設計書 01 の DT-1-6。段1設計 決め164）
    assert!(secs <= 15.0, "1枚 {secs:.1}s（CI の上限 15s、目安 10s）");
    // 試験の場所を消す（1回の流しで量を足し算にしない。app-client の段1設計 決め136）
    cleanup(f);
}

/// T-P-02：500枚の SNS 用の書き出しが30分以内（CI は45分で赤）。並行の数（書き出しと同じ式で求める）と透かしの
/// variant を perf: の行に出す。
#[test]
#[ignore]
fn t_p_02_500_photos_sns_within_45min() {
    let f = fx();
    let t0 = Instant::now();
    let photos = photos_24mp(&f, 500);
    eprintln!(
        "perf: T-P-02 generate_500_secs={:.1}",
        t0.elapsed().as_secs_f64()
    );
    let s = session_for(&f, photos, ex::Purpose::Sns);
    // T-P-05 の「500枚の格子」：G-09 を開いた時に描くまでの命令（G09.svelte の load。最初の自動配置は裏で待たない）。
    // 目安2秒、CI は1.5倍の3秒で赤（第10章 3.4、DT-1-6。app-client の段1設計 決め167）
    let tg = Instant::now();
    ex::open_session(&f.app, &s.id).unwrap();
    let grid = ex::session_grid(&f.app, &s.id);
    let doc = editor::EditTarget::Session {
        id: s.id,
        photo: None,
    };
    editor::history(&f.app, &doc);
    editor::edit_document(&f.app, &doc).unwrap();
    let grid_secs = tg.elapsed().as_secs_f64();
    eprintln!("perf: T-P-05 grid_500_secs={grid_secs:.2}");
    assert_eq!(grid.photos.len(), 500);
    assert!(
        grid_secs <= 3.0,
        "500枚の格子 {grid_secs:.2}s（CI の上限 3s、目安 2s）"
    );
    let t1 = Instant::now();
    // 最初の自動配置（G-09 を開いた時の道。第4章 7.2 の「時間」。app-client の決め86）
    ex::place_pending(&f.app, &s.id).unwrap();
    let place = t1.elapsed().as_secs_f64();
    // T-P-04：500枚の縮小と自動配置（第4章 7.2 の「時間」の見込み。判定はしない。時間を記録）
    eprintln!("perf: T-P-04 auto_place_500_secs={place:.1}");
    // 並行の数と透かしの variant（第1章 14.1 の備え。app-client の段1設計 決め168）：並行の数は書き出しの本体と同じ式と
    // 組（幅・高さ・8ビットの RGBA の4）で、書き出しの直前に求める（空きの記憶で変わる）
    let par = core_work::exporting::Exporting::parallelism(&vec![(6000, 4000, 4); 500], None);
    let variant = f.app.watermark().unwrap().model_info().variant;
    let secs = export_and_wait(&f, &s);
    eprintln!(
        "perf: T-P-02 export_500_secs={secs:.1} cpus={} parallelism_at_start={par} variant={variant:?}",
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(0)
    );
    assert!(
        secs <= 45.0 * 60.0,
        "500枚 {:.0}分（CI の上限 45分、目安 30分）",
        secs / 60.0
    );
    cleanup(f);
}

/// T-P-07：5,000枚の作業の自動の保存と読み込みが2秒以内（第4章 11.3）。
#[test]
#[ignore]
fn t_p_07_session_of_5000_photos_saves_and_loads_within_2s() {
    let f = fx();
    let dir = f.root.join("photos");
    let photos: Vec<PathBuf> = (0..5000)
        .map(|i| photo_jpeg(&dir, &format!("s{i:04}.jpg"), 64, 48))
        .collect();
    let s = session_for(&f, photos, ex::Purpose::Sns);
    let t0 = Instant::now();
    let mut sess = f.app.sessions().open(&s.id).unwrap().session;
    let load = t0.elapsed().as_secs_f64();
    let t1 = Instant::now();
    f.app.sessions().save(&mut sess).unwrap();
    let save = t1.elapsed().as_secs_f64();
    eprintln!("perf: T-P-07 load_secs={load:.2} save_secs={save:.2}");
    assert!(
        load <= 3.0 && save <= 3.0,
        "読み込み {load:.2}s、保存 {save:.2}s（CI の上限 3s、目安 2s）"
    );
    cleanup(f);
}

/// T-P-05：作品1万件の一覧の最初の表示が2秒以内（第10章 3.4。実機のスクロールは L6）。500枚の格子は、500枚の作業を
/// 作る T-P-02 の試験で測る（app-client の段1設計 決め167）。
#[test]
#[ignore]
fn t_p_05_list_of_10000_works_within_2s() {
    let f = fx();
    let s = session_for(&f, photos_24mp(&f, 1), ex::Purpose::Sns);
    ex::auto_place_all(&f.app, &s.id).unwrap();
    export_and_wait(&f, &s);
    // 作品データが要るので詳細の畳み（一覧は要約。app-client の決め76）
    let one = f
        .app
        .works
        .works(&core_sign::works::Query::default())
        .remove(0)
        .data;
    for i in 1..10_000u64 {
        let mut d = one.clone();
        let id = core_common::ids::WorkId::from_bits(i);
        d.id = core_sign::model::WorkIdRecord::of(id);
        f.app.works.append_work(&d, 2026).unwrap();
    }
    let t0 = Instant::now();
    let n = works::list_works(&f.app, &core_sign::works::Query::default()).len();
    let secs = t0.elapsed().as_secs_f64();
    eprintln!("perf: T-P-05 list_10000_secs={secs:.2} n={n}");
    assert!(n >= 10_000);
    assert!(secs <= 3.0, "一覧 {secs:.2}s（CI の上限 3s、目安 2s）");
    cleanup(f);
}

/// T-P-06：5GB の控えが15分以内（第8章 5.2）。原本を含める控え（大きいのは原本）。
#[test]
#[ignore]
fn t_p_06_backup_of_5gb_within_15min() {
    let f = fx();
    let s = session_for(&f, photos_24mp(&f, 1), ex::Purpose::Sns);
    ex::auto_place_all(&f.app, &s.id).unwrap();
    export_and_wait(&f, &s);
    // 5GB 分の原本（圧縮の効かない中身。ファイルごとに種を変えて別々の中身にする）を、書き出した作品を写した
    // 作品の原本として足す。控えに入る原本は作品の要約の原本だけで、同じ中身は SHA-256 の名で1つになる
    // （app-client の段1設計 決め136）
    let one = f
        .app
        .works
        .works(&core_sign::works::Query::default())
        .remove(0)
        .data;
    let orig = f.root.join("originals");
    std::fs::create_dir_all(&orig).unwrap();
    for i in 0..640u32 {
        let chunk: Vec<u8> = (0..(8u32 << 20))
            .map(|j| ((j ^ (i << 23)).wrapping_mul(2654435761) >> 13) as u8)
            .collect();
        let path = orig.join(format!("o{i:03}.bin"));
        std::fs::write(&path, &chunk).unwrap();
        let mut d = one.clone();
        let id = core_common::ids::WorkId::from_bits(1 + u64::from(i));
        d.id = core_sign::model::WorkIdRecord::of(id);
        d.original.sha256 = core_common::hash::hex(&core_common::hash::sha256(&chunk));
        d.original.path = path.to_string_lossy().into_owned();
        d.original.versions.clear();
        f.app.works.append_work(&d, 2026).unwrap();
    }
    let dest = f.root.join("usb");
    std::fs::create_dir_all(&dest).unwrap();
    let added = backup::add_destination(
        &f.app,
        DestKind::Removable {
            label: "USB".into(),
        },
        Some(&dest),
    )
    .unwrap();
    backup::set_backup_options(&f.app, true).unwrap();
    let t0 = Instant::now();
    let core_backup::writer::BackupOutcome::Written { file } = backup::create_backup(
        &f.app,
        &added.dest.id,
        Some("correct horse battery staple 2026"),
    )
    .unwrap() else {
        panic!("the first backup is written");
    };
    let secs = t0.elapsed().as_secs_f64();
    eprintln!("perf: T-P-06 backup_secs={secs:.1} size={}", file.size);
    assert!(
        file.size >= 5u64 << 30,
        "控えの大きさ {}（原本 5GiB が入るはず）",
        file.size
    );
    assert!(
        secs <= 22.5 * 60.0,
        "5GB の控え {:.0}分（CI の上限 22.5分、目安 15分）",
        secs / 60.0
    );
    cleanup(f);
}
