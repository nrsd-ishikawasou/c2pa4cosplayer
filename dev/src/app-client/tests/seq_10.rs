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
    let op = core_work::EditOp::SetBlockScale {
        block: block.clone(),
        scale: 1.5,
    };
    editor::apply_edit(&f.app, &target, &op).unwrap();
    fixture("apply_edit", &());
    let h = editor::history(&f.app, &target);
    fixture("history", &h);
    assert_eq!(h.len(), 1);
    let u = editor::undo(&f.app, &target).unwrap();
    fixture("undo", &u);
    let r = editor::redo(&f.app, &target).unwrap();
    fixture("redo", &r);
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
    // 持ち込み
    // 範囲は `..` を含む道を断るので、選んだファイルと同じく正規の道にする（第1章 6.2）
    let font = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../assets/fonts/klee-one/KleeOne-Regular.ttf")
        .canonicalize()
        .unwrap();
    pick(&f.app, &font);
    let fam = editor::import_font(&f.app, &font).unwrap();
    fixture("import_font", &fam);
    let glyphs = editor::missing_glyphs(&f.app, "あいう abc", Some(&fam), false);
    fixture("missing_glyphs", &glyphs);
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
    assert_clean(&f);
    cleanup(f);
}
