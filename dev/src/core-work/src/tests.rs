// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。写真と素材は core-image で作り、フォントは assets/fonts、自動配置のモデルは assets/models/u2netp.onnx を使う。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use core_common::error::Category;
use core_common::ids::WorkId;
use core_common::text::Lang;
use core_image::encode::{EncodeSettings, Encoder};
use core_image::resample::Size;
use core_image::{Format, Image};
use core_ref::bundle::{FileEntry, Index};
use core_ref::RefBundle;
use core_render::contrast::Wcag;
use core_render::layout::Rect;
use core_render::shape::HarfRustShaper;
use core_render::snapshot::{Layer, LayerKind, TextLayer};
use core_render::style::{Anchor, Color, ColorSpec, Direction, Placement, TextStyle, Tiling};
use core_render::Fonts;
use core_store::schema::Schema;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::editor::{
    apply_to_photo, apply_to_template, apply_to_template_kept, format_date, image_layer,
    inserts_for, layer_center, layout_template, snapshot_for, BulkOp, EditOp, Editor, RenderCtx,
    Target, Viewport,
};
use crate::exporting::Exporting;
use crate::history::{History, HistoryTarget};
use crate::jsonpatch;
use crate::merge::Merge;
use crate::model::*;
use crate::presets::{ExportPreset, PresetId};
use crate::saliency::{Placer, ProbMap, SimplePlacer, U2netp, MODEL_SIDE};
use crate::sessions::{Issue, Sessions};
use crate::templates::{default_fonts, ImportTplResult, Templates};
use crate::SAMPLE_WORK_ID;

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("work")
}

fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let mut f = Fonts::new();
        f.load_bundled(&assets()).unwrap();
        f
    })
}

fn schema() -> Arc<Schema> {
    Arc::new(Schema::new())
}

fn ctx(data_dir: &Path) -> RenderCtx<'static> {
    RenderCtx {
        fonts: fonts(),
        shaper: &HarfRustShaper,
        contrast: &Wcag,
        lang: Lang::Ja,
        assets_dir: data_dir.join("assets"),
    }
}

/// 試験の写真（左が暗く右が明るい）。
fn photo_image(w: u32, h: u32) -> Image {
    let mut rgb = Vec::with_capacity((w * h * 3) as usize);
    for _y in 0..h {
        for x in 0..w {
            let v = if x < w / 2 { 30 } else { 230 };
            rgb.extend_from_slice(&[v, v, v]);
        }
    }
    Image::new_rgb8(w, h, rgb)
}

fn write_jpeg(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let bytes = Encoder::encode(
        &photo_image(w, h),
        Format::Jpeg,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn write_png(dir: &Path, name: &str, w: u32, h: u32) -> PathBuf {
    let bytes = Encoder::encode(
        &photo_image(w, h),
        Format::Png,
        &EncodeSettings::for_social(),
        None,
    )
    .unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn text_layer(id: &str, content: &str) -> Layer {
    Layer {
        id: id.into(),
        name: id.into(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.0),
        rotation: 0.0,
        kind: LayerKind::Text {
            text: TextLayer {
                content: content.into(),
                style: TextStyle {
                    fonts: default_fonts(Lang::Ja),
                    ..TextStyle::default()
                },
                date_format: Default::default(),
                account_url: None,
            },
        },
    }
}

fn insert_ctx() -> InsertContext {
    InsertContext {
        handle: "あや".into(),
        role: Role::Cosplayer,
        accounts: vec!["https://x.com/aya".into()],
        grantor: None,
        grant_id: None,
        coholder: Some(WorkParty {
            handle: "カメラマン".into(),
            notice_code: "NRSD-AAAAA-AAAAA-AAAAA-AAAAA".into(),
        }),
        coholder_role: Some(Role::Photographer),
        shoot: Some("秋の撮影".into()),
        export_date: "2026-10-03".into(),
        license_short: Some("P1".into()),
        work_id: SAMPLE_WORK_ID.into(),
    }
}

struct Fx {
    dir: PathBuf,
    templates: Templates,
    sessions: Sessions,
}

impl Fx {
    fn new() -> Fx {
        let dir = tempdir();
        for d in ["templates", "assets", "sessions"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        Fx {
            templates: Templates::new(&dir, schema()),
            sessions: Sessions::new(&dir, schema()),
            dir,
        }
    }
    fn photos(&self, n: usize) -> Vec<PathBuf> {
        let pd = self.dir.join("photos");
        std::fs::create_dir_all(&pd).unwrap();
        (0..n)
            .map(|i| write_jpeg(&pd, &format!("IMG_{i:04}.jpg"), 640, 480))
            .collect()
    }
    fn session(&self, n: usize) -> Session {
        let t = self.templates.create(Lang::Ja).unwrap();
        self.sessions
            .create(
                "作業1",
                &self.photos(n),
                &t,
                vec![ExportPreset::builtin()[0].clone()],
                true,
                insert_ctx(),
            )
            .unwrap()
    }
}

// ---- jsonpatch / history

/// 試験の段の説明（鍵だけ）。
fn lbl(key: &str) -> crate::history::StepLabel {
    crate::history::StepLabel {
        key: key.into(),
        args: BTreeMap::new(),
        scope: crate::history::StepScope::Template,
    }
}

#[test]
fn jsonpatch_diff_apply_roundtrip() {
    let a = json!({"a": 1, "b": {"c": [1, 2], "d": "x"}, "e": true});
    let b = json!({"a": 2, "b": {"c": [1, 3], "f": null}, "g": "new"});
    let fwd = jsonpatch::diff(&a, &b);
    let back = jsonpatch::diff(&b, &a);
    let mut v = a.clone();
    assert!(jsonpatch::apply(&mut v, &fwd));
    assert_eq!(v, b);
    assert!(jsonpatch::apply(&mut v, &back));
    assert_eq!(v, a);
    assert!(!jsonpatch::apply(
        &mut v,
        &[jsonpatch::Op::Remove {
            path: "/nope/x".into()
        }]
    ));
}

#[test]
fn history_undo_redo_goto_and_log() {
    let dir = tempdir();
    let h = History::new(200);
    let t = HistoryTarget::Session(Uuid::now_v7());
    h.open(t.clone(), &dir.join("history.log")).unwrap();
    let mut doc = json!({"n": 0});
    for i in 1..=3 {
        let before = doc.clone();
        doc["n"] = json!(i);
        h.record(&t, &before, &doc, &lbl(&format!("step {i}")), None)
            .unwrap();
    }
    assert_eq!(h.position(&t), (3, 3));
    assert!(h.undo(&t, &mut doc).is_some());
    assert_eq!(doc["n"], 2);
    assert!(h.redo(&t, &mut doc).is_some());
    assert_eq!(doc["n"], 3);
    assert!(h.goto(&t, 1, &mut doc));
    assert_eq!(doc["n"], 1);
    let list = h.list(&t);
    assert_eq!(list.len(), 3);
    assert_eq!(list.iter().filter(|(_, active)| *active).count(), 1);
    // 取り消した後の新しい操作で、やり直しの分は消える（第4章 10.3）。
    let before = doc.clone();
    doc["n"] = json!(10);
    h.record(&t, &before, &doc, &lbl("new"), None).unwrap();
    assert_eq!(h.position(&t), (2, 2));
    assert!(h.redo(&t, &mut doc).is_none());
    // log を読み直しても同じ。
    let h2 = History::new(200);
    h2.open(t.clone(), &dir.join("history.log")).unwrap();
    assert_eq!(h2.position(&t), (2, 2));
    let mut d2 = json!({"n": 10});
    h2.undo(&t, &mut d2);
    assert_eq!(d2["n"], 1);
}

#[test]
fn history_coalesces_and_caps() {
    let h = History::new(50);
    let t = HistoryTarget::Template(Uuid::now_v7());
    let mut doc = json!({"x": 0});
    for i in 1..=3 {
        let before = doc.clone();
        doc["x"] = json!(i);
        h.record(&t, &before, &doc, &lbl("drag"), Some("move:b"))
            .unwrap();
    }
    assert_eq!(h.position(&t), (1, 1), "1秒以内の同じ鍵は1段");
    h.undo(&t, &mut doc);
    assert_eq!(doc["x"], 0);
    h.redo(&t, &mut doc);
    assert_eq!(doc["x"], 3);
    for i in 0..80 {
        let before = doc.clone();
        doc["y"] = json!(i);
        h.record(&t, &before, &doc, &lbl("y"), None).unwrap();
    }
    assert_eq!(h.position(&t).1, 50, "上限を超えたら古い段から消す");
}

/// 段1設計 決め55：段の上限は後から変えられ（設定 `edit.undo_steps`）、50〜1,000 に収まる。下げた後は次の段で古い段から
/// 消す（第4章 10.4）。
#[test]
fn set_limit_trims_on_next_push() {
    let h = History::new(60);
    let t = HistoryTarget::Template(Uuid::now_v7());
    let mut doc = json!({"y": 0});
    for i in 1..=60 {
        let before = doc.clone();
        doc["y"] = json!(i);
        h.record(&t, &before, &doc, &lbl("y"), None).unwrap();
    }
    assert_eq!(h.position(&t).1, 60);
    h.set_limit(50);
    assert_eq!(h.limit(), 50);
    let before = doc.clone();
    doc["y"] = json!(61);
    h.record(&t, &before, &doc, &lbl("y"), None).unwrap();
    assert_eq!(h.position(&t).1, 50, "下げた上限は次の段で効く");
    h.set_limit(10);
    assert_eq!(h.limit(), 50, "下の限り");
    h.set_limit(5000);
    assert_eq!(h.limit(), 1000, "上の限り");
}

#[test]
fn history_log_rewritten_when_over_twice_limit() {
    let dir = tempdir();
    let log = dir.join("history.log");
    let mut text = String::new();
    for i in 0..120 {
        text.push_str(
            &serde_json::to_string(&crate::history::HistoryStep {
                seq: i,
                at: String::new(),
                label: lbl(""),
                forward: vec![],
                back: vec![],
                coalesce_key: None,
                at_ms: 0,
            })
            .unwrap(),
        );
        text.push('\n');
    }
    std::fs::write(&log, text).unwrap();
    let h = History::new(50);
    let t = HistoryTarget::Session(Uuid::now_v7());
    h.open(t.clone(), &log).unwrap();
    assert_eq!(h.position(&t).1, 50);
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 50);
}

// ---- templates

#[test]
fn templates_create_list_save_versions() {
    // 既定のテンプレートの名と写しの後ろの字は文言のファイルから引く（段1設計 決め65）
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
    let fx = Fx::new();
    let a = fx.templates.create(Lang::Ja).unwrap();
    assert_eq!(a.name, "名前だけ");
    assert_eq!(a.version, 1);
    assert_eq!(a.blocks[0].anchor, Anchor::BottomRight);
    let b = fx.templates.duplicate(&a.id, Lang::Ja).unwrap();
    assert!(b.name.ends_with("（写し）"));
    let list = fx.templates.list();
    assert_eq!(list.len(), 2);
    assert_eq!(list[0].id, b.id, "最近使った順");
    let mut t = fx.templates.load(&a.id).unwrap();
    fx.templates.draft_autosave(&t).unwrap();
    assert!(fx.templates.draft(&a.id).is_some());
    fx.templates.save(&mut t).unwrap();
    assert_eq!(t.version, 2);
    assert!(fx.templates.draft(&a.id).is_none(), "確定で下書きは消える");
    fx.templates.rename(&a.id, "新しい名前").unwrap();
    assert_eq!(fx.templates.load(&a.id).unwrap().name, "新しい名前");
    assert_eq!(fx.templates.load(&a.id).unwrap().version, 3);
    fx.templates.reorder(&[a.id, b.id]).unwrap();
    assert_eq!(fx.templates.list()[0].id, a.id, "並べ替えた順");
    fx.templates
        .set_sample_photo(&a.id, "bright", Path::new("/tmp/x.jpg"))
        .unwrap();
    assert_eq!(
        fx.templates.local(&a.id).sample_photos["bright"],
        "/tmp/x.jpg"
    );
    fx.templates.delete(&b.id).unwrap();
    assert_eq!(fx.templates.list().len(), 1);
    assert_eq!(Templates::bundled_templates(Lang::ZhHans).len(), 3);
    assert_eq!(default_fonts(Lang::ZhHans)[0].name, "LXGW WenKai Lite");
}

/// 段1設計 決め65：既定のテンプレートの名・まとまりの名・役割の区切りと、写しの名の後ろの字は、作る時の画面の言語の字
/// （仕様の第4章 8.4 の各言語の版の表）。英語の画面に日本語の名を作らない。
#[test]
fn bundled_templates_follow_the_display_language() {
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
    let cases = [
        (
            Lang::Ja,
            ["名前だけ", "撮影とコスプレイヤー", "名前と無断転載禁止"],
            ["クレジット", "注意書き"],
            "{coholder_role}：{coholder}",
            "（写し）",
        ),
        (
            Lang::En,
            [
                "Name only",
                "Photographer and cosplayer",
                "Name and no reposting",
            ],
            ["Credit", "Notice"],
            "{coholder_role}: {coholder}",
            " (copy)",
        ),
        (
            Lang::ZhHans,
            ["仅名字", "摄影与Cosplayer", "名字与禁止擅自转载"],
            ["署名", "注意事项"],
            "{coholder_role}：{coholder}",
            "（副本）",
        ),
    ];
    for (lang, names, blocks, role_line, suffix) in cases {
        let all = Templates::bundled_templates(lang);
        assert_eq!(
            all.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            names,
            "{lang:?}"
        );
        assert_eq!(all[0].blocks[0].name, blocks[0], "{lang:?}");
        assert_eq!(all[2].blocks[1].name, blocks[1], "{lang:?}");
        assert_eq!(all[2].blocks[1].layers[0].name, blocks[1], "{lang:?}");
        let LayerKind::Text { text } = &all[1].blocks[0].layers[0].kind else {
            panic!("the second template draws text");
        };
        assert_eq!(text.content, format!("{{handle}}\n{role_line}"), "{lang:?}");
        let fx = Fx::new();
        let a = fx.templates.create(lang).unwrap();
        let b = fx.templates.duplicate(&a.id, lang).unwrap();
        assert_eq!(b.name, format!("{}{suffix}", names[0]), "{lang:?}");
    }
}

#[test]
fn templates_export_import_results() {
    let fx = Fx::new();
    let png = write_png(&fx.dir, "logo.png", 64, 64);
    let sha = fx.templates.add_asset(&png).unwrap();
    assert!(fx.templates.asset_path(&sha).is_file());
    let mut t = fx.templates.create(Lang::Ja).unwrap();
    t.blocks[0].layers.push(Layer {
        id: "logo".into(),
        name: "ロゴ".into(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.05),
        rotation: 0.0,
        kind: LayerKind::Image {
            image: image_layer(&sha, 0.1),
        },
    });
    fx.templates.save(&mut t).unwrap();
    let out = tempdir();
    let file = fx.templates.export_tpl(&t.id, &out, false).unwrap();
    assert!(file.extension().unwrap() == "nrsdtpl");
    // 同じ版 → 既にある。
    assert!(matches!(
        fx.templates.import_tpl(&file),
        ImportTplResult::AlreadyHave
    ));
    // 別の端末（新しい置き場）に取り込む → 素材も入る。
    let other = Fx::new();
    match other.templates.import_tpl(&file) {
        ImportTplResult::Imported(it) => assert_eq!(it.id, t.id),
        r => panic!("{r:?}"),
    }
    assert!(other.templates.asset_path(&sha).is_file());
    assert!(other.templates.assets_gc_candidates(&[]).is_empty());
    // 手元の版を上げてから古いファイルを取り込む → 既にある。新しい版 → NewVersion。
    let mut mine = other.templates.load(&t.id).unwrap();
    other.templates.save(&mut mine).unwrap();
    assert!(matches!(
        other.templates.import_tpl(&file),
        ImportTplResult::AlreadyHave
    ));
    let mut newer = fx.templates.load(&t.id).unwrap();
    newer.version = 10;
    fx.templates.save(&mut newer).unwrap();
    let file2 = fx.templates.export_tpl(&t.id, &out, false).unwrap();
    assert!(matches!(
        other.templates.import_tpl(&file2),
        ImportTplResult::NewVersion(_)
    ));
    // 同じ版で中身が違う → 「（取り込み）」。
    let mut same_ver = other.templates.load(&t.id).unwrap();
    same_ver.name = "別の中身".into();
    other.templates.put_raw(&same_ver).unwrap();
    match other.templates.import_tpl(&file2) {
        ImportTplResult::ImportedAsCopy(c) => {
            assert!(c.name.ends_with("（取り込み）"));
            assert_ne!(c.id, t.id);
        }
        r => panic!("{r:?}"),
    }
    // 決まった名前でないファイルを含む ZIP は INP-016。
    let bad = out.join("bad.nrsdtpl");
    core_store::archive::zip_write(
        &bad,
        &[core_store::archive::Entry {
            path: "evil.txt".into(),
            bytes: b"x".to_vec(),
        }],
        core_store::archive::ZipLimits {
            max_entries: 50,
            max_total_bytes: 1 << 20,
        },
    )
    .unwrap();
    match other.templates.import_tpl(&bad) {
        ImportTplResult::Rejected(e) => assert_eq!((e.category, e.number), (Category::INP, 16)),
        r => panic!("{r:?}"),
    }
    // 消したテンプレートの素材は候補に。
    fx.templates.delete(&t.id).unwrap();
    assert_eq!(fx.templates.assets_gc_candidates(&[]), vec![sha.clone()]);
    assert!(fx.templates.assets_gc_candidates(&[sha]).is_empty());
}

#[test]
fn asset_rejects_bad_image() {
    let fx = Fx::new();
    let p = fx.dir.join("not.png");
    std::fs::write(&p, b"not an image").unwrap();
    let e = fx.templates.add_asset(&p).err().unwrap();
    assert_eq!(e.category, Category::IMG);
}

// ---- sessions

/// 段1設計 決め49：保存は、書く物のバイト列が今のファイルと違う写真の記録だけを書く（第4章 11.3「書く量は変更の量に
/// 比例し、写真の数に比例しない」）。置き換えたファイルは番号（inode）が変わる。
#[cfg(unix)]
#[test]
fn save_writes_only_changed_photo_records() {
    use std::os::unix::fs::MetadataExt as _;
    let fx = Fx::new();
    let mut s = fx.session(3);
    fx.sessions.save(&mut s).unwrap();
    let dir = fx.sessions.dir_of(&s.id).join("photos");
    let ino = |i: u32| {
        std::fs::metadata(dir.join(format!("{i}.json")))
            .unwrap()
            .ino()
    };
    let before: Vec<u64> = (0..3).map(ino).collect();
    s.photos[1].status = PhotoStatus::Edited;
    fx.sessions.save(&mut s).unwrap();
    let after: Vec<u64> = (0..3).map(ino).collect();
    assert_eq!(after[0], before[0], "変えていない写真は書かない");
    assert_ne!(after[1], before[1], "変えた写真は書く");
    assert_eq!(after[2], before[2], "変えていない写真は書かない");
    let opened = fx.sessions.open(&s.id).unwrap().session;
    assert_eq!(opened.photos[1].status, PhotoStatus::Edited);
}

/// 段1設計 決め49：控えの版は、保存の前の作業の全体（ヘッダと写真の記録の全部）を1つのファイル `versions/<連番>.json`
/// に書く（写真の数だけ書き切らない。第1章 10.2）。
#[test]
fn save_keeps_one_version_file() {
    let fx = Fx::new();
    let mut s = fx.session(3);
    fx.sessions.save(&mut s).unwrap();
    let vdir = fx.sessions.dir_of(&s.id).join("versions");
    assert!(
        !vdir.join("1").exists(),
        "写真ごとのファイルのフォルダーを作らない"
    );
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(vdir.join("1.json")).unwrap()).unwrap();
    assert_eq!(v["schema"], "nrsd.session_version/1");
    assert_eq!(v["work"]["id"], s.id.to_string());
    assert_eq!(v["photos"].as_array().unwrap().len(), 3);
}

#[test]
fn session_create_save_versions_and_open() {
    let fx = Fx::new();
    let mut s = fx.session(3);
    assert_eq!(s.photos.len(), 3);
    assert_eq!(s.photos[0].width, 640);
    assert_eq!(s.photos[0].status, PhotoStatus::Pending);
    assert_eq!(s.save_seq, 1);
    for _ in 0..7 {
        fx.sessions.save(&mut s).unwrap();
    }
    assert_eq!(s.save_seq, 8);
    assert_eq!(fx.sessions.versions(&s.id).len(), 5, "控えは5つ");
    let opened = fx.sessions.open(&s.id).unwrap().session;
    assert_eq!(opened.photos.len(), 3);
    assert_eq!(opened.save_seq, 8);
    let snap = fx.sessions.snapshot(&s.id);
    assert_eq!(snap.photos.len(), 3);
    assert_eq!(snap.photos[1].name, "IMG_0001.jpg");
    // 読めない写真は Unreadable で入る。
    let bad = fx.dir.join("photos").join("bad.jpg");
    std::fs::write(&bad, b"zzz").unwrap();
    let t = fx.templates.create(Lang::Ja).unwrap();
    let s2 = fx
        .sessions
        .create("x", &[bad], &t, vec![], false, insert_ctx())
        .unwrap();
    assert_eq!(s2.photos[0].status, PhotoStatus::Unreadable);
    assert_eq!(fx.sessions.recover()[0].id, s2.id, "最近の順");
    assert_eq!(fx.sessions.status(&s.id), Some(Stage::Photos));
}

#[test]
fn session_dest_is_optional_and_round_trips() {
    // 作業の書き出し先（第4章 11.2・15.2。段1設計 決め46、段2設計 項25・WA11）
    let fx = Fx::new();
    let mut s = fx.session(1);
    assert_eq!(s.dest, None);
    let raw = std::fs::read_to_string(fx.sessions.dir_of(&s.id).join("work.json")).unwrap();
    assert!(
        !raw.contains("\"dest\""),
        "無い時は欄を書かない（形の型は文字列）"
    );
    let d = fx.dir.join("out");
    s.dest = Some(d.clone());
    fx.sessions.save(&mut s).unwrap();
    assert_eq!(fx.sessions.open(&s.id).unwrap().session.dest, Some(d));
    // 欄の無い work.json（2026-12-11 より前に作った作業）も開ける
    let s2 = fx.session(1);
    assert_eq!(fx.sessions.open(&s2.id).unwrap().session.dest, None);
}

#[test]
fn snapshot_rows_carry_taken_at() {
    // 格子の行の撮影日（段1設計 決め47、段2設計 項26。ui の決め72 の1枚の書き出しの承認書の候補）
    let fx = Fx::new();
    let mut s = fx.session(1);
    s.photos[0].taken_at = Some("2026-05-01T10:00:00".into());
    fx.sessions.save(&mut s).unwrap();
    let rows = fx.sessions.snapshot(&s.id).photos;
    assert_eq!(rows[0].taken_at.as_deref(), Some("2026-05-01T10:00:00"));
    // 欄の無い前の索引もそのまま読める（作り直せば撮影日が入るので、無いのは読めた印）
    let snap = fx.sessions.dir_of(&s.id).join("snapshot.json");
    std::fs::write(
        &snap,
        br#"{"schema":"nrsd.session_snapshot/1","photos":[{"index":0,"name":"IMG_0000.jpg","status":"auto","exported":[]}]}"#,
    )
    .unwrap();
    assert_eq!(fx.sessions.snapshot(&s.id).photos[0].taken_at, None);
}

#[test]
fn session_opens_kept_version_when_broken() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    fx.sessions.save(&mut s).unwrap();
    std::fs::write(fx.sessions.dir_of(&s.id).join("work.json"), b"{broken").unwrap();
    let opened = fx.sessions.open(&s.id).unwrap();
    assert_eq!(opened.restored_from, Some(1), "直前の控えの版で開いた");
    let opened = opened.session;
    assert_eq!(opened.id, s.id);
    assert_eq!(opened.save_seq, 1, "直前の控えの版");
    // 控えも無ければ STO-014。
    let t = fx.templates.create(Lang::Ja).unwrap();
    let s3 = fx
        .sessions
        .create("y", &fx.photos(1), &t, vec![], false, insert_ctx())
        .unwrap();
    std::fs::write(fx.sessions.dir_of(&s3.id).join("work.json"), b"{broken").unwrap();
    let e = fx.sessions.open(&s3.id).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 14));
}

