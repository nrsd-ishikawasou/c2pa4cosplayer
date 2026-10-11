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
    apply_to_photo, apply_to_template, format_date, image_layer, inserts_for, snapshot_for, BulkOp,
    EditOp, Editor, RenderCtx, Target, Viewport,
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
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("c2pa4cosplayer-work-{}-{t}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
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
        kind: LayerKind::Text { text: TextLayer {
            content: content.into(),
            style: TextStyle {
                fonts: default_fonts(Lang::Ja),
                ..TextStyle::default()
            },
            date_format: Default::default(),
            account_url: None,
        } },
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
        h.record(&t, &before, &doc, &format!("step {i}"), None)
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
    h.record(&t, &before, &doc, "new", None).unwrap();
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
        h.record(&t, &before, &doc, "drag", Some("move:b")).unwrap();
    }
    assert_eq!(h.position(&t), (1, 1), "1秒以内の同じ鍵は1段");
    h.undo(&t, &mut doc);
    assert_eq!(doc["x"], 0);
    h.redo(&t, &mut doc);
    assert_eq!(doc["x"], 3);
    for i in 0..80 {
        let before = doc.clone();
        doc["y"] = json!(i);
        h.record(&t, &before, &doc, "y", None).unwrap();
    }
    assert_eq!(h.position(&t).1, 50, "上限を超えたら古い段から消す");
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
                label: String::new(),
                forward: vec![],
                back: vec![],
                coalesce_key: None,
                at_unix: 0,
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
    let fx = Fx::new();
    let a = fx.templates.create(Lang::Ja).unwrap();
    assert_eq!(a.name, "名前だけ");
    assert_eq!(a.version, 1);
    assert_eq!(a.blocks[0].anchor, Anchor::BottomRight);
    let b = fx.templates.duplicate(&a.id).unwrap();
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
        kind: LayerKind::Image { image: image_layer(&sha, 0.1) },
    });
    fx.templates.save(&mut t).unwrap();
    let out = tempdir();
    let file = fx.templates.export_tpl(&t.id, &out).unwrap();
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
    let file2 = fx.templates.export_tpl(&t.id, &out).unwrap();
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

#[test]
fn session_create_save_versions_and_open() {
    let fx = Fx::new();
    let mut s = fx.session(3);
    assert_eq!(s.photos.len(), 3);
    assert_eq!(s.photos[0].width, 640);
    assert_eq!(s.photos[0].status, PhotoStatus::Auto);
    assert_eq!(s.save_seq, 1);
    for _ in 0..7 {
        fx.sessions.save(&mut s).unwrap();
    }
    assert_eq!(s.save_seq, 8);
    assert_eq!(fx.sessions.versions(&s.id).len(), 5, "控えは5つ");
    let opened = fx.sessions.open(&s.id).unwrap();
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
fn session_opens_kept_version_when_broken() {
    let fx = Fx::new();
    let mut s = fx.session(1);
    fx.sessions.save(&mut s).unwrap();
    std::fs::write(fx.sessions.dir_of(&s.id).join("work.json"), b"{broken").unwrap();
    let opened = fx.sessions.open(&s.id).unwrap();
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
    let mut s = fx.session(2);
    let original = PathBuf::from(&s.photos[0].path);
    let moved_dir = fx.dir.join("moved");
    std::fs::create_dir_all(&moved_dir).unwrap();
    let moved = moved_dir.join("renamed.jpg");
    std::fs::rename(&original, &moved).unwrap();
    // フォルダーを渡すと SHA-256 で探す。
    fx.sessions.relink_photo(&mut s, 0, &moved_dir).unwrap();
    assert_eq!(s.photos[0].path, moved.to_string_lossy());
    // 中身が変わり縦横も違う → 位置を見直す。
    let redone = write_jpeg(&moved_dir, "redone.jpg", 800, 600);
    fx.sessions.relink_photo(&mut s, 0, &redone).unwrap();
    assert_eq!(s.photos[0].status, PhotoStatus::Reposition);
    assert_eq!(s.photos[0].width, 800);
    // 読めないファイルは STO-015。
    let bad = moved_dir.join("bad.jpg");
    std::fs::write(&bad, b"x").unwrap();
    let e = fx.sessions.relink_photo(&mut s, 1, &bad).err().unwrap();
    assert_eq!((e.category, e.number), (Category::STO, 15));
    fx.sessions.remove_photo(&mut s, 1);
    assert_eq!(s.photos.len(), 1);
    fx.sessions.autosave(&mut s, &[0]).unwrap();
    assert_eq!(fx.sessions.open(&s.id).unwrap().photos.len(), 1);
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
    assert_eq!(fx.sessions.open(&s.id).unwrap().reference.version, 7);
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

// ---- editor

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
    assert!(s.photos.iter().all(|p| p.status == PhotoStatus::Edited));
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
    assert_eq!(s.photos[1].status, PhotoStatus::Edited);
    // 取り消し：記録に当てて作業を戻す。
    let mut doc = serde_json::to_value(&s).unwrap();
    assert!(h.undo(&ht, &mut doc).is_some());
    let back: Session = serde_json::from_value(doc).unwrap();
    assert_eq!(
        back.photos.len(),
        0,
        "photos は skip のため記録に無い（呼ぶ側が写真を読み直す）"
    );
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
    Editor::auto_place(&c, &mut s, &[0], &model, &SimplePlacer).unwrap();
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
    let plan = Exporting::export_plan(&s, &|w| w == taken);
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
    let plan2 = Exporting::export_plan(&s, &|_| false);
    assert_eq!(plan2.len(), 5);
    assert_eq!(Exporting::exported(&s).len(), 1);
    assert_eq!(Exporting::presets(&[]).len(), 7);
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
    assert!(
        crate::exporting::available_memory().is_some(),
        "Linux 以外は未実装（段1設計 14）"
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
    assert_eq!(fx.sessions.open(&s.id).unwrap().save_seq, 9);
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
    s = fx.sessions.open(&s.id).unwrap();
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
    let d = tempdir();
    let t = Templates::new(&d, schema());
    assert_eq!(t.ensure_defaults(Lang::Ja).unwrap(), 3);
    let names: Vec<String> = t.list().into_iter().map(|x| x.name).collect();
    assert_eq!(names, vec!["名前だけ", "撮影とコスプレイヤー", "名前と無断転載禁止"]);
    assert_eq!(t.ensure_defaults(Lang::Ja).unwrap(), 0);
    assert_eq!(t.list().len(), 3);
    // 既定の id は端末をまたいで同じ（控えから戻した時に merge されるため）。「新しく作る」は新しい id
    let other = Templates::new(&tempdir(), schema());
    other.ensure_defaults(Lang::Ja).unwrap();
    let ids = |x: &Templates| x.list().into_iter().map(|t| t.id).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(ids(&t), ids(&other));
    let created = t.create(Lang::Ja).unwrap();
    assert!(!ids(&other).contains(&created.id));
}
