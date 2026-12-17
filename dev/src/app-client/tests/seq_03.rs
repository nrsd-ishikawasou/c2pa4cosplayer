// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-03 書き出し（T-L1-03）：写真の取り込みから14段まで。SNS 用・受け渡し用・両方、取り消し、再開。出力を G-13 で確かめて告知コードが出る。

use std::path::PathBuf;

use app_client::commands::{editor, exporting as ex, home, startup as st, works};
use app_client::events::Event as Ev;
use app_client::startup::Startup;
use app_client::testing::*;
use core_work::presets::PresetId;

/// 裏のスレッドが終わるまで（動作中の印が消えるまで）。`expect_progress` なら進みの知らせも1度は来る
/// （残りが無い再開は全部を飛ばして知らせを出さずに終わる。2026-12-10 の workspace の試験で時機の競り合いとして露呈）。
fn wait_export(f: &Fx, id: &uuid::Uuid, expect_progress: bool) {
    let mut saw_progress = false;
    for _ in 0..900 {
        if f.sink
            .take()
            .iter()
            .any(|e| matches!(e, Ev::Progress { op, .. } if op == "export"))
        {
            saw_progress = true;
        }
        if !ex::export_result(&f.app, id).unwrap().running {
            assert!(saw_progress || !expect_progress, "進みの知らせが来る");
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    panic!("書き出しが終わらない");
}

fn session(f: &Fx, photos: Vec<PathBuf>, purpose: ex::Purpose) -> ex::SessionView {
    let t = editor::templates_create(&f.app).unwrap();
    ex::create_session(
        &f.app,
        &ex::CreateSessionInput {
            name: "撮影".into(),
            photos,
            template_id: t.id,
            purpose,
            shoot: Some("夏".into()),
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

#[test]
fn s03_export_sns_and_delivery_then_inspect() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let dir = f.root.join(PHOTOS);
    let p1 = photo_jpeg(&dir, "a.jpg", 640, 480);
    let p2 = photo_jpeg(&dir, "b.jpg", 480, 640);
    // S-03a
    let probes = ex::probe_photos(&f.app, &[p1.clone(), p2.clone(), p1.clone()]);
    fixture("probe_photos", &probes);
    assert_eq!(probes.len(), 2);
    let presets = ex::list_presets(&f.app);
    fixture("list_presets", &presets);
    assert!(presets.iter().any(|p| p.id == PresetId::X));
    let s = session(&f, vec![p1.clone(), p2.clone()], ex::Purpose::Both);
    fixture("create_session", &s);
    assert_eq!(s.photo_count, 2);
    let opened = ex::open_session(&f.app, &s.id).unwrap();
    fixture("open_session", &opened);
    // S-03b
    let grid = ex::session_grid(&f.app, &s.id);
    fixture("session_grid", &grid);
    assert_eq!(grid.photos.len(), 2);
    ex::auto_place_all(&f.app, &s.id).unwrap();
    fixture("auto_place_all", &());
    assert!(f
        .sink
        .take()
        .iter()
        .any(|e| matches!(e, Ev::SaveState { ok: true, .. })));
    ex::bulk_edit(&f.app, &s.id, &[0, 1], &core_work::BulkOp::AutoPlace).unwrap();
    fixture("bulk_edit", &());
    let adopted = ex::adopt_template_version(&f.app, &s.id).unwrap();
    fixture("adopt_template_version", &adopted);
    // S-03c
    let opts = ex::get_scope_options(&f.app).unwrap();
    fixture("get_scope_options", &opts);
    assert!(!opts.bases.is_empty());
    // 同封する国は包みの国の文書から（`texts/country.JP.ja.md` の形。段1設計 決め174）。一覧から選んで渡す
    let countries = ex::available_countries(&f.app);
    fixture("available_countries", &countries);
    assert!(
        countries.contains(&"JP".to_string()),
        "同封できる国の一覧に JP が無い：{countries:?}"
    );
    assert_eq!(opts.countries, countries);
    let jp: Vec<String> = countries.iter().filter(|c| *c == "JP").cloned().collect();
    let scoped = ex::set_scope(&f.app, &s.id, &opts.bases[0].id, &jp).unwrap();
    fixture("set_scope", &scoped);
    assert!(scoped.rights.is_some());
    let enc = ex::preview_enclosure(&f.app, &s.id).unwrap();
    fixture("preview_enclosure", &enc);
    assert!(
        enc.iter().any(|(n, _)| n.starts_with("00_RIGHTS")),
        "{enc:?}"
    );
    // S-03d
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    let pre = ex::precheck(&f.app, &s.id, Some(&out)).unwrap();
    fixture("precheck", &pre);
    assert!(pre.can_start, "{:?}", pre.issues);
    ex::start_export(&f.app, &s.id, &out).unwrap();
    fixture("start_export", &());
    wait_export(&f, &s.id, true);
    let r = ex::export_result(&f.app, &s.id).unwrap();
    fixture("export_result", &r);
    assert!(r.failures.is_empty(), "{:?}", r.failures);
    assert_eq!(r.exported.len(), 4, "2枚 × SNS 用と受け渡し用");
    assert!(ex::platform_residual(&f.app, &PresetId::X).is_some());
    fixture(
        "platform_residual",
        &ex::platform_residual(&f.app, &PresetId::X),
    );
    ex::open_output_folder(&f.app, &out).unwrap();
    fixture("open_output_folder", &());
    // 作品データは出力ごとに1行。受け渡しのフォルダーに 00_INDEX.txt と同封文書
    let all = works::list_works(&f.app, &core_sign::works::Query::default());
    fixture("list_works", &all);
    assert_eq!(all.len(), 4);
    let delivery_dir = r
        .output_dirs
        .iter()
        .find(|d| d.join("00_INDEX.txt").exists())
        .expect("受け渡しのフォルダー");
    assert!(
        delivery_dir.join("00_RIGHTS_README.txt").exists()
            && delivery_dir.join("00_RIGHTS.json").exists(),
        "同封文書（第5章 3）"
    );
    // G-13 で確かめると自分のルートと告知コード（第1章 14.2 の4）。一覧は要約なので、出力の場所は詳細から
    // 受け渡し用の作品を名指しで開く（一覧の先頭は同じ秒に作った作品の並びで入れ替わり、fixture が揺れる。段1設計 決め108）
    let detail = all
        .iter()
        .map(|s| works::work_detail(&f.app, &s.id).unwrap())
        .find(|d| d.data.stream == core_sign::model::Stream::Delivery)
        .expect("受け渡し用の作品");
    let w = &detail.data;
    let out_file = PathBuf::from(&w.output.locations[0]).join(&w.output.file_name);
    let insp = works::inspect_image(&f.app, &out_file).unwrap();
    fixture("inspect_image", &insp);
    assert_eq!(
        insp.existing,
        core_sign::inspector::ExistingSignature::OwnRoot
    );
    assert!(insp.expected_notice_code.is_some());
    assert!(insp.watermark_id.is_some());
    fixture("work_detail", &detail);
    assert_eq!(
        home::home_summary(&f.app).pending_timestamps,
        4,
        "オフラインは時刻証明が保留"
    );
    home::session_rename(&f.app, &s.id, "夏の撮影").unwrap();
    fixture("session_rename", &());
    assert_eq!(ex::open_session(&f.app, &s.id).unwrap().name, "夏の撮影");
    let s2 = session(&f, vec![p1.clone()], ex::Purpose::Sns);
    home::session_delete(&f.app, &s2.id).unwrap();
    fixture("session_delete", &());
    assert!(ex::open_session(&f.app, &s2.id).is_err());
    assert_clean(&f);
    cleanup(f);
}

/// S-03e：取り消しは写真の境で止まり一時の名前が残らない。再開は済んだ分を飛ばす。
#[test]
fn s03e_cancel_then_resume_skips_done() {
    let f = build("0.1.0", true);
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    let dir = f.root.join(PHOTOS);
    let photos: Vec<PathBuf> = (0..4)
        .map(|i| photo_jpeg(&dir, &format!("p{i}.jpg"), 320 + i * 8, 240))
        .collect();
    let s = session(&f, photos, ex::Purpose::Sns);
    ex::auto_place_all(&f.app, &s.id).unwrap();
    let out = f.root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    ex::cancel_export(&f.app);
    fixture("cancel_export", &());
    // 裏のスレッドの終わり（取り消しか完了）
    for _ in 0..900 {
        if !ex::export_result(&f.app, &s.id).unwrap().running {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let r1 = ex::export_result(&f.app, &s.id).unwrap();
    assert!(!r1.running);
    assert!(
        f.app.export_queue.temps().is_empty(),
        "一時の名前が残らない"
    );
    let done1 = r1.exported.len();
    // 再開：済んだ分は飛ばす
    let sum = home::home_summary(&f.app);
    fixture("home_summary", &sum);
    f.sink.take();
    ex::start_export(&f.app, &s.id, &out).unwrap();
    // 取り消しが最初の束の後に効いた時は残りが無く、再開は進みの知らせを出さずに終わる
    wait_export(&f, &s.id, done1 < 4);
    let r2 = ex::export_result(&f.app, &s.id).unwrap();
    assert!(r2.failures.is_empty(), "{:?}", r2.failures);
    assert_eq!(r2.exported.len(), 4);
    assert!(r2.exported.len() >= done1);
    assert_eq!(
        works::list_works(&f.app, &core_sign::works::Query::default()).len(),
        4,
        "作品データは1枚1行（再開で重ならない）"
    );
    assert_clean(&f);
    cleanup(f);
}

/// 画面（G-08 の `effectiveDest`）は写真のフォルダーの親を書き出し先として明示で送る。写真だけを選んだ時（落とした・
/// 2つ目の起動の引数）もその既定は範囲に入り、既定でも選んだ物でもない道は INP-020（段1設計 決め75。L4 の流れ3で露見）。
#[test]
fn s03_screen_sends_the_default_dest() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    // 試験の根は丸ごと範囲に入るので、写真は根の外に置き、写真のファイルだけを範囲に足す
    let outside = tempdir();
    let shoot = outside.join("shoot");
    let photos: Vec<PathBuf> = (0..2)
        .map(|i| photo_jpeg(&shoot.join("photos"), &format!("p{i}.jpg"), 320, 240))
        .collect();
    for p in &photos {
        pick(&f.app, p);
    }
    let t = editor::templates_create(&f.app).unwrap();
    let input = |dest: PathBuf| ex::CreateSessionInput {
        name: "撮影".into(),
        photos: photos.clone(),
        template_id: t.id,
        purpose: ex::Purpose::Sns,
        shoot: None,
        id_in_filename: true,
        presets: vec![],
        coholder: None,
        grant_id: None,
        dest: Some(dest),
        editing: false,
        role: None,
    };
    let e = ex::create_session(&f.app, &input(outside.clone())).unwrap_err();
    assert_eq!(e.number_text(), "INP-020", "既定でも選んだ物でもない");
    let s = ex::create_session(&f.app, &input(shoot.clone()))
        .expect("写真のフォルダーの親（既定）は範囲に入る");
    assert_eq!(s.id.get_version_num(), 7);
    let _ = std::fs::remove_dir_all(&outside);
    cleanup(f);
}