#[test]
fn session_lock_second_opener_reads_only() {
    let fx = Fx::new();
    let s = fx.session(1);
    let _l = fx.sessions.lock(&s.id).unwrap();
    let e = fx.sessions.lock(&s.id).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 9));
}

#[test]
fn session_relink_and_remove() {
    let fx = Fx::new();
    let s = fx.session(3);
    // 記録の場所に無い写真は開く時に知らせる（第4章 11.6 の1行目。決め20）
    let original = PathBuf::from(&s.photos[0].path);
    let base = fx.dir.join("moved");
    let moved_dir = base.join("sub");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let moved = moved_dir.join("renamed.jpg");
    std::fs::rename(&original, &moved).unwrap();
    let opened = fx.sessions.open(&s.id).unwrap();
    assert_eq!(opened.missing, vec![0]);
    let mut s = opened.session;
    // 違う写真のファイルは受けない（SHA-256 が記録と違う）。読めないファイルも STO-015
    let other = write_jpeg(&base, "other.jpg", 320, 240);
    let e = fx.sessions.relink_photo(&mut s, 0, &other).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 15));
    let bad = base.join("bad.jpg");
    std::fs::write(&bad, b"x").unwrap();
    let e = fx.sessions.relink_photo(&mut s, 0, &bad).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 15));
    // フォルダーを選ぶと下のフォルダーまで SHA-256 でまとめて探す（段2設計 A2）
    assert_eq!(fx.sessions.relink_folder(&mut s, &base).unwrap(), vec![0]);
    assert_eq!(s.photos[0].path, moved.to_string_lossy());
    assert!(fx.sessions.open(&s.id).unwrap().missing.is_empty());
    // 記録の場所の中身が変わった（現像し直し）：縦横が違えば「位置を見直す」（11.6 の2行目）
    let redone = write_jpeg(&base, "redone.jpg", 800, 600);
    std::fs::copy(&redone, &s.photos[1].path).unwrap();
    let opened = fx.sessions.open(&s.id).unwrap();
    assert_eq!(opened.changed, vec![1]);
    assert_eq!(opened.session.photos[1].status, PhotoStatus::Reposition);
    assert_eq!(opened.session.photos[1].width, 800);
    // 消えた写真は除ける（番号は詰めない。11.6 の3行目）
    let mut s = opened.session;
    fx.sessions.remove_photo(&mut s, 2).unwrap();
    let idx: Vec<u32> = fx
        .sessions
        .open(&s.id)
        .unwrap()
        .session
        .photos
        .iter()
        .map(|p| p.index)
        .collect();
    assert_eq!(idx, vec![0, 1]);
}

/// 決め27：読むだけで開いた作業に書くと STO-016（第4章 11.7）。
#[test]
fn read_only_session_refuses_writes() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    s.read_only = true;
    let sto16 =
        |e: core_common::error::Event| assert_eq!((e.category, e.number), (Category::STO, 16));
    sto16(fx.sessions.save(&mut s).err().unwrap());
    sto16(fx.sessions.autosave(&mut s, &[0]).err().unwrap());
    sto16(fx.sessions.remove_photo(&mut s, 0).err().unwrap());
    sto16(fx.sessions.relink_folder(&mut s, &fx.dir).err().unwrap());
}

fn ref_bundle(dir: &Path) -> RefBundle {
    std::fs::create_dir_all(dir.join("texts")).unwrap();
    let files = [
        ("texts/common.ja.md", "---\nversion: 1\n---\n{handle}\n"),
        ("platforms.json", "{\"rows\":[]}"),
    ];
    let mut entries = Vec::new();
    for (p, c) in files {
        std::fs::write(dir.join(p), c).unwrap();
        entries.push(FileEntry {
            path: p.into(),
            size_raw: c.len() as u64,
            size_zstd: c.len() as u64,
            budget: 1 << 20,
        });
    }
    let index = Index {
        schema: "nrsd.reference/1".into(),
        version: 7,
        issued_at: "2026-10-03T00:00:00Z".into(),
        files: entries,
        corrections: vec![],
        attestation: None,
    };
    std::fs::write(dir.join("index.json"), serde_json::to_vec(&index).unwrap()).unwrap();
    RefBundle::open(dir).unwrap()
}

#[test]
fn session_pins_reference_texts() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    let b = ref_bundle(&fx.dir.join("ref"));
    fx.sessions.pin_reference(&mut s, &b).unwrap();
    assert_eq!(s.reference.version, 7);
    assert_eq!(s.reference.files.len(), 1);
    assert_eq!(s.reference.files[0].0, "texts/common.ja.md");
    assert!(fx
        .sessions
        .dir_of(&s.id)
        .join("reference/texts/common.ja.md")
        .is_file());
    fx.sessions.save(&mut s).unwrap();
    assert_eq!(
        fx.sessions.open(&s.id).unwrap().session.reference.version,
        7
    );
}

#[test]
fn precheck_reports_issues() {
    let fx = Fx::new();
    let mut s = fx.session(2);
    s.photos[0].status = PhotoStatus::NeedsFix;
    s.export_presets = vec![ExportPreset::builtin()[1].clone()]; // Instagram：640×480 は 4:3 で範囲の内。
    s.photos[1].width = 3000; // 6.25:1 → 外。
    let photo_dir = Path::new(&s.photos[0].path).parent().unwrap().to_path_buf();
    let issues = fx.sessions.precheck(&s, Some(&photo_dir), Some(10));
    assert!(issues.contains(&Issue::NeedsFix(vec![0])));
    assert!(issues.contains(&Issue::AspectOutOfRange(PresetId::Instagram, vec![1])));
    assert!(issues.contains(&Issue::SameFolderAsOriginal));
    assert!(matches!(
        issues
            .iter()
            .find(|i| matches!(i, Issue::NotEnoughSpace { .. })),
        Some(Issue::NotEnoughSpace { free: 10, .. })
    ));
    let ok = fx
        .sessions
        .precheck(&s, Some(&fx.dir.join("out")), Some(u64::MAX));
    assert!(!ok.contains(&Issue::SameFolderAsOriginal));
    assert!(!ok.iter().any(|i| matches!(i, Issue::NotEnoughSpace { .. })));
}

