// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! L1 S-10 画像編集とテンプレート（T-L1-10）：操作の列と履歴、プレビュー（まとまりの画像はキャッシュの PNG）、フォント・画像の層の持ち込み、受け渡しの往復。

use app_client::commands::{editor, startup as st};
use app_client::startup::Startup;
use app_client::testing::*;

#[test]
fn s10_template_edit_preview_import_export_roundtrip() {
    let f = fx();
    Startup::run(&f.app).unwrap();
    create_identity(&f);
    st::record_consent(&f.app, "1", true).unwrap();
    let list0 = editor::templates_list(&f.app);
    fixture("templates_list", &list0);
    let t = editor::templates_create(&f.app).unwrap();
    fixture("templates_create", &t);
    let target = editor::EditTarget::Template { id: t.id };
    editor::open_edit(&f.app, &target).unwrap();
    fixture("open_edit", &());
    let sample = photo_jpeg(&f.root.join(PHOTOS), "s.jpg", 640, 480);
    editor::set_sample_photo(&f.app, &t.id, "bright", &sample).unwrap();
    fixture("set_sample_photo", &());
    let block = t.blocks[0].id.clone();
    let scale_of = || {
        editor::edit_document(&f.app, &target)
            .unwrap()
            .template
            .blocks
            .iter()
            .find(|b| b.id == block)
            .unwrap()
            .scale
    };
    let s0 = scale_of();
    let op = core_work::EditOp::SetBlockScale {
        block: block.clone(),
        scale: 1.5,
    };
    editor::apply_edit(&f.app, &target, &op).unwrap();
    fixture("apply_edit", &());
    // 同じ鍵の続けた入力は1段に畳む（第4章 10.2。段1設計 決め158）
    let op2 = core_work::EditOp::SetBlockScale {
        block: block.clone(),
        scale: 1.7,
    };
    editor::apply_edit(&f.app, &target, &op2).unwrap();
    let h = editor::history(&f.app, &target);
    fixture("history", &h);
    assert_eq!(h.len(), 1, "畳む");
    assert_eq!(scale_of(), 1.7);
    let u = editor::undo(&f.app, &target).unwrap();
    fixture("undo", &u);
    assert_eq!(scale_of(), s0, "畳んだ1段で初めに戻る");
    let r = editor::redo(&f.app, &target).unwrap();
    fixture("redo", &r);
    assert_eq!(scale_of(), 1.7);
    // 鍵の違う操作は別の段
    let rot = core_work::EditOp::SetBlockRotation {
        block: block.clone(),
        rotation: 10.0,
    };
    editor::apply_edit(&f.app, &target, &rot).unwrap();
    assert_eq!(editor::history(&f.app, &target).len(), 2);
    let first = editor::history(&f.app, &target)[0].0.seq;
    let g = editor::goto(&f.app, &target, core_common::num::U64(first)).unwrap();
    fixture("goto", &g);
    // プレビュー：まとまりの透過の画像は PNG のファイル（第17稿 5.5）
    let vp = core_work::Viewport {
        width: 640,
        height: 480,
        scale: 1.0,
        origin: (0, 0),
    };
    let pv = editor::preview(&f.app, &target, &vp, Some("bright")).unwrap();
    fixture("preview", &pv);
    assert!(!pv.blocks.is_empty());
    assert!(pv
        .blocks
        .iter()
        .all(|b| b.path.exists() && std::fs::read(&b.path).unwrap().starts_with(b"\x89PNG")));
    // 段1設計 決め118：原本の大きさを返す（画面が倍率を原本の画素で数える）。PNG の名は中身の印で、同じ絵は同じ道
    assert_eq!(pv.photo_px, (640, 480));
    let same = editor::preview(&f.app, &target, &vp, Some("bright")).unwrap();
    assert_eq!(same.blocks[0].path, pv.blocks[0].path, "同じ絵は同じ道");
    // 画面の ICC（第4章 9.4・14.3。段1設計 決め117）：試験の橋は既定で ICC が無い（sRGB）ので、プレビューの後の
    // `display_changed` は偽。窓の画面の名と ICC を置くと1度だけ真になり、次のプレビューはその ICC の色空間で作って埋め込む
    let changed = editor::display_changed(&f.app);
    fixture("display_changed", &changed);
    assert!(!changed);
    let adobe = core_image::color::adobe_rgb_icc().unwrap();
    *f.os.display.lock().unwrap() = (Some("DP-1".into()), Some(adobe.clone()));
    assert!(editor::display_changed(&f.app));
    assert!(!editor::display_changed(&f.app));
    let pvd = editor::preview(&f.app, &target, &vp, Some("bright")).unwrap();
    let shown = core_image::Decoder::decode(pvd.photo_preview.as_ref().unwrap()).unwrap();
    assert_eq!(shown.icc.as_deref(), Some(&adobe[..]), "画面の ICC で作る");
    // 窓の画面の名が取れない間（殻で主スレッドが塞がっている時）は、前のプレビューに名があれば「変わった」と言わない
    // （名を使わない道の ICC と比べて描き直しを続けない。段1設計 決め117 (d)）
    *f.os.display.lock().unwrap() = (None, Some(core_image::color::srgb_icc().unwrap()));
    assert!(
        !editor::display_changed(&f.app),
        "名が取れない時は変わったと言わない"
    );
    *f.os.display.lock().unwrap() = (None, None);
    // 左へずらした見え方でも、絵の外接の矩形と寄せ・当たりの枠は同じだけずれる（負の値を0に丸めない。
    // 段2設計 DC17）
    let b0 = &pv.blocks[0];
    let vp2 = core_work::Viewport {
        origin: (b0.x.max(0) as u32 + 10, 0),
        ..vp
    };
    let pv2 = editor::preview(&f.app, &target, &vp2, Some("bright")).unwrap();
    let b = pv2.blocks.iter().find(|x| x.id == b0.id).unwrap();
    assert!(b.x < 0, "外接の矩形が見え方の左にはみ出す");
    assert!(((b.x - b0.x) as f32 - (b.frame.x - b0.frame.x)).abs() <= 1.0);
    // 配置の知らせは種類の名と足りない字（Rust の字でなく。画面が文言を引く。段1設計 決め90）
    let layer = t.blocks[0].layers[0].id.clone();
    let set = core_work::EditOp::SetText {
        layer,
        content: "\u{13000}".into(),
    };
    editor::apply_edit(&f.app, &target, &set).unwrap();
    let pv3 = editor::preview(&f.app, &target, &vp, Some("bright")).unwrap();
    let miss = pv3
        .issues
        .iter()
        .find(|i| i.kind == "MissingGlyph")
        .expect("足りない字の知らせ");
    assert_eq!(miss.chars, vec!["\u{13000}".to_string()]);
    assert!(!miss.block.is_empty());
    // 決め118：中身が変われば別の道（画面の <img> が読み直す。同じ道に上書きすると描き直した絵が出なかった）
    let b3 = pv3.blocks.iter().find(|x| x.id == b0.id).unwrap();
    assert_ne!(b3.path, b0.path, "中身が変われば別の道");
    // 今の答えに無い60秒より前の PNG は消し、新しい物は残す（画面がまだ読んでいない前の答えの絵を消さない）
    let dir = b3.path.parent().unwrap();
    let old = dir.join("block-old-000000000000.png");
    let fresh = dir.join("block-fresh-000000000000.png");
    std::fs::write(&old, b"x").unwrap();
    std::fs::write(&fresh, b"x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(120))
        .unwrap();
    editor::preview(&f.app, &target, &vp, Some("bright")).unwrap();
    assert!(!old.exists(), "古い PNG は消す");
    assert!(fresh.exists(), "新しい PNG は残す");
    editor::undo(&f.app, &target).unwrap();
    // 持ち込み
    // 範囲は `..` を含む道を断るので、選んだファイルと同じく正規の道にする（第1章 6.2）
    let font = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../assets/fonts/klee-one/KleeOne-Regular.ttf")
        .canonicalize()
        .unwrap();
    pick(&f.app, &font);
    let fam = editor::import_font(&f.app, &font).unwrap();
    fixture("import_font", &fam);
    let spec = |name: &str, sha256: Option<String>| core_render::style::FontRefSpec {
        name: name.into(),
        sha256,
    };
    let glyphs = editor::missing_glyphs(&f.app, "あいう abc", vec![spec(&fam, None)], false);
    fixture("missing_glyphs", &glyphs);
    // 決め91：足りない字の命令は配置と同じ鎖（書式の全部のフォント）で見る。持ち込みの2つ目のフォントにだけ有る
    // U+4E4A「乊」は足りない字にしない（今までは最初のフォントの名と既定の並びだけを見た）
    let rh_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../assets/fonts/resource-han-rounded-cn/ResourceHanRoundedCN-Regular.ttf")
        .canonicalize()
        .unwrap();
    pick(&f.app, &rh_path);
    let rh = editor::import_font(&f.app, &rh_path).unwrap();
    let sha = editor::fonts_list(&f.app)
        .into_iter()
        .find(|x| x.family == rh && !x.bundled)
        .unwrap()
        .sha256;
    let both = vec![spec("Klee One", None), spec(&rh, Some(sha))];
    assert!(editor::missing_glyphs(&f.app, "\u{4E4A}", both, false).is_empty());
    assert_eq!(
        editor::missing_glyphs(&f.app, "\u{4E4A}", vec![spec("Klee One", None)], false),
        vec!['\u{4E4A}']
    );
    let layer_img = photo_jpeg(&f.root.join("layers"), "logo.jpg", 64, 64);
    let asset = editor::import_layer_image(&f.app, &layer_img).unwrap();
    fixture("import_layer_image", &asset);
    let saved = editor::save_template(&f.app, &t.id).unwrap();
    fixture("save_template", &saved);
    assert!(saved.version >= t.version);
    // 一覧の操作と受け渡し
    let dup = editor::templates_duplicate(&f.app, &t.id).unwrap();
    fixture("templates_duplicate", &dup);
    editor::templates_rename(&f.app, &dup.id, "写し").unwrap();
    fixture("templates_rename", &());
    editor::templates_reorder(&f.app, &[dup.id, t.id]).unwrap();
    fixture("templates_reorder", &());
    let before = editor::templates_list(&f.app)
        .into_iter()
        .find(|x| x.id == dup.id)
        .unwrap();
    let out = f.root.join("tpl");
    let file = editor::templates_export(&f.app, &dup.id, &out, false).unwrap();
    fixture("templates_export", &file);
    editor::templates_delete(&f.app, &dup.id).unwrap();
    fixture("templates_delete", &());
    let imported = editor::templates_import(&f.app, &file);
    fixture("templates_import", &imported);
    assert!(matches!(
        imported,
        core_work::templates::ImportTplResult::Imported(_)
    ));
    let back = editor::templates_list(&f.app)
        .into_iter()
        .find(|x| x.id == dup.id)
        .expect("往復で戻る");
    assert_eq!(back.name, "写し");
    // 受け渡しの往復で同じ中身（段1設計 決め158。並びと最後に使った日時はテンプレートの外の記録）
    assert_eq!(
        serde_json::to_value(&back).unwrap(),
        serde_json::to_value(&before).unwrap()
    );
    assert_clean(&f);
    cleanup(f);
}