/// 決め52：置く前の写真が残っていれば、書き出しの前の確かめで知らせる（第4章 12.2。最初の自動配置を取り消した時）。
#[test]
fn precheck_lists_pending_photos() {
    let fx = Fx::new();
    let s = fx.session(2);
    let issues = fx
        .sessions
        .precheck(&s, Some(&fx.dir.join("out")), Some(u64::MAX));
    assert!(issues.contains(&Issue::Pending(vec![0, 1])), "{issues:?}");
}

/// 決め54：可視署名の `{coholder_role}` の字は画面と共通の役割の名（`role.<名>`）。文言のファイルに無い鍵の字を描かない。
#[test]
fn coholder_role_insert_is_a_word() {
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
    let ins = crate::editor::inserts_for(
        &insert_ctx(),
        None,
        core_render::style::DateFormat::Iso,
        None,
        Lang::Ja,
    );
    let got = ins
        .values
        .get("coholder_role")
        .cloned()
        .flatten()
        .unwrap_or_default();
    let want = core_common::text::text("role.photographer", &BTreeMap::new(), Lang::Ja);
    assert_ne!(want, "role.photographer", "鍵が無い");
    assert_eq!(got, want);
}

/// 決め53：字の無い写真は、要手直しの写真を組み直して見つける（第4章 3.4「書き出しの前に、足りない字のある写真の
/// 一覧を示し、確かめを求める」）。理由の別な要手直しの写真は入れない。
#[test]
fn missing_glyph_photos_lists_photos_with_missing_chars() {
    let fx = Fx::new();
    let mut s = fx.session(2);
    let c = ctx(&fx.dir);
    let h = History::new(200);
    let ht = HistoryTarget::Session(s.id);
    h.open(ht.clone(), &fx.sessions.dir_of(&s.id).join("history.log"))
        .unwrap();
    for op in [
        EditOp::AddLayer {
            block: "credit".into(),
            layer: text_layer("extra", "追加"),
        },
        EditOp::SetText {
            layer: "extra".into(),
            content: "\u{13000}".into(),
        },
    ] {
        Editor::apply_edit(&c, &mut s, &Target::Photo(0), &op, &h, &ht, None).unwrap();
    }
    assert_eq!(s.photos[0].status, PhotoStatus::NeedsFix);
    s.photos[1].status = PhotoStatus::NeedsFix;
    assert_eq!(Editor::missing_glyph_photos(&c, &s), vec![0]);
}

// ---- editor

/// 段1設計 決め61：数の欄で入れる敷き詰め・層の不透明度・画像の層の設定にも畳みの鍵があり、1秒以内の続けた入力は
/// 1段になる（第4章 10.2）。
#[test]
fn number_field_ops_have_coalesce_keys() {
    let tile = EditOp::SetPlacement {
        block: "b".into(),
        placement: Placement::Tile,
        tile: Some(Tiling::default()),
    };
    assert_eq!(tile.coalesce_key().as_deref(), Some("placement:b"));
    let opacity = EditOp::SetLayerOpacity {
        layer: "l".into(),
        opacity: 0.5,
    };
    assert_eq!(opacity.coalesce_key().as_deref(), Some("opacity:l"));
    let image = EditOp::SetImageLayer {
        layer: "l".into(),
        width: 0.2,
        recolor: core_render::style::Recolor::None,
    };
    assert_eq!(image.coalesce_key().as_deref(), Some("image:l"));
}

/// 段1設計 決め60：文字の層の名の既定は中身の最初の10文字（改行は空白）。名を付け替えていない間は中身に付いて変わり、
/// 付け替えた後は変わらない。
#[test]
fn text_layer_name_follows_content() {
    let mut t = Templates::bundled_templates(Lang::Ja).remove(2);
    let mut l = text_layer("n1", "おはようございます、みなさん");
    l.name = String::new();
    apply_to_template(
        &mut t,
        &EditOp::AddLayer {
            block: "credit".into(),
            layer: l,
        },
    )
    .unwrap();
    let name = |t: &Template| {
        t.blocks
            .iter()
            .flat_map(|b| &b.layers)
            .find(|x| x.id == "n1")
            .map(|x| x.name.clone())
            .unwrap()
    };
    assert_eq!(name(&t), "おはようございます、");
    let set = |t: &mut Template, s: &str| {
        apply_to_template(
            t,
            &EditOp::SetText {
                layer: "n1".into(),
                content: s.into(),
            },
        )
        .unwrap()
    };
    set(&mut t, "撮影\nかな");
    assert_eq!(name(&t), "撮影 かな");
    apply_to_template(
        &mut t,
        &EditOp::RenameLayer {
            layer: "n1".into(),
            name: "ロゴの下".into(),
        },
    )
    .unwrap();
    set(&mut t, "別の字");
    assert_eq!(name(&t), "ロゴの下", "付け替えた名は変えない");
}

#[test]
fn template_ops_and_limits() {
    let mut t = Templates::bundled_templates(Lang::Ja).remove(2);
    assert_eq!(t.blocks.len(), 2);
    apply_to_template(
        &mut t,
        &EditOp::AddLayer {
            block: "credit".into(),
            layer: text_layer("l2", "{shoot}"),
        },
    )
    .unwrap();
    assert_eq!(t.blocks[0].layers[0].id, "l2", "加えた層は一番上");
    apply_to_template(&mut t, &EditOp::DuplicateLayer { layer: "l2".into() }).unwrap();
    assert_eq!(t.blocks[0].layers.len(), 3);
    apply_to_template(
        &mut t,
        &EditOp::ReorderLayer {
            block: "credit".into(),
            from: 0,
            to: 2,
        },
    )
    .unwrap();
    assert_eq!(t.blocks[0].layers[2].id, t.blocks[0].layers[2].id);
    apply_to_template(
        &mut t,
        &EditOp::MoveLayerToBlock {
            layer: "l2".into(),
            block: "notice".into(),
            keep_on: None,
        },
    )
    .unwrap();
    assert_eq!(t.blocks[1].layers[0].id, "l2");
    apply_to_template(
        &mut t,
        &EditOp::SetBlockPosition {
            block: "credit".into(),
            anchor: Anchor::TopLeft,
            inset: (0.1, 0.1),
        },
    )
    .unwrap();
    assert_eq!(t.blocks[0].anchor, Anchor::TopLeft);
    apply_to_template(
        &mut t,
        &EditOp::SetPlacement {
            block: "notice".into(),
            placement: Placement::Tile,
            tile: Some(Tiling::default()),
        },
    )
    .unwrap();
    assert!(!t.blocks[1].auto_place && t.blocks[1].tile.is_some());
    apply_to_template(
        &mut t,
        &EditOp::SetText {
            layer: "handle".into(),
            content: "x".repeat(501),
        },
    )
    .err()
    .map(|e| assert_eq!((e.category, e.number), (Category::INP, 15)))
    .expect("501文字は拒む");
    for i in 0..3 {
        apply_to_template(
            &mut t,
            &EditOp::AddBlock {
                block: core_render::snapshot::Block {
                    id: format!("b{i}"),
                    name: String::new(),
                    anchor: Anchor::Center,
                    inset: (0.0, 0.0),
                    rotation: 0.0,
                    auto_place: true,
                    placement: Placement::Single,
                    tile: None,
                    layers: vec![],
                    scale: 1.0,
                },
            },
        )
        .map(|_| ())
        .unwrap_or_else(|e| assert_eq!((e.category, e.number), (Category::INP, 15)));
    }
    assert_eq!(t.blocks.len(), 4, "まとまりは4まで");
    apply_to_template(&mut t, &EditOp::RemoveBlock { block: "b0".into() }).unwrap();
    assert_eq!(t.blocks.len(), 3);
    apply_to_template(&mut t, &EditOp::RemoveLayer { layer: "l2".into() }).unwrap();
    assert!(t
        .blocks
        .iter()
        .all(|b| b.layers.iter().all(|l| l.id != "l2")));
}

#[test]
fn photo_overrides_and_snapshot_merge() {
    let fx = Fx::new();
    let t = Templates::bundled_templates(Lang::Ja).remove(0);
    let mut p = Sessions::probe_photo(0, &fx.photos(1)[0]);
    apply_to_photo(
        &mut p,
        &t,
        &EditOp::SetBlockPosition {
            block: "credit".into(),
            anchor: Anchor::TopRight,
            inset: (0.05, 0.05),
        },
    )
    .unwrap();
    apply_to_photo(
        &mut p,
        &t,
        &EditOp::SetLayerVisible {
            layer: "handle".into(),
            visible: false,
        },
    )
    .unwrap();
    apply_to_photo(
        &mut p,
        &t,
        &EditOp::SetLayerColor {
            layer: "handle".into(),
            color: ColorSpec::Fixed(Color::WHITE),
        },
    )
    .unwrap();
    apply_to_photo(
        &mut p,
        &t,
        &EditOp::AddLayer {
            block: "credit".into(),
            layer: text_layer("extra", "この写真だけ"),
        },
    )
    .unwrap();
    apply_to_photo(
        &mut p,
        &t,
        &EditOp::SetText {
            layer: "extra".into(),
            content: "直した".into(),
        },
    )
    .unwrap();
    assert!(
        apply_to_photo(
            &mut p,
            &t,
            &EditOp::SetText {
                layer: "handle".into(),
                content: "x".into()
            }
        )
        .is_err(),
        "写しの層の中身は手直しでは変えない"
    );
    let snap = snapshot_for(&t, Some(&p), &fx.dir.join("assets"));
    let b = &snap.blocks[0];
    assert_eq!(b.anchor, Anchor::TopRight);
    assert_eq!(b.layers[0].id, "extra");
    match &b.layers[0].kind {
        LayerKind::Text { text: tl } => assert_eq!(tl.content, "直した"),
        _ => panic!(),
    }
    assert!(!b.layers[1].visible);
    match &b.layers[1].kind {
        LayerKind::Text { text: tl } => assert_eq!(tl.style.color, ColorSpec::Fixed(Color::WHITE)),
        _ => panic!(),
    }
    // 元のテンプレートは変わらない。
    assert_eq!(t.blocks[0].anchor, Anchor::BottomRight);
}

#[test]
fn inserts_and_date_formats() {
    let ctx = insert_ctx();
    let mut p = Photo {
        schema: String::new(),
        index: 0,
        path: String::new(),
        sha256: String::new(),
        bytes: 0,
        mtime: String::new(),
        width: 1,
        height: 1,
        taken_at: Some("2026-09-29".into()),
        status: PhotoStatus::Auto,
        overrides: Default::default(),
        exports: vec![],
    };
    let ins = inserts_for(
        &ctx,
        Some(&p),
        core_render::style::DateFormat::Ja,
        Some("https://x.com/aya"),
        Lang::Ja,
    );
    assert_eq!(ins.values["handle"].as_deref(), Some("あや"));
    assert_eq!(ins.values["coholder"].as_deref(), Some("カメラマン"));
    assert_eq!(ins.values["account"].as_deref(), Some("https://x.com/aya"));
    assert_eq!(ins.values["shot_date"].as_deref(), Some("2026年9月29日"));
    assert_eq!(ins.values["export_date"].as_deref(), Some("2026年10月3日"));
    assert_eq!(ins.values["license"].as_deref(), Some("P1"));
    assert_eq!(ins.values["grantor"], None);
    let ins = inserts_for(
        &ctx,
        Some(&p),
        core_render::style::DateFormat::En,
        Some("https://other.example/"),
        Lang::Ja,
    );
    assert_eq!(
        ins.values["account"], None,
        "相手に同じ URL が無ければ行を描かない"
    );
    assert_eq!(ins.values["shot_date"].as_deref(), Some("Sep 29, 2026"));
    p.taken_at = None;
    let ins = inserts_for(
        &ctx,
        Some(&p),
        core_render::style::DateFormat::Iso,
        None,
        Lang::Ja,
    );
    assert_eq!(ins.values["shot_date"], None);
    assert_eq!(
        format_date("2026-01-05", core_render::style::DateFormat::Iso),
        "2026-01-05"
    );
}

#[test]
fn apply_edit_records_history_and_updates_status() {
    let fx = Fx::new();
    let mut s = fx.session(2);
    let c = ctx(&fx.dir);
    let h = History::new(200);
    let ht = HistoryTarget::Session(s.id);
    h.open(ht.clone(), &fx.sessions.dir_of(&s.id).join("history.log"))
        .unwrap();
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Template,
        &EditOp::SetBlockPosition {
            block: "credit".into(),
            anchor: Anchor::TopLeft,
            inset: (0.03, 0.03),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    assert_eq!(s.template.template.blocks[0].anchor, Anchor::TopLeft);
    assert_eq!(h.position(&ht), (1, 1));
    // テンプレートへの操作は写真の手直しでない：状態は変えず（作った時の「置く前」のまま。決め50）、写真ごとの背景で
    // `recheck` する（決め37）
    assert!(s.photos.iter().all(|p| p.status == PhotoStatus::Pending));
    for i in [0u32, 1] {
        Editor::recheck(&c, &mut s, i, None);
    }
    // 置く前の写真は確かめ直さない（置く時に確かめる。決め50）
    assert!(s.photos.iter().all(|p| p.status == PhotoStatus::Pending));
    // どのフォントにも無い字 → 要手直し（第4章 3.4、12.2）。
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(0),
        &EditOp::AddLayer {
            block: "credit".into(),
            layer: text_layer("extra", "追加"),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(0),
        &EditOp::SetText {
            layer: "extra".into(),
            content: "\u{13000}".into(),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    assert_eq!(s.photos[0].status, PhotoStatus::NeedsFix);
    assert_eq!(s.photos[1].status, PhotoStatus::Pending);
    assert_eq!(
        h.position(&ht),
        (3, 3),
        "写真の手直しも1段ずつ（段2設計 Y3）"
    );
    // 取り消し：履歴の文書（写真の記録を含む）に当てて作業を戻す。
    let mut doc = crate::model::session_doc(&s);
    assert!(h.undo(&ht, &mut doc).is_some());
    let back = crate::model::session_from_doc(doc).unwrap();
    assert_eq!(back.photos.len(), 2);
    match &back.photos[0].overrides.extra_layers[0].layer.kind {
        LayerKind::Text { text } => assert_eq!(text.content, "追加", "文字の変更が戻る"),
        k => panic!("{k:?}"),
    }
    // まとめての手直し。
    Editor::apply_bulk(
        &c,
        &mut s,
        &[0, 1],
        &BulkOp::ClearOverrides,
        &h,
        &ht,
        None,
        None,
    )
    .unwrap();
    assert!(s.photos[0].overrides.extra_layers.is_empty());
    assert_eq!(s.photos[0].status, PhotoStatus::Auto);
    // 置く前の写真は手直しを消しても置く前のまま（「自動」にすると自動配置が置かなくなる。決め50）
    assert_eq!(s.photos[1].status, PhotoStatus::Pending);
    Editor::apply_bulk(
        &c,
        &mut s,
        &[1],
        &BulkOp::SetAnchor {
            block: "credit".into(),
            anchor: Anchor::Bottom,
        },
        &h,
        &ht,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        s.photos[1].overrides.blocks["credit"].anchor,
        Some(Anchor::Bottom)
    );
    assert_eq!(s.photos[1].status, PhotoStatus::Edited);
}

#[test]
fn preview_returns_block_images() {
    let fx = Fx::new();
    let s = fx.session(1);
    let c = ctx(&fx.dir);
    let cache = fx.dir.join("thumbs");
    let vp = Viewport {
        width: 320,
        height: 240,
        scale: 0.5,
        origin: (0, 0),
    };
    let f = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap();
    assert!(f.photo_preview.as_ref().unwrap().is_file());
    assert_eq!(f.blocks.len(), 1);
    assert!(f.blocks[0].1.width > 0);
    assert!(f.region.is_none());
    let vp = Viewport {
        width: 100,
        height: 100,
        scale: 2.0,
        origin: (10, 10),
    };
    let f = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap();
    let r = f.region.unwrap();
    assert_eq!(
        (r.width, r.height),
        (50, 50),
        "倍率を超えたら見えている範囲の原寸"
    );
}

/// 段1設計 決め58：原寸の切り出しは縮小の画像の倍率（長辺2560 ÷ 原本の長辺）を超えた時に返し、倍率1未満は画面の
/// 画素へ縮める。見えている範囲は切り上げ。答えに原本の大きさ（画面が倍率を原本の画素で数える）。
#[test]
fn preview_region_follows_preview_scale() {
    let fx = Fx::new();
    let pd = fx.dir.join("photos");
    std::fs::create_dir_all(&pd).unwrap();
    let path = write_jpeg(&pd, "IMG_3000.jpg", 3000, 2000);
    let t = fx.templates.create(Lang::Ja).unwrap();
    let s = fx
        .sessions
        .create(
            "作業1",
            std::slice::from_ref(&path),
            &t,
            vec![ExportPreset::builtin()[0].clone()],
            true,
            insert_ctx(),
        )
        .unwrap();
    let c = ctx(&fx.dir);
    let cache = fx.dir.join("thumbs");
    let at = |width: u32, height: u32, scale: f32| {
        let vp = Viewport {
            width,
            height,
            scale,
            origin: (0, 0),
        };
        Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap()
    };
    let f = at(320, 240, 0.5);
    assert_eq!(f.photo_px, (3000, 2000));
    assert!(
        f.region.is_none(),
        "縮小の画像の倍率（0.853）より下は切り出さない"
    );
    let r = at(320, 240, 0.9)
        .region
        .expect("縮小の画像の倍率を超えたら切り出す");
    assert_eq!(
        (r.width, r.height),
        (320, 240),
        "倍率1未満は画面の画素へ縮める"
    );
    let r = at(320, 240, 1.0).region.unwrap();
    assert_eq!((r.width, r.height), (320, 240));
    let r = at(320, 240, 2.0).region.unwrap();
    assert_eq!((r.width, r.height), (160, 120));
    let r = at(321, 241, 2.0).region.unwrap();
    assert_eq!((r.width, r.height), (161, 121), "見えている範囲は切り上げ");
}

/// 段1設計 決め59：画面の ICC が渡された時（Linux）は、原寸の切り出しとまとまりの絵も画面の色空間へ変える（縮小の
/// プレビューと同じ `convert_to`。透過は変えない）。変えないと拡大した所だけ色が変わり、可視署名の色も書き出しとずれる。
#[test]
fn preview_converts_region_and_blocks_to_display_icc() {
    let fx = Fx::new();
    let s = fx.session(1);
    let c = ctx(&fx.dir);
    let cache = fx.dir.join("thumbs");
    let vp = Viewport {
        width: 100,
        height: 100,
        scale: 2.0,
        origin: (10, 10),
    };
    let adobe = core_image::color::adobe_rgb_icc().unwrap();
    let plain = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap();
    let shown = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, Some(&adobe)).unwrap();
    let engine = core_image::color::default_engine();
    let expect = |img: &core_render::snapshot::RgbaImage| {
        let mut i = Image::new_rgb8(img.width, img.height, Vec::new());
        i.pixels = core_image::Pixels::Rgba8(img.rgba.clone());
        match engine.convert_to(&i, &adobe).unwrap().pixels {
            core_image::Pixels::Rgba8(v) => v,
            _ => panic!("RGBA8 のまま変える"),
        }
    };
    let (p, d) = (plain.region.unwrap(), shown.region.unwrap());
    assert_ne!(p.rgba, d.rgba, "切り出しを画面の色空間へ変える");
    assert_eq!(d.rgba, expect(&p), "縮小のプレビューと同じ変換");
    let (pb, db) = (&plain.blocks[0].1, &shown.blocks[0].1);
    assert_eq!(db.rgba, expect(pb), "まとまりの絵も同じ変換");
    let alpha = |v: &[u8]| v.iter().skip(3).step_by(4).copied().collect::<Vec<_>>();
    assert_eq!(alpha(&db.rgba), alpha(&pb.rgba), "透過は変えない");
    assert!(
        alpha(&pb.rgba).iter().any(|a| *a < 255),
        "透過のある絵で見る"
    );
}

/// 段1設計 決め57：持っている画素からの切り出しは、前の切り出し（全体を RGBA にしてから切る）と同じ寸法と画素
/// （RGB・8ビットの透過・16ビットの透過の写真）。
#[test]
fn crop_backdrop_matches_crop_rgba() {
    use crate::editor::{backdrop_alpha, crop_backdrop, crop_rgba, to_rgba};
    let n = 64 * 48;
    let rgb = photo_image(64, 48);
    let mut rgba = Image::new_rgb8(64, 48, Vec::new());
    rgba.pixels = core_image::Pixels::Rgba8(
        (0..n)
            .flat_map(|i| [(i % 256) as u8, 10, 200, (i * 7 % 256) as u8])
            .collect(),
    );
    let mut rgba16 = Image::new_rgb8(64, 48, Vec::new());
    rgba16.pixels = core_image::Pixels::Rgba16(
        (0..n)
            .flat_map(|i| {
                [
                    (i * 300 % 65536) as u16,
                    1000,
                    60000,
                    (i * 911 % 65536) as u16,
                ]
            })
            .collect(),
    );
    for img in [rgb, rgba, rgba16] {
        for vp in [
            Viewport {
                width: 32,
                height: 24,
                scale: 2.0,
                origin: (5, 7),
            },
            Viewport {
                width: 200,
                height: 200,
                scale: 1.0,
                origin: (0, 0),
            },
            Viewport {
                width: 10,
                height: 10,
                scale: 4.0,
                origin: (60, 40),
            },
        ] {
            let old = crop_rgba(&to_rgba(&img), &vp);
            let alpha = backdrop_alpha(&img);
            let new = crop_backdrop(&img.to_pixels8(), alpha.as_deref(), &vp);
            assert_eq!(
                (old.width, old.height, old.rgba),
                (new.width, new.height, new.rgba)
            );
        }
    }
}

/// 段1設計 決め57：同じ写真の2度目のプレビューは持っている画素から同じ切り出しを返し、原本を外で書き換えると（大きさと
/// 変更の時刻が変わる）次のプレビューは新しい画素から作る（古い画素を見せない）。
#[test]
fn preview_cache_follows_file_changes() {
    let fx = Fx::new();
    let s = fx.session(1);
    let c = ctx(&fx.dir);
    let cache = fx.dir.join("thumbs");
    let vp = Viewport {
        width: 64,
        height: 48,
        scale: 2.0,
        origin: (0, 0),
    };
    let before = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None)
        .unwrap()
        .region
        .unwrap();
    let again = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None)
        .unwrap()
        .region
        .unwrap();
    assert_eq!(before.rgba, again.rgba);
    let red = Image::new_rgb8(640, 480, [220u8, 20, 20].repeat(640 * 480));
    let bytes = Encoder::encode(&red, Format::Jpeg, &EncodeSettings::for_social(), None).unwrap();
    std::fs::write(&s.photos[0].path, bytes).unwrap();
    let after = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None)
        .unwrap()
        .region
        .unwrap();
    let px = &after.rgba[..4];
    assert!(px[0] > 180 && px[1] < 60 && px[2] < 60, "{px:?}");
}

/// 段1設計 決め56（第4章 9.4 の［要実測］「まとまり1つを描いて画面に出すまでの時間。判定：100ms 以内」）：2,400万画素の
/// 写真で、編集の後の2度目のプレビュー（縮小の画像は控えにある）の全体と内訳を印字する。release で流す：
/// `cargo test --release -p core-work --lib perf_preview_redraw_24mp -- --ignored --nocapture`。
#[test]
#[ignore]
fn perf_preview_redraw_24mp() {
    use std::time::Instant;
    let fx = Fx::new();
    let pd = fx.dir.join("photos");
    std::fs::create_dir_all(&pd).unwrap();
    let path = write_jpeg(&pd, "IMG_24MP.jpg", 6000, 4000);
    let t = fx.templates.create(Lang::Ja).unwrap();
    let s = fx
        .sessions
        .create(
            "作業1",
            std::slice::from_ref(&path),
            &t,
            vec![ExportPreset::builtin()[0].clone()],
            true,
            insert_ctx(),
        )
        .unwrap();
    let c = ctx(&fx.dir);
    let cache = fx.dir.join("thumbs");
    let vp = Viewport {
        width: 1280,
        height: 853,
        scale: 1280.0 / 6000.0,
        origin: (0, 0),
    };
    let t0 = Instant::now();
    Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap();
    let first = t0.elapsed();
    let t0 = Instant::now();
    let f = Editor::preview(&c, &s, &s.photos[0], &vp, &cache, None).unwrap();
    let warm = t0.elapsed();
    // 内訳（プレビューの中と同じ順）
    let t0 = Instant::now();
    core_common::hash::sha256_file(&path).unwrap();
    let hash = t0.elapsed();
    let t0 = Instant::now();
    let image = core_image::Decoder::decode(&path).unwrap();
    let decode = t0.elapsed();
    let t0 = Instant::now();
    let bg = image.to_pixels8();
    let to8 = t0.elapsed();
    let t0 = Instant::now();
    let layout = crate::editor::layout_for(
        &c,
        &s,
        Some(&s.photos[0]),
        (6000, 4000),
        Some(&bg),
        SAMPLE_WORK_ID,
    );
    let lay = t0.elapsed();
    let mut blocks = Vec::new();
    for i in 0..layout.blocks.len() {
        let t0 = Instant::now();
        let r = core_render::Renderer::render_block(c.fonts, &layout, i).unwrap();
        let draw = t0.elapsed();
        let mut img = Image::new_rgb8(r.image.width, r.image.height, Vec::new());
        img.pixels = core_image::Pixels::Rgba8(r.image.rgba.clone());
        let t0 = Instant::now();
        Encoder::encode(
            &img,
            Format::Png,
            &EncodeSettings::for_delivery(Format::Png),
            None,
        )
        .unwrap();
        let png = t0.elapsed();
        blocks.push(format!(
            "{}x{} draw={draw:?} png={png:?}",
            r.image.width, r.image.height
        ));
    }
    eprintln!(
        "perf: preview 24MP first={first:?} warm={warm:?} blocks={} hash={hash:?} decode={decode:?} to8={to8:?} layout={lay:?} per_block={blocks:?}",
        f.blocks.len()
    );
    // 等倍の原寸の切り出し（段1設計 決め58・59）：見え方 1280×853 の切り出しの2度目、画面の ICC（Adobe RGB）への
    // 変換、PNG の符号化（app-client が書く）の時間
    let vp1 = Viewport {
        scale: 1.0,
        origin: (2000, 1500),
        ..vp
    };
    Editor::preview(&c, &s, &s.photos[0], &vp1, &cache, None).unwrap();
    let t0 = Instant::now();
    let f1 = Editor::preview(&c, &s, &s.photos[0], &vp1, &cache, None).unwrap();
    let warm1 = t0.elapsed();
    let r = f1.region.as_ref().unwrap();
    let mut rimg = Image::new_rgb8(r.width, r.height, Vec::new());
    rimg.pixels = core_image::Pixels::Rgba8(r.rgba.clone());
    let adobe = core_image::color::adobe_rgb_icc().unwrap();
    let t0 = Instant::now();
    core_image::color::default_engine()
        .convert_to(&rimg, &adobe)
        .unwrap();
    let conv = t0.elapsed();
    let t0 = Instant::now();
    Encoder::encode(
        &rimg,
        Format::Png,
        &EncodeSettings::for_delivery(Format::Png),
        None,
    )
    .unwrap();
    let rpng = t0.elapsed();
    // 画面の ICC がある時の2度目（切り出しは前の物を写す。決め59）
    Editor::preview(&c, &s, &s.photos[0], &vp1, &cache, Some(&adobe)).unwrap();
    let t0 = Instant::now();
    Editor::preview(&c, &s, &s.photos[0], &vp1, &cache, Some(&adobe)).unwrap();
    let warm_icc = t0.elapsed();
    eprintln!(
        "perf: preview 24MP actual warm={warm1:?} warm_icc={warm_icc:?} region={}x{} convert={conv:?} png={rpng:?}",
        r.width, r.height
    );
    assert!(
        warm < std::time::Duration::from_millis(100),
        "編集の後のプレビュー {warm:?}（判定 100ms）"
    );
    assert!(
        warm_icc < std::time::Duration::from_millis(100),
        "等倍・画面の ICC ありの編集の後のプレビュー {warm_icc:?}（判定 100ms）"
    );
}

// ---- saliency / placer

#[test]
fn placer_avoids_salient_region_and_overlap() {
    let mut values = vec![0.0f32; (MODEL_SIDE * MODEL_SIDE) as usize];
    // 右下の 1/4 が目立つ。
    for y in MODEL_SIDE / 2..MODEL_SIDE {
        for x in MODEL_SIDE / 2..MODEL_SIDE {
            values[(y * MODEL_SIDE + x) as usize] = 1.0;
        }
    }
    let map = ProbMap {
        width: MODEL_SIDE,
        height: MODEL_SIDE,
        values,
    };
    let photo = (1000, 800);
    let one = SimplePlacer.place(&[(200.0, 100.0, false, Anchor::BottomRight)], &map, photo);
    assert_ne!(one[0].anchor, Anchor::BottomRight);
    // 合計0の候補のうち元の基準点（右下）に最も近いのは右上と左下（係数の距離 1.0。右・下・中央は目立つ領域に掛かる）。
    assert!(
        matches!(one[0].anchor, Anchor::TopRight | Anchor::BottomLeft),
        "{:?}",
        one[0]
    );
    let r = crate::saliency::candidate_rect(&one[0], (200.0, 100.0), photo);
    assert_eq!(map.sum_in(r, photo), 0.0);
    let two = SimplePlacer.place(
        &[
            (300.0, 200.0, false, Anchor::BottomRight),
            (300.0, 200.0, true, Anchor::TopLeft),
        ],
        &map,
        photo,
    );
    let r0 = crate::saliency::candidate_rect(&two[0], (300.0, 200.0), photo);
    let r1 = crate::saliency::candidate_rect(&two[1], (300.0, 200.0), photo);
    let overlap =
        r0.x < r1.x + r1.w && r1.x < r0.x + r0.w && r0.y < r1.y + r1.h && r1.y < r0.y + r0.h;
    assert!(!overlap, "{r0:?} {r1:?}");
    assert_eq!(
        map.sum_in(
            Rect {
                x: 0.0,
                y: 0.0,
                w: 500.0,
                h: 400.0
            },
            photo
        ),
        0.0
    );
    assert!(
        map.sum_in(
            Rect {
                x: 500.0,
                y: 400.0,
                w: 500.0,
                h: 400.0
            },
            photo
        ) > 25000.0
    );
}

#[test]
fn u2netp_pre_and_post_process() {
    let img = photo_image(640, 480);
    let v = U2netp::preprocess(&img);
    assert_eq!(v.len(), 3 * 320 * 320);
    // 明るい画素（230）の R：(230/255 − 0.485)/0.229。
    let expect = (230.0 / 255.0 - 0.485) / 0.229;
    assert!((v[319] - expect).abs() < 0.05, "{}", v[319]);
    let out: Vec<f32> = (0..320 * 320).map(|i| (i % 7) as f32).collect();
    let m = U2netp::postprocess(&out);
    assert_eq!((m.width, m.height), (320, 320));
    assert!(m.values.iter().all(|x| (0.0..=1.0).contains(x)));
    assert_eq!(m.values[6], 1.0);
}

/// 同梱のモデルとランタイムで実際に推論する（Linux の runtime は tools/fetch_onnxruntime.sh）。
#[test]
fn u2netp_runs_on_bundled_model() {
    use crate::saliency::SaliencyModel;
    let onnx = Arc::new(core_mark::Onnx::new(&assets()));
    let model = U2netp::new(onnx);
    let map = model.saliency(&photo_image(640, 480)).unwrap();
    assert_eq!(map.values.len(), (MODEL_SIDE * MODEL_SIDE) as usize);
    assert!(map.values.iter().all(|x| (0.0..=1.0).contains(x)));
    assert!(map.values.iter().any(|x| *x > 0.5) && map.values.iter().any(|x| *x < 0.5));
}

#[test]
fn auto_place_sets_overrides_with_model() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    let c = ctx(&fx.dir);
    let onnx = Arc::new(core_mark::Onnx::new(&assets()));
    let model = U2netp::new(onnx);
    let r = Editor::auto_place(
        &c,
        &mut s,
        &[0],
        &model,
        &SimplePlacer,
        1,
        &|_| {},
        &core_common::progress::Cancel::new(),
    )
    .unwrap();
    assert_eq!(r.placed, vec![0]);
    let o = &s.photos[0].overrides.blocks["credit"];
    assert!(o.anchor.is_some() && o.inset.is_some());
    assert_eq!(s.photos[0].status, PhotoStatus::Auto);
}

// ---- exporting

#[test]
fn export_plan_assigns_ids_and_skips_done() {
    let fx = Fx::new();
    let mut s = fx.session(2);
    // 同じ写真の写し（同じ SHA-256）。
    let dup = fx.dir.join("photos").join("dup.jpg");
    std::fs::copy(&s.photos[0].path, &dup).unwrap();
    s.photos.push(Sessions::probe_photo(2, &dup));
    s.export_presets = vec![
        ExportPreset::builtin()[0].clone(),
        ExportPreset::builtin()[6].clone(),
    ];
    let taken = WorkId::from_bits(5);
    let plan = Exporting::export_plan(&s, &|w| w == taken, &mut WorkId::random);
    assert_eq!(plan.len(), 6);
    let x: Vec<_> = plan.iter().filter(|i| i.preset == PresetId::X).collect();
    assert_eq!(x[2].duplicate_of, Some(x[0].work_id));
    assert_eq!(x[2].work_id, x[0].work_id);
    assert!(x[0].out_stem.starts_with("IMG_0000_"));
    assert_eq!(x[0].target.unwrap().width, 640, "2048 を超えないので原寸");
    let d: Vec<_> = plan
        .iter()
        .filter(|i| i.preset == PresetId::Delivery)
        .collect();
    assert_eq!(d[0].out_stem, "IMG_0000");
    assert!(d[0].target.is_none());
    assert!(plan.iter().all(|i| i.work_id != taken));
    Exporting::mark_exported(&mut s, 0, &PresetId::X, x[0].work_id, "abc");
    let plan2 = Exporting::export_plan(&s, &|_| false, &mut WorkId::random);
    assert_eq!(plan2.len(), 5);
    assert_eq!(Exporting::exported(&s).len(), 1);
    assert_eq!(Exporting::presets(&[]).len(), 7);
}

/// 番号の出どころは呼ぶ側（段1設計 決め63）：渡した並びの順に振り、重なる番号は飛ばし、同じ写真の2枚目は1枚目の番号。
#[test]
fn export_plan_takes_ids_from_the_caller() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    // 試験の写真は名前が違っても中身が同じなので、2枚目は大きさの違う別の写真にする
    let other = write_jpeg(&fx.dir.join("photos"), "IMG_9999.jpg", 320, 240);
    s.photos.push(Sessions::probe_photo(1, &other));
    let dup = fx.dir.join("photos").join("dup.jpg");
    std::fs::copy(&s.photos[0].path, &dup).unwrap();
    s.photos.push(Sessions::probe_photo(2, &dup));
    s.export_presets = vec![ExportPreset::builtin()[6].clone()];
    let (a, b, c) = (
        WorkId::from_bits(11),
        WorkId::from_bits(22),
        WorkId::from_bits(33),
    );
    let mut ids = vec![a, b, c].into_iter();
    let plan = Exporting::export_plan(&s, &|w| w == b, &mut || ids.next().unwrap());
    let got: Vec<_> = plan.iter().map(|i| i.work_id).collect();
    assert_eq!(
        got,
        vec![a, c, a],
        "1枚目は a、b は重なるので飛ばして c、同じ写真の写しは a"
    );
    assert_eq!(plan[2].duplicate_of, Some(a));
}

#[test]
fn parallelism_bounded_by_cores_and_memory() {
    let one = Exporting::parallelism(&[(10000, 10000, 8)], Some(1 << 30));
    assert_eq!(one, 1, "1枚 2.4GB の見積もりに 1GB の空きの半分 → 最低1");
    let many = Exporting::parallelism(&[(100, 100, 4)], Some(1 << 30));
    let cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1) as u32;
    assert_eq!(many, cores);
}

/// 空いている記憶を3つの OS で読む（段1設計 決め64。Windows・macOS は CI の pixels の job で流す）。
#[test]
fn available_memory_is_read_on_this_os() {
    let free = crate::sysmem::available_memory();
    assert!(
        free.is_some_and(|b| b > 16 << 20),
        "空いている記憶が読めない：{free:?}"
    );
}

#[test]
fn render_export_places_blocks_and_tiles() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    let c = ctx(&fx.dir);
    let mut ictx = insert_ctx();
    ictx.work_id = WorkId::from_bits(1).display();
    let placed = Exporting::render_export(
        &c,
        &s,
        &s.photos[0],
        &PresetId::X,
        Size {
            width: 640,
            height: 480,
        },
        &ictx,
        None,
    )
    .unwrap();
    assert_eq!(placed.len(), 1);
    assert!(placed[0].0.width > 0);
    // 受け渡し用で delivery_too が偽なら空。
    let none = Exporting::render_export(
        &c,
        &s,
        &s.photos[0],
        &PresetId::Delivery,
        Size {
            width: 640,
            height: 480,
        },
        &ictx,
        None,
    )
    .unwrap();
    assert!(none.is_empty());
    s.template.template.delivery_too = true;
    apply_to_template(
        &mut s.template.template,
        &EditOp::SetPlacement {
            block: "credit".into(),
            placement: Placement::Tile,
            tile: Some(Tiling::default()),
        },
    )
    .unwrap();
    let tiles = Exporting::render_export(
        &c,
        &s,
        &s.photos[0],
        &PresetId::Delivery,
        Size {
            width: 640,
            height: 480,
        },
        &ictx,
        None,
    )
    .unwrap();
    assert!(tiles.len() > 1, "敷き詰めは繰り返しの位置ごと");
}

// ---- merge

#[test]
fn merge_remote_templates_and_sessions() {
    let fx = Fx::new();
    let mut t = fx.templates.create(Lang::Ja).unwrap();
    let mut newer = t.clone();
    newer.version = 5;
    newer.name = "相手の版".into();
    let mut same_ver_diff = t.clone();
    same_ver_diff.name = "違う中身".into();
    let other = Template {
        id: Uuid::now_v7(),
        ..t.clone()
    };
    let mut s = fx.session(1);
    let mut s_newer = s.clone();
    s_newer.save_seq = 9;
    let r = Merge::merge_remote(
        &fx.templates,
        &fx.sessions,
        vec![newer.clone(), same_ver_diff, other.clone()],
        vec![s_newer],
    )
    .unwrap();
    assert!(
        r.adopted.contains(&t.id) && r.adopted.contains(&other.id) && r.adopted.contains(&s.id)
    );
    assert_eq!(fx.templates.load(&t.id).unwrap().name, "相手の版");
    assert!(
        fx.templates.dir_of(&t.id).join("versions/1.json").is_file(),
        "古い方は控えに"
    );
    assert_eq!(fx.sessions.open(&s.id).unwrap().session.save_seq, 9);
    // 古い相手は手元を残す。
    t.version = 1;
    let r = Merge::merge_remote(&fx.templates, &fx.sessions, vec![t.clone()], vec![]).unwrap();
    assert_eq!(r.kept, vec![t.id]);
    // 同じ版で中身が違えば両方（「（取り込み）」）。
    let mut diff = fx.templates.load(&t.id).unwrap();
    diff.name = "別".into();
    let r = Merge::merge_remote(&fx.templates, &fx.sessions, vec![diff], vec![]).unwrap();
    assert_eq!(r.both, vec![t.id]);
    assert!(fx
        .templates
        .list()
        .iter()
        .any(|x| x.name.ends_with("（取り込み）")));
    // 作業：同じ連番で中身が違う → 相手を控えの版に。
    s = fx.sessions.open(&s.id).unwrap().session;
    let mut s_diff = s.clone();
    s_diff.name = "別の名前".into();
    let r = Merge::merge_remote(&fx.templates, &fx.sessions, vec![], vec![s_diff]).unwrap();
    assert_eq!(r.both, vec![s.id]);
    assert!(fx
        .sessions
        .dir_of(&s.id)
        .join("versions/9-remote.json")
        .is_file());
}

#[test]
fn merge_keeps_the_local_dest_and_ignores_it() {
    // 書き出し先は端末の場所（第4章 15.2、第8章 5.4。段1設計 決め48、段2設計 項27・WA14）
    let fx = Fx::new();
    let mut local = fx.session(1);
    local.dest = Some(PathBuf::from("/local/out"));
    fx.sessions.save(&mut local).unwrap();
    let local = fx.sessions.load(&local.id).unwrap();
    let mut remote = local.clone();
    remote.dest = Some(PathBuf::from("/remote/out"));
    let r = Merge::merge_remote(&fx.templates, &fx.sessions, vec![], vec![remote.clone()]).unwrap();
    assert_eq!(
        (r.kept.clone(), r.both.clone()),
        (vec![local.id], vec![]),
        "書き出し先だけの違いは揃え済み"
    );
    let mut newer = remote.clone();
    newer.save_seq += 1;
    newer.name = "相手で直した".into();
    let r = Merge::merge_remote(&fx.templates, &fx.sessions, vec![], vec![newer]).unwrap();
    assert_eq!(r.adopted, vec![local.id]);
    let got = fx.sessions.load(&local.id).unwrap();
    assert_eq!(
        (got.name.as_str(), got.dest),
        ("相手で直した", Some(PathBuf::from("/local/out")))
    );
    // この端末に無い作業は書き出し先なし
    let other = fx.session(1);
    let mut far = fx.sessions.load(&other.id).unwrap();
    far.dest = Some(PathBuf::from("/remote/out"));
    std::fs::remove_dir_all(fx.sessions.dir_of(&other.id)).unwrap();
    Merge::merge_remote(&fx.templates, &fx.sessions, vec![], vec![far]).unwrap();
    assert_eq!(fx.sessions.load(&other.id).unwrap().dest, None);
}

#[test]
fn session_json_matches_schema_and_roundtrips() {
    let fx = Fx::new();
    let s = fx.session(1);
    let v: Value = serde_json::to_value(&s).unwrap();
    schema().validate(SCHEMA_SESSION, &v).unwrap();
    let mut with_rights = s.clone();
    with_rights.rights = Some(core_rights::PermittedScope::parse("P2+A1").unwrap());
    let v2: Value = serde_json::to_value(&with_rights).unwrap();
    assert_eq!(v2["rights"]["base"], "P2");
    schema().validate(SCHEMA_SESSION, &v2).unwrap();
    let back: Session = serde_json::from_value(v2).unwrap();
    assert_eq!(back.rights.unwrap().short(), "P2+A1");
    let pv: Value = serde_json::to_value(&s.photos[0]).unwrap();
    schema().validate(SCHEMA_SESSION_PHOTO, &pv).unwrap();
    let tv: Value = serde_json::to_value(&s.template.template).unwrap();
    schema().validate(SCHEMA_TEMPLATE, &tv).unwrap();
    assert_eq!(tv["blocks"][0]["anchor"], "bottom-right");
    assert_eq!(tv["blocks"][0]["layers"][0]["kind"], "text");
    assert_eq!(tv["blocks"][0]["layers"][0]["style"]["color"], "auto");
    let _ = BTreeMap::<String, String>::new();
    let _ = Direction::Horizontal;
}

/// 第4章 8.4・第10章 10：初回に既定の3つが並び、2度目は何も足さない。
#[test]
fn ensure_defaults_installs_three_once() {
    // 既定のテンプレートの名は文言のファイルから引く（段1設計 決め65）
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
    let d = tempdir();
    let t = Templates::new(&d, schema());
    assert_eq!(t.ensure_defaults(Lang::Ja).unwrap(), 3);
    let names: Vec<String> = t.list().into_iter().map(|x| x.name).collect();
    assert_eq!(
        names,
        vec!["名前だけ", "撮影とコスプレイヤー", "名前と無断転載禁止"]
    );
    assert_eq!(t.ensure_defaults(Lang::Ja).unwrap(), 0);
    assert_eq!(t.list().len(), 3);
    // 既定の id は端末をまたいで同じ（控えから戻した時に merge されるため）。「新しく作る」は新しい id
    let other = Templates::new(&tempdir(), schema());
    other.ensure_defaults(Lang::Ja).unwrap();
    let ids = |x: &Templates| {
        x.list()
            .into_iter()
            .map(|t| t.id)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(ids(&t), ids(&other));
    let created = t.create(Lang::Ja).unwrap();
    assert!(!ids(&other).contains(&created.id));
}

// ---- 2026-12-10 の通し（段2設計 18。直す前のコードで落ちることを先に見た物）

/// 作業の形（`nrsd.session/1`）はテンプレートの形の写しを中に持つ（core-store の検証は形の間の `$ref` を
/// 引かない）。2か所が食い違わないこと（段2設計 7 の範囲を足した時に両方を直した）。
#[test]
fn session_schema_embeds_the_same_template_schema() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schemas");
    let read = |n: &str| -> Value {
        serde_json::from_slice(&std::fs::read(dir.join(n)).unwrap()).unwrap()
    };
    let session = read("nrsd.session.1.json");
    assert_eq!(
        session["properties"]["template"]["properties"]["template"],
        read("nrsd.template.2.json")
    );
}

/// (h3)：真ん中の写真を外して保存し開き直しても、残りの写真が全部ある（決め21）。
#[test]
fn remove_middle_photo_keeps_the_rest_after_reopen() {
    let fx = Fx::new();
    let mut s = fx.session(3);
    fx.sessions.remove_photo(&mut s, 1).unwrap();
    fx.sessions.save(&mut s).unwrap();
    let opened = fx.sessions.open(&s.id).unwrap().session;
    let idx: Vec<u32> = opened.photos.iter().map(|p| p.index).collect();
    assert_eq!(idx, vec![0, 2]);
}

/// (W3)：空の撮影の名前は「値がない」（第4章 3.1 の「その行を描かない」。決め36）。
#[test]
fn empty_insert_values_are_absent() {
    let mut c = insert_ctx();
    c.shoot = Some(String::new());
    let ins = inserts_for(
        &c,
        None,
        core_render::style::DateFormat::Iso,
        None,
        Lang::Ja,
    );
    assert_eq!(ins.values.get("shoot"), Some(&None));
}

/// (i)：読めない写真の記録は控えから戻る（決め21）。
#[test]
fn broken_photo_record_is_restored_from_a_version() {
    let fx = Fx::new();
    let mut s = fx.session(2);
    fx.sessions.save(&mut s).unwrap();
    fx.sessions.save(&mut s).unwrap();
    let p = fx.sessions.dir_of(&s.id).join("photos").join("1.json");
    std::fs::write(&p, b"{broken").unwrap();
    let opened = fx.sessions.open(&s.id).unwrap();
    assert!(opened.broken.is_empty(), "控えにあるので外さない");
    assert_eq!(opened.session.photos.len(), 2, "控えから戻る");
    assert!(
        p.with_file_name("1.json.bad").exists(),
        "読めない記録は .bad に退く"
    );
}

/// (j)：上限に届いた後の段は追記だけで、書き直さない（第4章 11.3。決め22）。
#[test]
fn history_appends_after_reaching_the_limit() {
    let dir = tempdir();
    let log = dir.join("history.log");
    let h = History::new(50);
    let t = HistoryTarget::Session(Uuid::now_v7());
    h.open(t.clone(), &log).unwrap();
    let mut doc = json!({"n": 0});
    for i in 1..=60 {
        let next = json!({ "n": i });
        h.record(&t, &doc, &next, &lbl("step"), None).unwrap();
        doc = next;
    }
    let lines = std::fs::read_to_string(&log).unwrap().lines().count();
    assert_eq!(lines, 60, "上限の後も追記する");
    assert_eq!(h.position(&t), (50, 50));
}

/// (v)：層を別のまとまりへ移しても写真の上の位置が変わらず、先のまとまりの層も動かない（第4章 4.2。決め28）。
#[test]
fn move_layer_to_block_keeps_visual_position() {
    let dir = tempdir();
    let c = ctx(&dir);
    let ins = insert_ctx();
    let size = (1200u32, 800u32);
    let mut t = Templates::bundled_templates(Lang::Ja).remove(2);
    t.blocks[0].anchor = Anchor::TopLeft;
    t.blocks[0].inset = (0.03, 0.03);
    t.blocks[1].anchor = Anchor::TopLeft;
    t.blocks[1].inset = (0.03, 0.2);
    let (from, to) = (t.blocks[0].id.clone(), t.blocks[1].id.clone());
    let moving = t.blocks[0].layers[0].id.clone();
    let staying = t.blocks[1].layers[0].id.clone();
    let pre = layout_template(&c, &t, &ins, size);
    let want = layer_center(&pre, &from, &moving).unwrap();
    let stay = layer_center(&pre, &to, &staying).unwrap();
    let op = |keep_on| EditOp::MoveLayerToBlock {
        layer: moving.clone(),
        block: to.clone(),
        keep_on,
    };
    // 位置を保たない移し（今までの形）では跳ぶ
    let mut plain = t.clone();
    apply_to_template(&mut plain, &op(None)).unwrap();
    let jumped = layer_center(&layout_template(&c, &plain, &ins, size), &to, &moving).unwrap();
    assert!((jumped.1 - want.1).abs() > 50.0, "{want:?} {jumped:?}");
    apply_to_template_kept(&c, &mut t, &op(Some(size)), &ins).unwrap();
    let post = layout_template(&c, &t, &ins, size);
    let got = layer_center(&post, &to, &moving).unwrap();
    let still = layer_center(&post, &to, &staying).unwrap();
    assert!(
        (got.0 - want.0).abs() < 1.0 && (got.1 - want.1).abs() < 1.0,
        "移した層 {want:?} → {got:?}"
    );
    assert!(
        (still.0 - stay.0).abs() < 1.0 && (still.1 - stay.1).abs() < 1.0,
        "先の層 {stay:?} → {still:?}"
    );
}

/// 決め50 の試験の顕著性（どこも目立たない）。
struct FlatMap;
impl crate::saliency::SaliencyModel for FlatMap {
    fn saliency(&self, _: &Image) -> Result<ProbMap, core_common::error::Event> {
        Ok(ProbMap {
            width: MODEL_SIDE,
            height: MODEL_SIDE,
            values: vec![0.0; (MODEL_SIDE * MODEL_SIDE) as usize],
        })
    }
}

/// 決め50：作業に入った読める写真は「置く前」で始まる（第4章 7.2 の「時間」の1。置いた写真と見分ける）。
#[test]
fn new_photos_start_pending() {
    let fx = Fx::new();
    let s = fx.session(2);
    assert!(
        s.photos.iter().all(|p| p.status == PhotoStatus::Pending),
        "{:?}",
        s.photos.iter().map(|p| p.status).collect::<Vec<_>>()
    );
}

/// 決め50：顕著性は写真の道だけで求め（作業に触れない）、番号の対応を保ち、読めないファイルは誤りで返す。
#[test]
fn prepare_batch_keeps_indices_and_marks_unreadable() {
    let fx = Fx::new();
    let s = fx.session(2);
    let broken = fx.dir.join("broken.jpg");
    std::fs::write(&broken, b"not an image").unwrap();
    let photos = vec![
        (s.photos[1].index, PathBuf::from(&s.photos[1].path)),
        (7, broken),
    ];
    let r = Editor::prepare_batch(
        &photos,
        &FlatMap,
        2,
        &core_common::progress::Cancel::new(),
        &|_| {},
    );
    assert_eq!(r.len(), 2);
    assert_eq!(r[0].0, s.photos[1].index);
    assert!(r[0].1.is_ok());
    assert_eq!(r[1].0, 7);
    assert!(r[1].1.is_err());
}

/// 決め50：置く口は、置く前の写真だけに置く。顕著性を求めた後に利用者が手直しを始めた写真は動かさない
/// （第4章 7.2 の「時間」の2）。最初の自動配置は履歴の段にしない（同じく5）。
#[test]
fn place_prepared_skips_photos_edited_before() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(2);
    let photos: Vec<(u32, PathBuf)> = s
        .photos
        .iter()
        .map(|p| (p.index, PathBuf::from(&p.path)))
        .collect();
    let prepared = Editor::prepare_batch(
        &photos,
        &FlatMap,
        2,
        &core_common::progress::Cancel::new(),
        &|_| {},
    );
    s.photos[1].status = PhotoStatus::Edited;
    let before = s.photos[1].overrides.clone();
    let placed = Editor::place_prepared(&c, &mut s, prepared, &SimplePlacer, true);
    assert_eq!(placed, vec![s.photos[0].index]);
    assert_ne!(s.photos[0].status, PhotoStatus::Pending);
    assert_eq!(s.photos[1].status, PhotoStatus::Edited);
    assert_eq!(
        s.photos[1].overrides, before,
        "手直しを始めた写真は動かさない"
    );
}

/// 決め51：「自動で置き直す」も写真ごとに並べて求める（第4章 7.2 の「時間」の4）。同時に呼ばれた数を数える。
#[test]
fn auto_place_prepares_photos_in_parallel() {
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
    struct Counting {
        now: AtomicUsize,
        max: AtomicUsize,
    }
    impl crate::saliency::SaliencyModel for Counting {
        fn saliency(&self, i: &Image) -> Result<ProbMap, core_common::error::Event> {
            let n = self.now.fetch_add(1, SeqCst) + 1;
            self.max.fetch_max(n, SeqCst);
            std::thread::sleep(std::time::Duration::from_millis(100));
            self.now.fetch_sub(1, SeqCst);
            FlatMap.saliency(i)
        }
    }
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(4);
    let m = Counting {
        now: AtomicUsize::new(0),
        max: AtomicUsize::new(0),
    };
    let photos: Vec<u32> = s.photos.iter().map(|p| p.index).collect();
    let r = Editor::auto_place(
        &c,
        &mut s,
        &photos,
        &m,
        &SimplePlacer,
        4,
        &|_| {},
        &core_common::progress::Cancel::new(),
    )
    .unwrap();
    assert_eq!(r.placed.len(), 4);
    assert!(m.max.load(SeqCst) >= 2, "同時の数 {}", m.max.load(SeqCst));
}

/// 決め29：自動配置は1枚ごとに進みを知らせ、取り消すと残りは元のまま。記録つきは1段で戻せる（第1章 10.5、
/// 第4章 10.2）。
#[test]
fn auto_place_reports_progress_cancels_and_records_one_step() {
    struct Flat;
    impl crate::saliency::SaliencyModel for Flat {
        fn saliency(&self, _: &Image) -> Result<ProbMap, core_common::error::Event> {
            Ok(ProbMap {
                width: MODEL_SIDE,
                height: MODEL_SIDE,
                values: vec![0.0; (MODEL_SIDE * MODEL_SIDE) as usize],
            })
        }
    }
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(3);
    let cancel = core_common::progress::Cancel::new();
    let seen = std::sync::Mutex::new(Vec::new());
    let r = Editor::auto_place(
        &c,
        &mut s,
        &[0, 1, 2],
        &Flat,
        &SimplePlacer,
        // 1枚ずつ（並べると取り消しは束の境。決め51）
        1,
        &|p| {
            seen.lock().unwrap().push((p.done, p.total));
            if p.done == 1 {
                cancel.request();
            }
        },
        &cancel,
    )
    .unwrap();
    assert_eq!(
        r,
        crate::editor::AutoPlaced {
            placed: vec![0],
            cancelled: true
        }
    );
    assert_eq!(*seen.lock().unwrap(), vec![(1, 3)]);
    assert!(s.photos[1].overrides.blocks.is_empty(), "残りは元のまま");
    let h = History::new(50);
    let ht = HistoryTarget::Session(s.id);
    let before = s.clone();
    let r = Editor::auto_place_recorded(
        &c,
        &mut s,
        &[0, 1, 2],
        &Flat,
        &SimplePlacer,
        &h,
        &ht,
        1,
        &|_| {},
        &core_common::progress::Cancel::new(),
    )
    .unwrap();
    assert_eq!(r.placed, vec![0, 1, 2]);
    assert_eq!(h.position(&ht), (1, 1), "全部で1段");
    let mut doc = crate::model::session_doc(&s);
    h.undo(&ht, &mut doc);
    assert_eq!(doc, crate::model::session_doc(&before), "1段で置く前に戻る");
}

/// 決め30：格子の縮小の画像は OS のキャッシュに写真の SHA-256 の名前で作り、2回目は元の写真を読まない
/// （第4章 12.4・11.8）。
#[test]
fn grid_thumbnail_is_cached_by_sha256() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(1);
    let cache = fx.dir.join("cache-thumbs");
    std::fs::create_dir_all(&cache).unwrap();
    let (jpeg, _, _) = Editor::grid_thumbnail(&c, &mut s, 0, &cache).unwrap();
    assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
    assert!(cache.join(format!("{}.jpg", s.photos[0].sha256)).is_file());
    std::fs::remove_file(&s.photos[0].path).unwrap();
    let (again, _, _) = Editor::grid_thumbnail(&c, &mut s, 0, &cache).unwrap();
    assert_eq!(
        &again[..2],
        &[0xFF, 0xD8],
        "元の写真が無くてもキャッシュから"
    );
}

/// 決め62：格子の縮小の画像は、要手直しにした配置の問題（まとまりの名つき）も返す（ui の決め125 の理由の元）。
#[test]
fn grid_thumbnail_returns_the_issues_that_made_needs_fix() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(1);
    let (h, ht) = history_for(&fx, &s);
    let cache = fx.dir.join("cache-thumbs");
    std::fs::create_dir_all(&cache).unwrap();
    // 置く前の写真は確かめ直さないので空（決め50）
    assert_eq!(s.photos[0].status, PhotoStatus::Pending);
    let (_, _, pending) = Editor::grid_thumbnail(&c, &mut s, 0, &cache).unwrap();
    assert!(pending.is_empty(), "{pending:?}");
    // 置いた写真で、問題の無い時は空
    s.photos[0].status = PhotoStatus::Auto;
    let (_, _, none) = Editor::grid_thumbnail(&c, &mut s, 0, &cache).unwrap();
    assert_eq!(s.photos[0].status, PhotoStatus::Auto);
    assert!(none.is_empty(), "{none:?}");
    // どのフォントにも無い字をテンプレートに入れると、要手直しと足りない字の問題
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Template,
        &EditOp::SetText {
            layer: "handle".into(),
            content: "\u{13000}".into(),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    let (_, _, issues) = Editor::grid_thumbnail(&c, &mut s, 0, &cache).unwrap();
    assert_eq!(s.photos[0].status, PhotoStatus::NeedsFix);
    assert!(
        issues
            .iter()
            .any(|(b, i)| b == "credit"
                && matches!(i, core_render::layout::Issue::MissingGlyph(_))),
        "{issues:?}"
    );
}

/// (s)：同じ鍵でも1.9秒離れた段は畳まない。0.55秒なら畳む（第4章 10.2。決め22）。
#[test]
fn history_coalesces_only_within_one_second() {
    use std::sync::atomic::{AtomicI64, Ordering};
    static MS: AtomicI64 = AtomicI64::new(10_050);
    fn clock() -> i64 {
        MS.load(Ordering::SeqCst)
    }
    let h = History::new(50).with_clock(clock);
    let t = HistoryTarget::Template(Uuid::now_v7());
    let mut doc = json!({"x": 0});
    let step = |doc: &mut Value, v: i64| {
        let b = doc.clone();
        doc["x"] = json!(v);
        h.record(&t, &b, doc, &lbl("drag"), Some("move:b")).unwrap();
    };
    step(&mut doc, 1);
    MS.store(11_950, Ordering::SeqCst);
    step(&mut doc, 2);
    assert_eq!(h.position(&t), (2, 2), "1.9秒離れた段は別の段");
    MS.store(12_500, Ordering::SeqCst);
    step(&mut doc, 3);
    assert_eq!(h.position(&t), (2, 2), "0.55秒なら前の段に畳む");
}

/// Y1：取り消してから開き直しても同じ位置から続けられ、畳んだ段は開き直しても1段（第4章 10.6、15.2）。
#[test]
fn history_position_and_coalesced_steps_survive_reopen() {
    let dir = tempdir();
    let log = dir.join("history.log");
    let t = HistoryTarget::Session(Uuid::now_v7());
    let h = History::new(50);
    h.open(t.clone(), &log).unwrap();
    let mut doc = json!({"n": 0});
    for i in 1..=3 {
        let next = json!({ "n": i });
        h.record(&t, &doc, &next, &lbl("s"), Some("text:l1"))
            .unwrap();
        doc = next;
    }
    assert_eq!(h.position(&t), (1, 1), "続けた入力は1段");
    let next = json!({"n": 9});
    h.record(&t, &doc, &next, &lbl("other"), None).unwrap();
    doc = next;
    h.undo(&t, &mut doc);
    assert_eq!(doc["n"], 3);
    let h2 = History::new(50);
    h2.open(t.clone(), &log).unwrap();
    assert_eq!(h2.position(&t), (1, 2), "取り消した位置が残る");
    h2.undo(&t, &mut doc);
    assert_eq!(doc["n"], 0, "畳んだ段は1段で戻る");
    h2.redo(&t, &mut doc);
    h2.redo(&t, &mut doc);
    assert_eq!(doc["n"], 9);
}

/// (l)：揃えで残した相手側の写しが控えの一覧に出る（決め23）。
#[test]
fn remote_copy_is_listed_among_versions() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    fx.sessions.save(&mut s).unwrap();
    let mut remote = fx.sessions.open(&s.id).unwrap().session;
    remote.name = "別の端末".into();
    Merge::merge_remote(&fx.templates, &fx.sessions, vec![], vec![remote]).unwrap();
    assert!(fx
        .sessions
        .versions(&s.id)
        .iter()
        .any(|v| v.path.to_string_lossy().contains("remote")));
}

/// (o)：画像の層の素材が包みにも手元にも無いテンプレートは取り込まない（決め24。INP-016）。
#[test]
fn import_rejects_template_with_missing_image_asset() {
    let fx = Fx::new();
    let mut t = fx.templates.create(Lang::Ja).unwrap();
    t.blocks[0].layers.push(Layer {
        id: "logo".into(),
        name: "ロゴ".into(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.05),
        rotation: 0.0,
        kind: LayerKind::Image {
            image: image_layer(&"ab".repeat(32), 0.1),
        },
    });
    let out = tempdir();
    let pkg = out.join("missing.nrsdtpl");
    core_store::archive::zip_write(
        &pkg,
        &[core_store::archive::Entry {
            path: "template.json".into(),
            bytes: serde_json::to_vec(&t).unwrap(),
        }],
        core_store::archive::ZipLimits {
            max_entries: 50,
            max_total_bytes: 1 << 20,
        },
    )
    .unwrap();
    match Fx::new().templates.import_tpl(&pkg) {
        ImportTplResult::Rejected(e) => assert_eq!((e.category, e.number), (Category::INP, 16)),
        r => panic!("{r:?}"),
    }
}

/// (f)：敷き詰めの間隔 70%（第4章 7.4 は 10%〜60%）は断る（決め25。INP-023）。
#[test]
fn out_of_range_tiling_is_rejected() {
    let mut t = Templates::bundled_templates(Lang::Ja).remove(0);
    let block = t.blocks[0].id.clone();
    let e = apply_to_template(
        &mut t,
        &EditOp::SetPlacement {
            block,
            placement: Placement::Tile,
            tile: Some(Tiling {
                spacing: (0.7, 0.7),
                ..Tiling::default()
            }),
        },
    )
    .expect_err("範囲の外");
    assert_eq!((e.category, e.number), (Category::INP, 23));
}

// ---- 2026-12-10 実装の途中で見つけた物（段2設計 Y4〜Y8）

fn history_for(fx: &Fx, s: &Session) -> (History, HistoryTarget) {
    let h = History::new(200);
    let ht = HistoryTarget::Session(s.id);
    h.open(ht.clone(), &fx.sessions.dir_of(&s.id).join("history.log"))
        .unwrap();
    (h, ht)
}

fn add_extra(c: &RenderCtx<'_>, s: &mut Session, photo: u32, h: &History, ht: &HistoryTarget) {
    Editor::apply_edit(
        c,
        s,
        &Target::Photo(photo),
        &EditOp::AddLayer {
            block: "credit".into(),
            layer: text_layer("x", "追加"),
        },
        h,
        ht,
        None,
    )
    .unwrap();
}

/// Y4：その写真だけの層に値の変わらない操作をしても「見つからない」（INP-015）にしない。
#[test]
fn y4_noop_on_photo_only_layer_is_not_not_found() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(1);
    let (h, ht) = history_for(&fx, &s);
    add_extra(&c, &mut s, 0, &h, &ht);
    let r = Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(0),
        &EditOp::SetLayerVisible {
            layer: "x".into(),
            visible: true,
        },
        &h,
        &ht,
        None,
    );
    assert!(r.is_ok(), "{r:?}");
}

/// Y5：写真への操作で、テンプレートにも写真だけの層にも無い識別子は INP-015。
#[test]
fn y5_photo_ops_on_unknown_ids_are_not_found() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(1);
    let (h, ht) = history_for(&fx, &s);
    for op in [
        EditOp::SetBlockScale {
            block: "nope".into(),
            scale: 0.5,
        },
        EditOp::SetLayerColor {
            layer: "nope".into(),
            color: ColorSpec::Auto,
        },
    ] {
        let e = Editor::apply_edit(&c, &mut s, &Target::Photo(0), &op, &h, &ht, None)
            .expect_err("見つからない");
        assert_eq!((e.category, e.number), (Category::INP, 15));
    }
    assert_eq!(s.photos[0].overrides, Overrides::default());
}

/// Y6：まとめての手直しが途中の写真で断られたら、前の写真も元のまま。
#[test]
fn y6_bulk_refused_midway_leaves_session_unchanged() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(2);
    let (h, ht) = history_for(&fx, &s);
    add_extra(&c, &mut s, 0, &h, &ht);
    let before = s.photos[0].overrides.clone();
    let r = Editor::apply_bulk(
        &c,
        &mut s,
        &[0, 1],
        &BulkOp::SetLayerVisible {
            layer: "x".into(),
            visible: false,
        },
        &h,
        &ht,
        None,
        None,
    );
    assert!(r.is_err());
    assert_eq!(s.photos[0].overrides, before);
}

/// Y7：手直しは「読めない」を変えない。まとめての手直しも 7.3・3.4 の確かめに当たれば「要手直し」（第4章 12.2）。
#[test]
fn y7_fix_status_keeps_unreadable_and_checks_bulk() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(2);
    let (h, ht) = history_for(&fx, &s);
    s.photos[1].status = PhotoStatus::Unreadable;
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(1),
        &EditOp::SetBlockScale {
            block: "credit".into(),
            scale: 0.5,
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    assert_eq!(s.photos[1].status, PhotoStatus::Unreadable);
    // どのフォントにも無い字をテンプレートに入れてから、まとめて基準点を変える
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Template,
        &EditOp::SetText {
            layer: "handle".into(),
            content: "\u{13000}".into(),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    Editor::apply_bulk(
        &c,
        &mut s,
        &[0, 1],
        &BulkOp::SetAnchor {
            block: "credit".into(),
            anchor: Anchor::TopLeft,
        },
        &h,
        &ht,
        None,
        None,
    )
    .unwrap();
    assert_eq!(s.photos[0].status, PhotoStatus::NeedsFix);
    assert_eq!(s.photos[1].status, PhotoStatus::Unreadable);
}

/// 決め66：画面が名を空で送った文字の層を足す段の説明は、当てる時に付ける名（中身の最初の10文字。決め60）で、
/// 識別子（UUID）を出さない。
#[test]
fn add_layer_label_uses_the_name_given_on_apply() {
    use crate::history::StepScope;
    let t = Templates::bundled_templates(Lang::Ja).remove(0);
    let mut layer = t.blocks[0].layers[0].clone();
    layer.id = "685692cc-3457-4de7-ac8f-19bdf4a4ca58".into();
    layer.name.clear();
    let op = EditOp::AddLayer {
        block: t.blocks[0].id.clone(),
        layer,
    };
    let label = crate::editor::step_label(&op, &t, None, StepScope::All);
    assert_eq!(label.key, "core.work.step.add_layer");
    assert_eq!(label.args.get("name").map(String::as_str), Some("{handle}"));
}

/// Y8：段の説明は鍵と引数で、何を（要素の名前）・どの写真に（第4章 10.3。決め38）。
#[test]
fn y8_history_labels_say_what_and_which_photo() {
    use crate::history::{StepLabel, StepScope};
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(2);
    let (h, ht) = history_for(&fx, &s);
    // 一覧は新しい順（第4章 10.5）
    let last = |h: &History| h.list(&ht).first().unwrap().0.label.clone();
    let named = |key: &str, scope: StepScope| StepLabel {
        key: key.into(),
        args: BTreeMap::from([("name".to_string(), "クレジット".to_string())]),
        scope,
    };
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(0),
        &EditOp::SetBlockScale {
            block: "credit".into(),
            scale: 0.5,
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    assert_eq!(
        last(&h),
        named(
            "core.work.step.scale",
            StepScope::Photo {
                name: "IMG_0000".into()
            }
        )
    );
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Template,
        &EditOp::RenameBlock {
            block: "credit".into(),
            name: "名札".into(),
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    assert_eq!(
        last(&h),
        named("core.work.step.rename_block", StepScope::All),
        "当てる前の名前"
    );
    Editor::apply_bulk(
        &c,
        &mut s,
        &[0, 1],
        &BulkOp::ClearOverrides,
        &h,
        &ht,
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        last(&h),
        StepLabel {
            key: "core.work.step.clear_overrides".into(),
            args: BTreeMap::new(),
            scope: StepScope::Photos { count: 2 },
        }
    );
}

/// Y9：作るときに読めなかった写真が、同じ場所で読めるようになって開いた時は「自動」に戻し、置き直す写真として
/// 知らせる（第4章 12.2「差し替えて読めれば「自動」に戻し、置き直す」）。
#[test]
fn y9_readable_again_is_reported_for_placing() {
    let fx = Fx::new();
    let paths = fx.photos(2);
    std::fs::write(&paths[1], b"not a photo").unwrap();
    let t = fx.templates.create(Lang::Ja).unwrap();
    let s = fx
        .sessions
        .create(
            "作業1",
            &paths,
            &t,
            vec![ExportPreset::builtin()[0].clone()],
            true,
            insert_ctx(),
        )
        .unwrap();
    assert_eq!(s.photos[1].status, PhotoStatus::Unreadable);
    write_jpeg(paths[1].parent().unwrap(), "IMG_0001.jpg", 640, 480);
    let o = fx.sessions.open(&s.id).unwrap();
    assert_eq!(o.readable_again, vec![1]);
    // 読めるようになった写真は置き直す前なので「置く前」（決め50）
    assert_eq!(o.session.photos[1].status, PhotoStatus::Pending);
}

/// Y10 (a)：写真を除いた後も、その写真に触れた前の段を取り消せ、それより前の段も戻せる（第4章 10.1、11.6）。
#[test]
fn y10_undo_after_removing_a_photo() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(2);
    let (h, ht) = history_for(&fx, &s);
    let scale = |b: f32| EditOp::SetBlockScale {
        block: "credit".into(),
        scale: b,
    };
    Editor::apply_edit(&c, &mut s, &Target::Template, &scale(0.8), &h, &ht, None).unwrap();
    Editor::apply_edit(&c, &mut s, &Target::Photo(1), &scale(0.5), &h, &ht, None).unwrap();
    fx.sessions.remove_photo(&mut s, 1).unwrap();
    let mut doc = crate::model::session_doc(&s);
    assert!(h.undo(&ht, &mut doc).is_some(), "除いた写真の段");
    assert!(h.undo(&ht, &mut doc).is_some(), "その前の段");
    let back = crate::model::session_from_doc(doc).unwrap();
    assert_eq!(back.template.template.blocks[0].scale, 1.0);
    assert_eq!(back.photos.len(), 1, "除いた写真は戻らない");
}

/// Y10 (b)：履歴の外で付いた「位置を見直す」は、前の段の取り消しで消えない（第4章 12.2）。
#[test]
fn y10_undo_keeps_status_set_outside_history() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let mut s = fx.session(1);
    let (h, ht) = history_for(&fx, &s);
    Editor::apply_edit(
        &c,
        &mut s,
        &Target::Photo(0),
        &EditOp::SetBlockScale {
            block: "credit".into(),
            scale: 0.5,
        },
        &h,
        &ht,
        None,
    )
    .unwrap();
    // 現像し直して縦横が変わった写真を開いた（11.6 の2行目）
    s.photos[0].status = PhotoStatus::Reposition;
    let mut doc = crate::model::session_doc(&s);
    assert!(h.undo(&ht, &mut doc).is_some());
    let back = crate::model::session_from_doc(doc).unwrap();
    assert_eq!(
        back.photos[0].overrides,
        Overrides::default(),
        "手直しは戻る"
    );
    assert_eq!(back.photos[0].status, PhotoStatus::Reposition);
}

/// Y11：畳んだ段の取り消しは、後の入力だけが変えた所も戻す（第4章 10.2、10.3）。
#[test]
fn y11_coalesced_step_reverts_paths_of_later_inputs() {
    let dir = tempdir();
    let t = HistoryTarget::Session(Uuid::now_v7());
    let h = History::new(50);
    h.open(t.clone(), &dir.join("history.log")).unwrap();
    let a = json!({"text": "a", "status": "auto"});
    let b = json!({"text": "ab", "status": "auto"});
    let c = json!({"text": "ab\u{13000}", "status": "needs_fix"});
    h.record(&t, &a, &b, &lbl("s"), Some("text:l1")).unwrap();
    h.record(&t, &b, &c, &lbl("s"), Some("text:l1")).unwrap();
    assert_eq!(h.position(&t), (1, 1));
    let mut doc = c.clone();
    assert!(h.undo(&t, &mut doc).is_some());
    assert_eq!(doc, a);
    assert!(h.redo(&t, &mut doc).is_some());
    assert_eq!(doc, c);
}

/// Y13：テンプレートの新しい版の取り込みは履歴の1段で、取り消すと前の版に戻る。読むだけの作業は断る（第4章 10.2、11.7）。
#[test]
fn y13_adopting_a_template_version_is_one_step() {
    use crate::history::{StepLabel, StepScope};
    let fx = Fx::new();
    let mut s = fx.session(1);
    let (h, ht) = history_for(&fx, &s);
    let mut t = s.template.template.clone();
    t.version += 1;
    t.blocks[0].anchor = Anchor::TopLeft;
    Editor::adopt_template_version(&mut s, &t, &h, &ht).unwrap();
    assert_eq!(s.template.source_version, t.version);
    assert_eq!(h.position(&ht), (1, 1));
    assert_eq!(
        h.list(&ht).first().unwrap().0.label,
        StepLabel {
            key: "core.work.step.adopt_version".into(),
            args: BTreeMap::from([("name".to_string(), t.name.clone())]),
            scope: StepScope::All,
        }
    );
    let mut doc = crate::model::session_doc(&s);
    h.undo(&ht, &mut doc).unwrap();
    let back = crate::model::session_from_doc(doc).unwrap();
    assert_eq!(back.template.source_version, t.version - 1);
    s.read_only = true;
    let e = Editor::adopt_template_version(&mut s, &t, &h, &ht).expect_err("読むだけ");
    assert_eq!((e.category, e.number), (Category::STO, 16));
}

/// WA2・WA8：既定の3つは「名前だけ」だけが最後に使った日時を持ち（第10章 10 の初回）、新しいテンプレートは
/// 並びの順の最後に付く（作るだけで並びが最後に使った順に変わらない。第4章 8.1）。
#[test]
fn wa2_wa8_new_templates_keep_the_order_and_name_only_is_last_used() {
    // 既定のテンプレートの名は文言のファイルから引く（段1設計 決め65）
    core_common::text::init(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../i18n"));
    let fx = Fx::new();
    assert_eq!(fx.templates.ensure_defaults(Lang::Ja).unwrap(), 3);
    let first: Vec<Uuid> = fx.templates.list().iter().map(|t| t.id).collect();
    assert_eq!(fx.templates.list()[0].name, "名前だけ");
    let used: Vec<bool> = first
        .iter()
        .map(|id| fx.templates.local(id).last_used_at.is_some())
        .collect();
    assert_eq!(used, vec![true, false, false]);
    let n = fx.templates.create(Lang::Ja).unwrap();
    let after: Vec<Uuid> = fx.templates.list().iter().map(|t| t.id).collect();
    assert_eq!(&after[..3], &first[..], "既定の3つの並びは変わらない");
    assert_eq!(after[3], n.id);
    assert_eq!(fx.templates.local(&n.id).order, Some(3));
}

/// 決め40：別名で保存は開いている下書きを新しいテンプレートにし、元は確定した版のまま（下書きを捨てる）。
/// 履歴は新しい方へ移し、見本の写真の設定も写す（WA1）。
#[test]
fn templates_save_as_makes_a_new_template_and_drops_the_draft() {
    let fx = Fx::new();
    let a = fx.templates.create(Lang::Ja).unwrap();
    fx.templates
        .set_sample_photo(&a.id, "bright", Path::new("/tmp/x.jpg"))
        .unwrap();
    let mut d = fx.templates.load(&a.id).unwrap();
    d.blocks[0].anchor = Anchor::TopLeft;
    fx.templates.draft_autosave(&d).unwrap();
    let log = crate::history::LOG_FILE;
    std::fs::write(fx.templates.dir_of(&a.id).join(log), b"line\n").unwrap();
    let n = fx.templates.save_as(&d, "別の名前").unwrap();
    assert_ne!(n.id, a.id);
    assert_eq!((n.version, n.name.as_str()), (1, "別の名前"));
    assert_eq!(n.blocks[0].anchor, Anchor::TopLeft);
    assert!(fx.templates.draft(&a.id).is_none(), "元の下書きは捨てる");
    assert_eq!(
        fx.templates.load(&a.id).unwrap().blocks[0].anchor,
        Anchor::BottomRight,
        "元は確定した版のまま"
    );
    assert_eq!(
        std::fs::read(fx.templates.dir_of(&n.id).join(log)).unwrap(),
        b"line\n"
    );
    assert!(!fx.templates.dir_of(&a.id).join(log).exists());
    assert_eq!(
        fx.templates.local(&n.id).sample_photos["bright"],
        "/tmp/x.jpg"
    );
    let h = History::new(200);
    let ht = HistoryTarget::Template(a.id);
    h.open(ht.clone(), &fx.templates.dir_of(&a.id).join(log))
        .unwrap();
    h.forget(&ht);
    assert!(h.list(&ht).is_empty());
}

/// 決め41：既にある id と重なるまとまり・層は足さない（INP-015）。受け渡しのファイルは INP-016（WA3）。
#[test]
fn id_collisions_are_refused() {
    let fx = Fx::new();
    let mut t = fx.templates.create(Lang::Ja).unwrap();
    let b0 = t.blocks[0].clone();
    let l0 = b0.layers[0].clone();
    let e = apply_to_template(&mut t, &EditOp::AddBlock { block: b0.clone() })
        .expect_err("同じまとまりの id");
    assert_eq!((e.category, e.number), (Category::INP, 15));
    let e = apply_to_template(
        &mut t,
        &EditOp::AddLayer {
            block: b0.id.clone(),
            layer: l0.clone(),
        },
    )
    .expect_err("同じ層の id");
    assert_eq!(e.number, 15);
    let mut nb = b0.clone();
    nb.id = "new-block".into();
    nb.layers = vec![l0.clone(), l0.clone()];
    for l in nb.layers.iter_mut() {
        l.id = "dup".into();
    }
    let e = apply_to_template(&mut t, &EditOp::AddBlock { block: nb.clone() })
        .expect_err("まとまりの中で重なる");
    assert_eq!(e.number, 15);
    let mut p = Sessions::probe_photo(0, &fx.photos(1)[0]);
    let e = apply_to_photo(
        &mut p,
        &t,
        &EditOp::AddLayer {
            block: b0.id.clone(),
            layer: l0.clone(),
        },
    )
    .expect_err("テンプレートの層と重なる");
    assert_eq!(e.number, 15);
    let mut l1 = l0.clone();
    l1.id = "extra-1".into();
    let add = EditOp::AddLayer {
        block: b0.id.clone(),
        layer: l1,
    };
    apply_to_photo(&mut p, &t, &add).unwrap();
    let e = apply_to_photo(&mut p, &t, &add).expect_err("その写真だけの層と重なる");
    assert_eq!(e.number, 15);
    // 受け渡しのファイルの中で重なる
    let mut bad = t.clone();
    bad.blocks.push(nb);
    let out = tempdir();
    let pkg = out.join("dup.nrsdtpl");
    core_store::archive::zip_write(
        &pkg,
        &[core_store::archive::Entry {
            path: "template.json".into(),
            bytes: serde_json::to_vec(&bad).unwrap(),
        }],
        core_store::archive::ZipLimits {
            max_entries: 50,
            max_total_bytes: 1 << 20,
        },
    )
    .unwrap();
    match Fx::new().templates.import_tpl(&pkg) {
        ImportTplResult::Rejected(e) => assert_eq!((e.category, e.number), (Category::INP, 16)),
        r => panic!("{r:?}"),
    }
}

/// 決め42（WA4）：動かすの組は続けて1段に畳み、揃え（層のずらし）の組は1回ごとに1段。
#[test]
fn batch_moves_coalesce_but_offset_batches_do_not() {
    use crate::editor::batch_coalesce_key;
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let two_blocks = Templates::bundled_templates(Lang::Ja).remove(2);
    assert_eq!(two_blocks.blocks.len(), 2);
    let mut s = fx
        .sessions
        .create(
            "作業",
            &fx.photos(1),
            &two_blocks,
            vec![ExportPreset::builtin()[0].clone()],
            true,
            insert_ctx(),
        )
        .unwrap();
    let (h, ht) = history_for(&fx, &s);
    let ids: Vec<String> = s
        .template
        .template
        .blocks
        .iter()
        .map(|b| b.id.clone())
        .collect();
    let moves = |d: f32| -> Vec<EditOp> {
        ids.iter()
            .map(|b| EditOp::SetBlockPosition {
                block: b.clone(),
                anchor: Anchor::BottomRight,
                inset: (d, d),
            })
            .collect()
    };
    assert_eq!(
        batch_coalesce_key(&moves(0.03)),
        Some(format!("move:{}", {
            let mut v = ids.clone();
            v.sort();
            v.join(",")
        }))
    );
    Editor::apply_edits(&c, &mut s, &Target::Template, &moves(0.03), &h, &ht, None).unwrap();
    Editor::apply_edits(&c, &mut s, &Target::Template, &moves(0.04), &h, &ht, None).unwrap();
    assert_eq!(h.position(&ht), (1, 1), "続けた動かすの組は1段");
    let lid: Vec<String> = s.template.template.blocks[0]
        .layers
        .iter()
        .map(|l| l.id.clone())
        .collect();
    let offsets = |y: f32| -> Vec<EditOp> {
        lid.iter()
            .map(|l| EditOp::SetLayerOffset {
                layer: l.clone(),
                offset: (0.0, y),
            })
            .collect()
    };
    // 同じ値の組を2度当てると2度目は形が変わらず段が残らないので、2度目は別の値にする
    let mut first = offsets(0.0);
    first.extend(offsets(0.01));
    let mut second = offsets(0.02);
    second.extend(offsets(0.03));
    assert_eq!(batch_coalesce_key(&first), None, "揃えの組は畳まない");
    Editor::apply_edits(&c, &mut s, &Target::Template, &first, &h, &ht, None).unwrap();
    Editor::apply_edits(&c, &mut s, &Target::Template, &second, &h, &ht, None).unwrap();
    assert_eq!(h.position(&ht), (3, 3));
}

/// 決め43：プレビューはまとまりの回す前・余白を除いた枠と角度、層ごとの矩形を返す。
#[test]
fn preview_returns_block_frames_and_layer_rects() {
    let fx = Fx::new();
    let c = ctx(&fx.dir);
    let s = fx.session(1);
    let v = Viewport {
        width: 640,
        height: 480,
        scale: 1.0,
        origin: (0, 0),
    };
    let f = Editor::preview(&c, &s, &s.photos[0], &v, &fx.dir.join("cache"), None).unwrap();
    assert_eq!(f.frames.len(), f.blocks.len());
    let fr = &f.frames[0];
    assert_eq!(fr.id, f.blocks[0].0);
    assert!(!fr.layers.is_empty());
    for l in &fr.layers {
        assert!(
            l.rect.w > 0.0 && l.rect.w <= fr.frame.w + 0.5,
            "{l:?} {fr:?}"
        );
    }
    // 余白を含む絵の矩形は枠より大きいか同じ
    assert!(f.blocks[0].2.w + 0.5 >= fr.frame.w);
}

/// 決め44：持ち込みのフォントは `assets/<SHA-256>` に置き、書式が指せば `assets` に種類フォントの行が入り、
/// 指さなくなれば保存で除く。書き出しは選んだ時だけ入れる。掃除はフォントを消さない（第4章 6.4・8.3）。
#[test]
fn imported_fonts_live_in_assets_and_follow_the_style() {
    use core_render::style::FontRefSpec;
    let fx = Fx::new();
    let src = assets().join("fonts/caveat/Caveat[wght].ttf");
    let fa = fx.templates.add_font(&src).unwrap();
    assert_eq!(fa.family, "Caveat");
    assert!(fx.templates.asset_path(&fa.sha256).is_file());
    assert_eq!(
        fx.templates.font_assets(),
        vec![fx.templates.asset_path(&fa.sha256)]
    );
    assert!(
        fx.templates.assets_gc_candidates(&[]).is_empty(),
        "使っていないフォントも掃除で消さない"
    );
    let mut t = fx.templates.create(Lang::Ja).unwrap();
    let lid = t.blocks[0].layers[0].id.clone();
    let LayerKind::Text { text } = &t.blocks[0].layers[0].kind else {
        panic!("文字の層")
    };
    let mut style = text.style.clone();
    style.fonts = vec![FontRefSpec {
        name: "Caveat".into(),
        sha256: Some(fa.sha256.clone()),
    }];
    apply_to_template(
        &mut t,
        &EditOp::SetStyle {
            layer: lid.clone(),
            style: style.clone(),
        },
    )
    .unwrap();
    assert!(t
        .assets
        .iter()
        .any(|a| a.sha256 == fa.sha256 && a.kind == AssetKind::Font));
    fx.templates.save(&mut t).unwrap();
    let out = tempdir();
    let names = |file: &Path| -> Vec<String> {
        core_store::archive::zip_read(
            file,
            core_store::archive::ZipLimits {
                max_entries: 50,
                max_total_bytes: 200 << 20,
            },
        )
        .unwrap()
        .into_iter()
        .map(|e| e.path)
        .collect()
    };
    let with = fx.templates.export_tpl(&t.id, &out, true).unwrap();
    assert!(names(&with).contains(&format!("assets/{}", fa.sha256)));
    let without = fx.templates.export_tpl(&t.id, &tempdir(), false).unwrap();
    assert!(!names(&without).contains(&format!("assets/{}", fa.sha256)));
    // 書式から外すと保存で行が消える
    style.fonts = vec![FontRefSpec {
        name: "Klee One".into(),
        sha256: None,
    }];
    apply_to_template(&mut t, &EditOp::SetStyle { layer: lid, style }).unwrap();
    fx.templates.save(&mut t).unwrap();
    assert!(t.assets.iter().all(|a| a.kind != AssetKind::Font));
}

/// 段2設計 WA9：その写真だけの層の素材は、作業の写真の記録から数える（掃除で消さない）。
#[test]
fn referenced_assets_count_photo_only_layers() {
    let fx = Fx::new();
    let png = write_png(&fx.dir, "logo.png", 32, 32);
    let sha = fx.templates.add_asset(&png).unwrap();
    let mut s = fx.session(1);
    let t = s.template.template.clone();
    apply_to_photo(
        &mut s.photos[0],
        &t,
        &EditOp::AddLayer {
            block: t.blocks[0].id.clone(),
            layer: Layer {
                id: "photo-logo".into(),
                name: "ロゴ".into(),
                visible: true,
                locked: false,
                opacity: 1.0,
                offset: (0.0, 0.05),
                rotation: 0.0,
                kind: LayerKind::Image {
                    image: image_layer(&sha, 0.1),
                },
            },
        },
    )
    .unwrap();
    fx.sessions.autosave(&mut s, &[0]).unwrap();
    assert_eq!(fx.sessions.photos_of(&s.id).len(), 1);
    assert!(fx.sessions.photo_record(&s.id, 0).is_some());
    let refs = fx.sessions.referenced_assets();
    assert!(refs.contains(&sha), "その写真だけの層の素材を数える");
    assert!(!fx.templates.assets_gc_candidates(&refs).contains(&sha));
}

/// 決め45：画面へ返す文書は写真の手直しを当てた形と、その写真だけの層の id。差し込みは第4章 3.1 の順。
#[test]
fn document_applies_photo_overrides_and_lists_photo_only_layers() {
    use crate::editor::{document, insert_values, INSERT_NAMES};
    let fx = Fx::new();
    let mut s = fx.session(1);
    let t = s.template.template.clone();
    let bid = t.blocks[0].id.clone();
    let mut extra = t.blocks[0].layers[0].clone();
    extra.id = "only-here".into();
    let p = &mut s.photos[0];
    apply_to_photo(
        p,
        &t,
        &EditOp::SetBlockPosition {
            block: bid.clone(),
            anchor: Anchor::TopLeft,
            inset: (0.05, 0.05),
        },
    )
    .unwrap();
    apply_to_photo(
        p,
        &t,
        &EditOp::AddLayer {
            block: bid,
            layer: extra,
        },
    )
    .unwrap();
    let (blocks, only) = document(&t, Some(&s.photos[0]));
    assert_eq!(blocks[0].anchor, Anchor::TopLeft);
    assert_eq!(only, vec!["only-here".to_string()]);
    assert!(blocks[0].layers.iter().any(|l| l.id == "only-here"));
    let (plain, none) = document(&t, None);
    assert_eq!(plain[0].anchor, t.blocks[0].anchor);
    assert!(none.is_empty());
    let v = insert_values(
        &insert_ctx(),
        None,
        core_render::style::DateFormat::Iso,
        None,
        Lang::Ja,
    );
    let names: Vec<&str> = v.iter().map(|(n, _)| n.as_str()).collect();
    assert_eq!(names, INSERT_NAMES.to_vec());
}
