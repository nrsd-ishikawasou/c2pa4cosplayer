// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手順9：テストのコード。同梱のフォント（assets/fonts）を使う。

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use core_common::error::Category;
use core_common::qr::Pixels8;
use core_common::text::Lang;
use core_image::{IccSource, Image, Pixels};

use crate::contrast::{ContrastRule, Wcag};
use crate::fonts::Fonts;
use crate::layout::{Issue, Layout, Layouter};
use crate::pdf::{
    Archival, Association, DocKind, Embedded, Krilla, PdfDocument, PdfWriter, Section,
};
use crate::render::Renderer;
use crate::shape::{HarfRustShaper, Shaper};
use crate::snapshot::{
    Block, ImageLayer, Inserts, Layer, LayerKind, RgbaImage, TemplateSnapshot, TextLayer,
};
use crate::style::{
    Anchor, Color, ColorSpec, Direction, FontRefSpec, Outline, Pattern, Placement, Plate, Recolor,
    Shadow, TextStyle, Tiling,
};

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets")
}

fn fonts() -> &'static Fonts {
    static F: OnceLock<Fonts> = OnceLock::new();
    F.get_or_init(|| {
        let mut f = Fonts::new();
        f.load_bundled(&assets()).unwrap();
        f
    })
}

fn tempdir() -> PathBuf {
    core_common::testing::tempdir("render")
}

fn bg(w: u32, h: u32, v: u8) -> Pixels8 {
    Pixels8 {
        width: w,
        height: h,
        rgb: vec![v; (w * h * 3) as usize],
    }
}

fn text_layer(content: &str, style: TextStyle) -> Layer {
    Layer {
        id: "l1".into(),
        name: "文字".into(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.0),
        rotation: 0.0,
        kind: LayerKind::Text {
            text: TextLayer {
                content: content.into(),
                style,
                date_format: Default::default(),
                account_url: None,
            },
        },
    }
}

fn block(layers: Vec<Layer>, anchor: Anchor) -> Block {
    Block {
        id: "b1".into(),
        name: "クレジット".into(),
        anchor,
        inset: (0.03, 0.03),
        rotation: 0.0,
        auto_place: false,
        placement: Placement::Single,
        tile: None,
        layers,
        scale: 1.0,
    }
}

fn style_with(f: impl FnOnce(&mut TextStyle)) -> TextStyle {
    let mut s = TextStyle {
        fonts: vec![FontRefSpec {
            name: "Klee One".into(),
            sha256: None,
        }],
        color: ColorSpec::Fixed(Color::WHITE),
        ..Default::default()
    };
    f(&mut s);
    s
}

fn inserts() -> Inserts {
    let mut i = Inserts::default();
    i.set("handle", Some("花子"));
    i.set("coholder", None);
    i.set("shoot", Some("夏の撮影"));
    i
}

fn layout_of(snap: &TemplateSnapshot, photo: (u32, u32), background: Option<&Pixels8>) -> Layout {
    Layouter::layout(
        fonts(),
        &HarfRustShaper,
        &Wcag,
        snap,
        photo,
        &inserts(),
        background,
        Lang::Ja,
    )
}

fn opaque_colors(img: &RgbaImage) -> std::collections::HashSet<[u8; 3]> {
    let mut s = std::collections::HashSet::new();
    for px in img.rgba.as_chunks::<4>().0 {
        if px[3] > 200 {
            s.insert([px[0] / 16, px[1] / 16, px[2] / 16]);
        }
    }
    s
}

fn count_alpha(img: &RgbaImage) -> usize {
    img.rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 0)
        .count()
}

/// 段1設計 決め21：フォントが持つ太さの幅。可変の Caveat は軸の幅、固定の Klee One は無し。
#[test]
fn weight_range_of_bundled_fonts() {
    let f = fonts();
    let id = |name: &str| {
        f.bundled()
            .into_iter()
            .find(|&i| f.get(i).family == name)
            .unwrap()
    };
    assert_eq!(f.weight_range(id("Caveat")), Some((400, 400, 700)));
    assert_eq!(f.weight_range(id("Klee One")), None);
}

#[test]
fn bundled_fonts_load_with_families_and_vertical_support() {
    let f = fonts();
    let fam: Vec<String> = f
        .bundled()
        .iter()
        .map(|&i| f.get(i).family.clone())
        .collect();
    assert_eq!(
        fam,
        [
            "Caveat",
            "Klee One",
            "Yomogi",
            "LXGW WenKai Lite",
            "Noto Color Emoji"
        ]
    );
    let by = |n: &str| f.by_family(n).unwrap();
    assert!(
        !f.supports_vertical(by("Caveat")),
        "Caveat は vert を持たない（第4章 3.3）"
    );
    assert!(f.supports_vertical(by("Klee One")));
    assert!(f.supports_vertical(by("Yomogi")));
    assert!(f.supports_vertical(by("LXGW WenKai Lite")));
    assert!(f.get(by("Noto Color Emoji")).has_colr);
    assert!(f.get(by("Caveat")).has_wght, "可変の太さ");
    assert_eq!(
        f.get(by("Klee One")).sha256,
        "bf4063f030cc2ae6adf0a11424a1888e5c0eb4438f1f6d02f52294af868e9b3a"
    );
    let chain = f.fallback_chain(Direction::Horizontal, Lang::Ja);
    assert_eq!(
        chain
            .iter()
            .map(|&i| f.get(i).family.as_str())
            .collect::<Vec<_>>(),
        ["Caveat", "Klee One", "LXGW WenKai Lite", "Noto Color Emoji"]
    );
    assert_eq!(
        f.get(f.fallback_chain(Direction::Horizontal, Lang::ZhHans)[0])
            .family,
        "LXGW WenKai Lite"
    );
    assert_eq!(
        f.get(f.fallback_chain(Direction::Vertical, Lang::Ja)[0])
            .family,
        "Klee One"
    );
    assert_eq!(f.resolve("Klee One", None), Some(by("Klee One")));
    assert_eq!(f.resolve("Nope", None), None);
}

#[test]
fn font_load_rejects_bad_or_oversized_file() {
    let d = tempdir();
    let bad = d.join("not-a-font.ttf");
    std::fs::write(&bad, b"hello").unwrap();
    let mut f = Fonts::new();
    let e = f.load(&bad).unwrap_err();
    assert_eq!((e.category, e.number), (Category::INP, 12));
    let big = d.join("big.ttf");
    let file = std::fs::File::create(&big).unwrap();
    file.set_len(51 * 1024 * 1024).unwrap();
    let e = f.load(&big).unwrap_err();
    assert_eq!((e.category, e.number), (Category::INP, 12));
    // 持ち込み：同梱と同じファイルを別の場所から読んでも同じ番号
    let mut f2 = Fonts::new();
    let id = f2
        .load(&assets().join("fonts/yomogi/Yomogi-Regular.ttf"))
        .unwrap();
    assert_eq!(f2.get(id).family, "Yomogi");
    assert!(!f2.get(id).bundled);
    assert_eq!(
        f2.resolve("Yomogi", Some(&f2.get(id).sha256.clone())),
        Some(id)
    );
}

#[test]
fn missing_glyphs_are_reported() {
    let f = fonts();
    let chain = f.fallback_chain(Direction::Horizontal, Lang::Ja);
    assert!(f.missing_glyphs("花子 Hanako 😀", &chain).is_empty());
    assert_eq!(f.missing_glyphs("a\u{13000}b", &chain), vec!['\u{13000}']);
    let snap = TemplateSnapshot {
        blocks: vec![block(
            vec![text_layer("x\u{13000}", style_with(|_| {}))],
            Anchor::TopLeft,
        )],
    };
    let l = layout_of(&snap, (1000, 800), None);
    assert!(l
        .issues
        .iter()
        .any(|(_, _, i)| matches!(i, Issue::MissingGlyph(v) if v == &vec!['\u{13000}'])));
}

/// 決め19（第4章 3.4「四角（いわゆる豆腐）のまま書き出さない」、6.3「その字を描かずに…3.4 の足りない字と同じ扱い」）：
/// どのフォントにも無い字は .notdef（字形の番号 0）を描かない。送りの幅は残す（描けない色の字と同じ）。同梱のどの
/// フォントを主にしても同じ（.notdef の形はフォントごとに違う）。
#[test]
fn missing_glyph_is_not_drawn() {
    let f = fonts();
    let bare = |family: &str, text: &str| {
        let style = style_with(|s| {
            s.fonts = vec![FontRefSpec {
                name: family.into(),
                sha256: None,
            }];
            s.outline = None;
            s.shadow = None;
            s.plate = None;
        });
        let l = layout_of(
            &TemplateSnapshot {
                blocks: vec![block(vec![text_layer(text, style)], Anchor::TopLeft)],
            },
            (800, 600),
            None,
        );
        Renderer::render_block(f, &l, 0).unwrap()
    };
    for id in f.bundled() {
        let family = f.get(id).family.clone();
        let painted = count_alpha(&bare(&family, "\u{13000}").image);
        assert_eq!(painted, 0, "{family}：四角が描かれた（{painted} 画素）");
    }
    let with = bare("Klee One", "あ\u{13000}い");
    let without = bare("Klee One", "あい");
    assert!(count_alpha(&with.image) > 0);
    assert!(
        with.image.width > without.image.width,
        "足りない字の幅を残す"
    );
}

/// 決め20：文字の層のフォントの鎖は1つの口（`text_chain`）で作り、書式の2つ目以降のフォントも見る（配置と足りない字の
/// 命令が同じ鎖）。持ち込みの Resource Han Rounded CN（画面のフォントのファイル）にだけ有る U+4E4A「乊」で見る。
#[test]
fn text_chain_uses_every_style_font() {
    let mut f = Fonts::new();
    f.load_bundled(&assets()).unwrap();
    let rh = f
        .load(&assets().join("fonts/resource-han-rounded-cn/ResourceHanRoundedCN-Regular.ttf"))
        .unwrap();
    let spec = vec![
        FontRefSpec {
            name: "Klee One".into(),
            sha256: None,
        },
        FontRefSpec {
            name: f.get(rh).family.clone(),
            sha256: Some(f.get(rh).sha256.clone()),
        },
    ];
    let (chain, font_missing) = f.text_chain(&spec, Direction::Horizontal, Lang::Ja);
    assert!(!font_missing);
    assert!(f.missing_glyphs("\u{4E4A}", &chain).is_empty());
    let fallback = f.fallback_chain(Direction::Horizontal, Lang::Ja);
    assert_eq!(f.missing_glyphs("\u{4E4A}", &fallback), vec!['\u{4E4A}']);
    let snap = TemplateSnapshot {
        blocks: vec![block(
            vec![text_layer(
                "\u{4E4A}",
                style_with(|s| s.fonts = spec.clone()),
            )],
            Anchor::TopLeft,
        )],
    };
    let l = Layouter::layout(
        &f,
        &HarfRustShaper,
        &Wcag,
        &snap,
        (1000, 800),
        &inserts(),
        None,
        Lang::Ja,
    );
    assert!(!l
        .issues
        .iter()
        .any(|(_, _, i)| matches!(i, Issue::MissingGlyph(_))));
}

#[test]
fn horizontal_shaping_mixes_fonts_by_grapheme() {
    let f = fonts();
    let chain = f.fallback_chain(Direction::Horizontal, Lang::Ja);
    let st = HarfRustShaper.shape(
        f,
        "Hanako 花子 😀\n二行目",
        &TextStyle::default(),
        &chain,
        40.0,
    );
    assert_eq!(st.lines.len(), 2);
    let used: std::collections::BTreeSet<String> = st.lines[0]
        .glyphs
        .iter()
        .map(|g| f.get(g.font).family.clone())
        .collect();
    assert!(
        used.contains("Caveat") && used.contains("Klee One") && used.contains("Noto Color Emoji"),
        "{used:?}"
    );
    assert!(st.width > 100.0 && st.lines[0].advance > st.lines[1].advance);
    assert!((st.height - (40.0 * 1.3 + st.ascent + st.descent)).abs() < 0.01);
    assert!(st.missing.is_empty());
    // 字間
    let wide = HarfRustShaper.shape(
        f,
        "ABC",
        &TextStyle {
            letter_spacing: 0.5,
            ..Default::default()
        },
        &chain,
        40.0,
    );
    let tight = HarfRustShaper.shape(f, "ABC", &TextStyle::default(), &chain, 40.0);
    assert!((wide.width - tight.width - 2.0 * 20.0).abs() < 0.01);
}

#[test]
fn vertical_shaping_uses_vert_forms_and_rotates_latin() {
    let f = fonts();
    let klee = f.by_family("Klee One").unwrap();
    let h = HarfRustShaper.shape(f, "「", &TextStyle::default(), &[klee], 40.0);
    let v_style = TextStyle {
        direction: Direction::Vertical,
        tcy: true,
        ..Default::default()
    };
    let v = HarfRustShaper.shape(f, "「撮影：ー」\nABC 12", &v_style, &[klee], 40.0);
    assert_eq!(v.lines.len(), 2);
    assert_ne!(
        v.lines[0].glyphs[0].gid, h.lines[0].glyphs[0].gid,
        "縦書きの字形（vert）"
    );
    assert!(v.lines[0].glyphs.iter().all(|g| !g.rotate90));
    let latin: Vec<&crate::shape::ShapedGlyph> =
        v.lines[1].glyphs.iter().filter(|g| g.rotate90).collect();
    assert_eq!(latin.len(), 3, "ABC は回す");
    let digits: Vec<&crate::shape::ShapedGlyph> =
        v.lines[1].glyphs.iter().filter(|g| !g.rotate90).collect();
    assert!(digits.len() >= 2, "12 は縦中横で回さない");
    assert!(
        v.lines[1].glyphs[0].x < v.lines[0].glyphs[0].x,
        "列は右から左"
    );
    assert!(v.height > 40.0 * 4.0 && v.width > 40.0 * 2.0);
    // 列の中の字は上から下へ
    assert!(v.lines[0].glyphs[1].y > v.lines[0].glyphs[0].y);
}

/// 段1設計 決め22（第4章 3.4 の［要実測］）：縦書きの字形を持つ同梱の3つのフォントで、試験の文の括弧・句読点・長音・小書きの
/// かなが縦の形（`vert`・`vrt2` の置き換え）になる。横と縦で組んだ字形の番号が同じ組は縦の形を持たない。
#[test]
fn vertical_forms_in_the_three_fonts() {
    let f = fonts();
    let v_style = TextStyle {
        direction: Direction::Vertical,
        ..Default::default()
    };
    let mut missing = Vec::new();
    for family in ["Klee One", "Yomogi", "LXGW WenKai Lite"] {
        let id = f
            .by_family(family)
            .unwrap_or_else(|| panic!("{family} が無い"));
        for ch in ["「", "」", "：", "ー", "、", "。", "ぁ", "ぃ", "っ"] {
            let h = HarfRustShaper.shape(f, ch, &TextStyle::default(), &[id], 40.0);
            let v = HarfRustShaper.shape(f, ch, &v_style, &[id], 40.0);
            if h.lines[0].glyphs[0].gid == v.lines[0].glyphs[0].gid {
                missing.push(format!("{family} {ch}"));
            }
        }
    }
    assert!(missing.is_empty(), "縦の形にならない：{missing:?}");
}

#[test]
fn layout_places_blocks_by_anchor_and_inset() {
    let photo = (1000u32, 800u32);
    let snap = TemplateSnapshot {
        blocks: [
            Anchor::TopLeft,
            Anchor::Center,
            Anchor::BottomRight,
            Anchor::Top,
        ]
        .iter()
        .map(|&a| block(vec![text_layer("花子", style_with(|_| {}))], a))
        .collect(),
    };
    let l = layout_of(&snap, photo, None);
    let b = &l.blocks;
    let inset = 0.03 * 800.0;
    assert!((b[0].bounds_px.x - inset).abs() < 0.01 && (b[0].bounds_px.y - inset).abs() < 0.01);
    assert!((b[1].bounds_px.x - (1000.0 - b[1].bounds_px.w) / 2.0).abs() < 0.01);
    assert!((b[2].bounds_px.x - (1000.0 - inset - b[2].bounds_px.w)).abs() < 0.01);
    assert!((b[2].bounds_px.y - (800.0 - inset - b[2].bounds_px.h)).abs() < 0.01);
    assert!((b[3].bounds_px.y - inset).abs() < 0.01);
    assert!(b[0].bounds_px.h > 0.03 * 800.0, "字の大きさは短辺の割合");
    assert!(l.issues.is_empty(), "{:?}", l.issues);
}

#[test]
fn layout_shrinks_large_blocks_and_flags_too_small() {
    let big = block(
        vec![text_layer(
            &"W".repeat(30),
            style_with(|s| s.size_ratio = 0.1),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(&TemplateSnapshot { blocks: vec![big] }, (1000, 800), None);
    assert!(l.blocks[0].scale < 1.0);
    assert!(
        (l.blocks[0].bounds_px.w - 0.4 * 800.0).abs() < 1.0,
        "長辺は短辺の40%"
    );
    let tiny = block(
        vec![text_layer(
            &"W".repeat(60),
            style_with(|s| s.size_ratio = 0.016),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(&TemplateSnapshot { blocks: vec![tiny] }, (1000, 800), None);
    assert_eq!(l.blocks[0].scale, 1.0, "縮めない");
    assert!(l.issues.iter().any(|(_, _, i)| *i == Issue::TooSmall));
}

#[test]
fn lines_with_empty_inserts_are_dropped() {
    let snap = TemplateSnapshot {
        blocks: vec![block(
            vec![text_layer(
                "{handle}\n{coholder}\n{shoot}",
                style_with(|_| {}),
            )],
            Anchor::TopLeft,
        )],
    };
    let l = layout_of(&snap, (1000, 800), None);
    let t = l.blocks[0].layers[0].text.as_ref().unwrap();
    assert_eq!(t.shaped.lines.len(), 2);
}

#[test]
fn auto_color_and_low_contrast_outline() {
    let auto = block(
        vec![text_layer(
            "花子",
            style_with(|s| s.color = ColorSpec::Auto),
        )],
        Anchor::Center,
    );
    let snap = TemplateSnapshot { blocks: vec![auto] };
    let bright = layout_of(&snap, (600, 400), Some(&bg(600, 400, 240)));
    assert_eq!(
        bright.blocks[0].layers[0].text.as_ref().unwrap().color,
        Color::BLACK
    );
    let dark = layout_of(&snap, (600, 400), Some(&bg(600, 400, 20)));
    assert_eq!(
        dark.blocks[0].layers[0].text.as_ref().unwrap().color,
        Color::WHITE
    );
    assert_eq!(
        Wcag.auto_color(Color::rgb(118, 118, 118)),
        Color::BLACK,
        "輝度 0.179 付近は黒"
    );
    assert_eq!(Wcag.auto_color(Color::rgb(110, 110, 110)), Color::WHITE);
    assert!((Wcag.contrast_ratio(Color::WHITE, Color::BLACK) - 21.0).abs() < 0.01);
    let gray = block(
        vec![text_layer(
            "花子",
            style_with(|s| {
                s.color = ColorSpec::Fixed(Color::rgb(128, 128, 128));
                s.outline = None;
            }),
        )],
        Anchor::Center,
    );
    let l = layout_of(
        &TemplateSnapshot { blocks: vec![gray] },
        (600, 400),
        Some(&bg(600, 400, 120)),
    );
    assert!(l.issues.iter().any(|(_, _, i)| *i == Issue::LowContrast));
    assert!(
        l.blocks[0].layers[0]
            .text
            .as_ref()
            .unwrap()
            .style
            .outline
            .is_some(),
        "縁取りを自動で付ける"
    );
    assert_eq!(Color::rgb(200, 30, 30).opposite(), Color::WHITE);
    assert_eq!(Color::WHITE.opposite(), Color::BLACK);
}

#[test]
fn render_block_draws_text_outline_shadow_plate() {
    let plain = block(
        vec![text_layer("花子 Hanako", style_with(|s| s.outline = None))],
        Anchor::TopLeft,
    );
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![plain],
        },
        (800, 600),
        None,
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    assert!(r.image.width > 50 && count_alpha(&r.image) > 100);
    assert!(r.pos.0 <= 18 && r.pos.1 <= 18, "{:?}", r.pos);
    assert!(opaque_colors(&r.image).contains(&[15, 15, 15]), "白い字");
    // 縁取り（赤）
    let red = Color::rgb(255, 0, 0);
    let outlined = block(
        vec![text_layer(
            "花子",
            style_with(|s| {
                s.outline = Some(Outline {
                    width: 0.1,
                    color: Some(red),
                })
            }),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![outlined],
        },
        (800, 600),
        None,
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    assert!(opaque_colors(&r.image).contains(&[15, 0, 0]), "赤い縁取り");
    // 影（青、右へ）
    let blue = Color::rgb(0, 0, 255);
    let shadowed = block(
        vec![text_layer(
            "花子",
            style_with(|s| {
                s.size_ratio = 0.1;
                s.outline = None;
                s.shadow = Some(Shadow {
                    angle: 0.0,
                    distance: 0.3,
                    blur: 0.1,
                    color: blue,
                    opacity: 1.0,
                });
            }),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![shadowed],
        },
        (800, 600),
        None,
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    let bluish = r
        .image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|p| p[3] > 100 && p[2] > 150 && p[0] < 100)
        .count();
    assert!(bluish > 50, "青い影 {bluish}");
    // 板（緑）
    let green = Color::rgb(0, 255, 0);
    let plated = block(
        vec![text_layer(
            "花子",
            style_with(|s| {
                s.outline = None;
                s.plate = Some(Plate {
                    color: green,
                    opacity: 1.0,
                    radius: 0.2,
                    padding: 0.3,
                });
            }),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![plated],
        },
        (800, 600),
        None,
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    // 中央の列で上から最初の描かれた画素は板の色（余白は板の角まで含むので、板は面の縁から離れる。段1設計 決め24）
    let top = (0..r.image.height)
        .map(|y| r.image.pixel(r.image.width / 2, y))
        .find(|p| p[3] > 0)
        .unwrap();
    assert_eq!(
        (top[0], top[1], top[2]),
        (0, 255, 0),
        "上の端は板の色 {top:?}"
    );
    // 回転した面は大きくなる
    let mut rotated = block(
        vec![text_layer("花子 Hanako", style_with(|_| {}))],
        Anchor::Center,
    );
    rotated.rotation = 45.0;
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![rotated],
        },
        (800, 600),
        None,
    );
    let r2 = Renderer::render_block(fonts(), &l, 0).unwrap();
    assert!(r2.image.height > r.image.height);
    // 面の上限（異常検出 IMG-008）
    let huge = block(
        vec![text_layer(
            &"W".repeat(400),
            style_with(|s| s.size_ratio = 0.2),
        )],
        Anchor::TopLeft,
    );
    let mut l = layout_of(
        &TemplateSnapshot { blocks: vec![huge] },
        (90000, 90000),
        None,
    );
    l.blocks[0].scale = 1.0;
    l.blocks[0].bounds_px.w = 20000.0;
    let e = Renderer::render_block(fonts(), &l, 0).err().unwrap();
    assert_eq!((e.category, e.number), (Category::IMG, 8));
}

#[test]
fn render_emoji_colrv1_has_multiple_colors() {
    let emoji = block(
        vec![text_layer(
            "😀🎉",
            style_with(|s| {
                s.size_ratio = 0.15;
                s.outline = None;
            }),
        )],
        Anchor::TopLeft,
    );
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![emoji],
        },
        (600, 600),
        None,
    );
    assert!(
        !l.issues
            .iter()
            .any(|(_, _, i)| *i == Issue::UndrawableGlyph),
        "{:?}",
        l.issues
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    let colors = opaque_colors(&r.image);
    assert!(colors.len() >= 4, "絵文字は色つき: {colors:?}");
}

/// 段1設計 決め26：COLRv1 の塗りの3つの分け。OpenType の COLR の円形の手順は「c₀＝c₁ かつ r₀＝r₁ なら何も塗らない」（半径0も）。
/// 色の点の無い色の線も何も塗らない。tiny-skia が組み立てない形（潰れた変換）は描けない塗り（字を描かずに「描けない字」）。
#[test]
fn colr_shade_follows_opentype() {
    use crate::render::{shade, Shade};
    use skrifa::color::{Brush, ColorStop, Extend};
    use skrifa::raw::types::Point;
    use tiny_skia::Transform;
    let stops = [
        ColorStop {
            offset: 0.0,
            palette_index: 0,
            alpha: 1.0,
        },
        ColorStop {
            offset: 1.0,
            palette_index: 1,
            alpha: 1.0,
        },
    ];
    let color = |i: u16, _a: f32| {
        if i == 0 {
            tiny_skia::Color::WHITE
        } else {
            tiny_skia::Color::BLACK
        }
    };
    let radial = |c0: f32, r0: f32, c1: f32, r1: f32| Brush::RadialGradient {
        c0: Point::new(c0, 5.0),
        r0,
        c1: Point::new(c1, 5.0),
        r1,
        color_stops: &stops,
        extend: Extend::Pad,
    };
    let id = Transform::identity();
    assert!(matches!(
        shade(radial(5.0, 0.0, 5.0, 0.0), id, &color),
        Shade::Nothing
    ));
    assert!(matches!(
        shade(radial(5.0, 3.0, 5.0, 3.0), id, &color),
        Shade::Nothing
    ));
    assert!(matches!(
        shade(radial(5.0, 0.0, 5.0, 10.0), id, &color),
        Shade::Paint(_)
    ));
    fn linear(stops: &[ColorStop]) -> Brush<'_> {
        Brush::LinearGradient {
            p0: Point::new(0.0, 0.0),
            p1: Point::new(10.0, 0.0),
            color_stops: stops,
            extend: Extend::Pad,
        }
    }
    assert!(matches!(shade(linear(&stops), id, &color), Shade::Paint(_)));
    // 平たく潰す変換の中は degenerate で描かない（拡大縮小だけの0も、傾きで潰れるのも）
    assert!(matches!(
        shade(linear(&stops), Transform::from_scale(1.0, 0.0), &color),
        Shade::Nothing
    ));
    assert!(matches!(
        shade(
            linear(&stops),
            Transform::from_row(1.0, 1.0, 1.0, 1.0, 0.0, 0.0),
            &color
        ),
        Shade::Nothing
    ));
    assert!(matches!(shade(linear(&[]), id, &color), Shade::Nothing));
    // tiny-skia が組み立てない形（長さが有限でない）は描けない塗り
    let far = Brush::LinearGradient {
        p0: Point::new(0.0, 0.0),
        p1: Point::new(f32::INFINITY, 0.0),
        color_stops: &stops,
        extend: Extend::Pad,
    };
    assert!(matches!(shade(far, id, &color), Shade::Unbuildable));
}

/// 第4章 6.3 の判定の一部（段1設計 決め26）：同梱の Noto Color Emoji の色の字形を全部、製品の描画で描く。どれも描け（描けない
/// 塗りが無い）、インクがある。
#[test]
fn colrv1_every_emoji_glyph_draws() {
    use skrifa::raw::TableProvider;
    use skrifa::MetadataProvider;
    let f = fonts();
    let id = f.by_family("Noto Color Emoji").unwrap();
    let fref = f.font_ref(id);
    let n = fref.maxp().unwrap().num_glyphs() as u32;
    let colr = fref.color_glyphs();
    // NRSD_COLR_OUT があれば、字ごとに「字の番号（u32 LE）＋64×64 の straight の RGBA」を1つのファイルに書く（Skia との見比べ。
    // tools/colr_compare.py。段1設計 決め27）
    let mut dump = std::env::var_os("NRSD_COLR_OUT").map(|_| Vec::<u8>::new());
    let (mut total, mut undrawn, mut empty) = (0, Vec::new(), Vec::new());
    for gid in 1..n {
        if colr.get(skrifa::GlyphId::new(gid)).is_none() {
            continue;
        }
        total += 1;
        let g = crate::shape::ShapedGlyph {
            font: id,
            gid,
            x: 8.0,
            y: 48.0,
            rotate90: false,
        };
        let ts = crate::render::glyph_transform(&g, 1.0, (0.0, 0.0));
        let mut pm = tiny_skia::Pixmap::new(64, 64).unwrap();
        if !crate::render::draw_color_glyph(f, &g, 48.0, ts, &mut pm) {
            undrawn.push(gid);
        } else if pm.pixels().iter().all(|p| p.alpha() == 0) {
            empty.push(gid);
        }
        if let Some(d) = dump.as_mut() {
            d.extend_from_slice(&gid.to_le_bytes());
            for p in pm.pixels() {
                let c = p.demultiply();
                d.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
            }
        }
    }
    if let (Some(d), Some(path)) = (dump, std::env::var_os("NRSD_COLR_OUT")) {
        std::fs::write(path, d).unwrap();
    }
    assert!(total > 3000, "色の字形の数 {total}");
    assert!(
        undrawn.is_empty() && empty.is_empty(),
        "全 {total}：描けない {undrawn:?}、インク無し {empty:?}"
    );
    println!("COLRv1: {total} color glyphs drawn");
}

#[test]
fn image_layer_is_recolored_and_scaled() {
    let mut rgba = vec![0u8; 20 * 10 * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        *px = [200, 100, 50, if i % 20 < 10 { 255 } else { 0 }];
    }
    let img = Arc::new(RgbaImage {
        width: 20,
        height: 10,
        rgba,
    });
    let layer = Layer {
        id: "logo".into(),
        name: "ロゴ".into(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.0),
        rotation: 0.0,
        kind: LayerKind::Image {
            image: ImageLayer {
                asset: "x".into(),
                width: 0.2,
                recolor: Recolor::Black,
                image: Some(img),
            },
        },
    };
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![block(vec![layer], Anchor::TopLeft)],
        },
        (1000, 500),
        None,
    );
    assert!(
        (l.blocks[0].bounds_px.w - 100.0).abs() < 0.01
            && (l.blocks[0].bounds_px.h - 50.0).abs() < 0.01
    );
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    let colors = opaque_colors(&r.image);
    assert_eq!(colors.len(), 1);
    assert!(colors.contains(&[0, 0, 0]));
    assert!(
        count_alpha(&r.image) > 2000 && count_alpha(&r.image) < 3500,
        "{}",
        count_alpha(&r.image)
    );
}

/// 段1設計 決め24 の (a)：まとまりの枠は、層の箱を層の回転で回した範囲を含む（回さない層は今と同じ）。
#[test]
fn rotated_layer_widens_the_frame() {
    let frame = |rotation: f32| {
        let logo = Layer {
            id: "logo".into(),
            name: "ロゴ".into(),
            visible: true,
            locked: false,
            opacity: 1.0,
            offset: (0.0, 0.0),
            rotation,
            kind: LayerKind::Image {
                image: ImageLayer {
                    asset: "x".into(),
                    width: 0.3,
                    recolor: Recolor::None,
                    image: Some(Arc::new(RgbaImage {
                        width: 40,
                        height: 10,
                        rgba: vec![255; 40 * 10 * 4],
                    })),
                },
            },
        };
        let snap = TemplateSnapshot {
            blocks: vec![block(vec![logo], Anchor::TopLeft)],
        };
        layout_of(&snap, (1000, 500), None).blocks[0].bounds_px
    };
    let flat = frame(0.0);
    assert!(
        (flat.w - 150.0).abs() < 0.01 && (flat.h - 37.5).abs() < 0.01,
        "{flat:?}"
    );
    let up = frame(90.0);
    assert!(
        (up.w - 37.5).abs() < 0.01 && (up.h - 150.0).abs() < 0.01,
        "{up:?}"
    );
    // 回した層の枠も基準点と余白で置く
    let inset = 0.03 * 500.0;
    assert!(
        (up.x - inset).abs() < 0.01 && (up.y - inset).abs() < 0.01,
        "{up:?}"
    );
}

/// 段1設計 決め23（第4章 3.5 の3つの OS の描画の一致の幅）：決まった見本の札を製品の配置と描画で描く。何かが描かれる事を
/// 見て、`NRSD_PIXELS_OUT` があれば灰色の地に重ねた RGB を PPM（P6）で `render_<札>.ppm` に書く。CI の pixels の段が3つの
/// OS で流し、pixels-compare が第1章 14.2 の5 の許し方で比べる。
#[test]
fn render_cards_for_pixels() {
    let font = |name: &str| {
        vec![FontRefSpec {
            name: name.into(),
            sha256: None,
        }]
    };
    let mut cards: Vec<(&str, Block)> = Vec::new();
    for (name, family, text) in [
        ("klee", "Klee One", "撮影 Cosplay 2026「無断転載禁止」"),
        ("yomogi", "Yomogi", "撮影 Cosplay 2026「無断転載禁止」"),
        ("lxgw", "LXGW WenKai Lite", "摄影 Cosplay 2026「禁止转载」"),
        ("caveat", "Caveat", "Photo by Cosplay 2026"),
    ] {
        let style = style_with(|s| {
            s.fonts = font(family);
            s.size_ratio = 0.06;
        });
        cards.push((name, block(vec![text_layer(text, style)], Anchor::TopLeft)));
    }
    for (name, family) in [
        ("v_klee", "Klee One"),
        ("v_yomogi", "Yomogi"),
        ("v_lxgw", "LXGW WenKai Lite"),
    ] {
        let style = style_with(|s| {
            s.fonts = font(family);
            s.size_ratio = 0.06;
            s.direction = Direction::Vertical;
        });
        let layer = text_layer("「撮影：ー、。」ぁぃっ", style);
        cards.push((name, block(vec![layer], Anchor::TopRight)));
    }
    let emoji = style_with(|s| {
        s.size_ratio = 0.12;
        s.outline = None;
    });
    cards.push((
        "emoji",
        block(vec![text_layer("😀🎉🌈✨", emoji)], Anchor::Center),
    ));
    let decorated = style_with(|s| {
        s.size_ratio = 0.08;
        s.outline = Some(Outline {
            width: 0.08,
            color: Some(Color::BLACK),
        });
        s.shadow = Some(Shadow {
            angle: 135.0,
            distance: 0.05,
            blur: 0.05,
            color: Color::BLACK,
            opacity: 0.6,
        });
        s.plate = Some(Plate {
            color: Color::rgb(20, 60, 120),
            opacity: 0.5,
            radius: 0.2,
            padding: 0.2,
        });
        s.rotation = 12.0;
        s.opacity = 0.8;
    });
    cards.push((
        "decorated",
        block(
            vec![text_layer("@cosplayer 2026", decorated)],
            Anchor::BottomRight,
        ),
    ));
    let mut rgba = vec![0u8; 64 * 32 * 4];
    for (i, px) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % 64) as u8, (i / 64) as u8);
        *px = [x * 4, y * 8, 255 - x * 4, 128 + y * 4];
    }
    let logo = Layer {
        id: "logo".into(),
        name: "ロゴ".into(),
        visible: true,
        locked: false,
        opacity: 0.7,
        offset: (0.0, 0.0),
        rotation: 15.0,
        kind: LayerKind::Image {
            image: ImageLayer {
                asset: "x".into(),
                width: 0.3,
                recolor: Recolor::None,
                image: Some(Arc::new(RgbaImage {
                    width: 64,
                    height: 32,
                    rgba,
                })),
            },
        },
    };
    cards.push(("image", block(vec![logo], Anchor::BottomLeft)));
    let out = std::env::var_os("NRSD_PIXELS_OUT").map(PathBuf::from);
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).unwrap();
    }
    let mut clipped = Vec::new();
    for (name, b) in cards {
        let l = layout_of(&TemplateSnapshot { blocks: vec![b] }, (800, 600), None);
        assert!(
            !l.issues
                .iter()
                .any(|(_, _, i)| *i == Issue::UndrawableGlyph),
            "{name}: {:?}",
            l.issues
        );
        let r = Renderer::render_block(fonts(), &l, 0).unwrap();
        assert!(count_alpha(&r.image) > 100, "{name} が描かれない");
        // 描いた面の縁の画素は透明（回した層や飾りが面の縁で切れていない。決め24）
        let (w, h) = (r.image.width as usize, r.image.height as usize);
        let edge = (0..w)
            .flat_map(|x| [(x, 0), (x, h - 1)])
            .chain((0..h).flat_map(|y| [(0, y), (w - 1, y)]))
            .filter(|&(x, y)| r.image.rgba[(y * w + x) * 4 + 3] > 0)
            .count();
        if edge > 0 {
            clipped.push(format!("{name}：{edge}"));
        }
        if let Some(dir) = &out {
            // 灰色（128）の地に straight α で重ねる（透けの差も画素に出る）
            let mut ppm = format!("P6\n{} {}\n255\n", r.image.width, r.image.height).into_bytes();
            for p in r.image.rgba.as_chunks::<4>().0 {
                let a = p[3] as u32;
                for c in &p[..3] {
                    ppm.push(((*c as u32 * a + 128 * (255 - a) + 127) / 255) as u8);
                }
            }
            std::fs::write(dir.join(format!("render_{name}.ppm")), ppm).unwrap();
        }
    }
    assert!(
        clipped.is_empty(),
        "面の縁に描かれた画素がある（切れている）：{clipped:?}"
    );
}

#[test]
fn tile_positions_cover_the_photo() {
    let t = Tiling {
        spacing: (0.1, 0.1),
        ..Tiling::default()
    };
    let pos = Renderer::tile_positions(&t, (100, 50), (1000, 800));
    assert!(pos.len() > 20);
    assert!(
        pos.iter().any(|p| p.0 < 0) && pos.iter().any(|p| p.0 + 100 > 1000),
        "端で切れる分も含む"
    );
    let grid = Renderer::tile_positions(
        &Tiling {
            pattern: Pattern::Grid,
            ..t
        },
        (100, 50),
        (1000, 800),
    );
    let xs_diag: std::collections::BTreeSet<i32> = pos.iter().map(|p| p.0).collect();
    let xs_grid: std::collections::BTreeSet<i32> = grid.iter().map(|p| p.0).collect();
    assert!(xs_diag.len() > xs_grid.len(), "斜めは奇数行をずらす");
    let mut tiled = block(vec![text_layer("花子", style_with(|_| {}))], Anchor::Center);
    tiled.placement = Placement::Tile;
    let l = layout_of(
        &TemplateSnapshot {
            blocks: vec![tiled],
        },
        (600, 400),
        None,
    );
    assert!(l.blocks[0].tiling.is_some());
    let tile = Renderer::render_tile(fonts(), &l, 0).unwrap();
    assert!(count_alpha(&tile) > 0);
    let max_a = tile
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| p[3])
        .max()
        .unwrap();
    assert!(max_a <= 60, "不透明度 20%: {max_a}");
}

#[test]
fn composite_onto_srgb8_and_adobe_rgb16() {
    let engine = core_image::color::default_engine();
    let b = block(
        vec![text_layer("花子", style_with(|s| s.outline = None))],
        Anchor::TopLeft,
    );
    let l = layout_of(&TemplateSnapshot { blocks: vec![b] }, (300, 200), None);
    let r = Renderer::render_block(fonts(), &l, 0).unwrap();
    let photo = Image::new_rgb8(300, 200, vec![128; 300 * 200 * 3]);
    let out = Renderer::composite(
        &photo,
        &[(Arc::new(r.image.clone()), r.pos)],
        engine.as_ref(),
    )
    .unwrap();
    let Pixels::Rgb8(v) = &out.pixels else {
        panic!()
    };
    assert!(v.iter().any(|&x| x > 200), "白い字が乗る");
    assert!(
        v.iter().filter(|&&x| x == 128).count() > v.len() / 2,
        "他は元のまま"
    );
    // 16ビットの Adobe RGB：白は白のまま、ビット数は16
    let mut p16 = Image::new_rgb8(40, 20, Vec::new());
    p16.pixels = Pixels::Rgb16(vec![20000; 40 * 20 * 3]);
    p16.icc = Some(core_image::color::adobe_rgb_icc().unwrap());
    p16.icc_source = IccSource::Embedded;
    let white = RgbaImage {
        width: 10,
        height: 10,
        rgba: [255, 255, 255, 255].repeat(100),
    };
    let out = Renderer::composite(&p16, &[(Arc::new(white), (5, 5))], engine.as_ref()).unwrap();
    assert_eq!(out.bit_depth(), 16);
    let Pixels::Rgb16(v) = &out.pixels else {
        panic!()
    };
    let i = (7 * 40 + 7) * 3;
    assert!(
        v[i] > 65000 && v[i + 1] > 65000 && v[i + 2] > 65000,
        "{:?}",
        &v[i..i + 3]
    );
    assert_eq!(v[0], 20000);
    // 半透明は混ざる
    let half = RgbaImage {
        width: 2,
        height: 2,
        rgba: [0, 0, 0, 128].repeat(4),
    };
    let out = Renderer::composite(&photo, &[(Arc::new(half), (0, 0))], engine.as_ref()).unwrap();
    let Pixels::Rgb8(v) = &out.pixels else {
        panic!()
    };
    assert!((v[0] as i32 - 64).abs() <= 1);
}

/// 第4章 3.5 の判定（段1設計 決め25）：16ビットの Adobe RGB の写真に、白・黒・原色・二次色の不透明の札を重ね、重ねた画素を
/// Adobe RGB (1998) の定めで読んだ色と、札の sRGB の値の色差 ΔE2000 の最大が1未満。同じ画素を sRGB とみなせば1を超える
/// （色空間を取り違えれば落ちる比べである事）。
#[test]
fn composite_onto_adobe_rgb16_keeps_colors_within_delta_e_1() {
    use core_image::testing::{adobe_rgb_to_lab, delta_e_2000, srgb8_to_lab};
    let engine = core_image::color::default_engine();
    let colors: [[u8; 3]; 8] = [
        [255, 255, 255],
        [0, 0, 0],
        [255, 0, 0],
        [0, 255, 0],
        [0, 0, 255],
        [0, 255, 255],
        [255, 0, 255],
        [255, 255, 0],
    ];
    let mut photo = Image::new_rgb8(32, 4, Vec::new());
    photo.pixels = Pixels::Rgb16(vec![30000; 32 * 4 * 3]);
    photo.icc = Some(core_image::color::adobe_rgb_icc().unwrap());
    photo.icc_source = IccSource::Embedded;
    let cards: Vec<_> = colors
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let card = RgbaImage {
                width: 4,
                height: 4,
                rgba: [c[0], c[1], c[2], 255].repeat(16),
            };
            (Arc::new(card), ((i * 4) as i32, 0))
        })
        .collect();
    let out = Renderer::composite(&photo, &cards, engine.as_ref()).unwrap();
    assert_eq!(out.bit_depth(), 16);
    let Pixels::Rgb16(v) = &out.pixels else {
        panic!()
    };
    let (mut worst, mut as_srgb) = ((0.0f64, [0u8; 3]), 0.0f64);
    for (i, c) in colors.iter().enumerate() {
        let k = (32 + i * 4 + 1) * 3;
        let px = [v[k], v[k + 1], v[k + 2]];
        let got = adobe_rgb_to_lab(px.map(|x| x as f64 / 65535.0));
        let e = delta_e_2000(got, srgb8_to_lab(c));
        if e > worst.0 {
            worst = (e, *c);
        }
        // 取り違えの比べ（青は2つの色空間で原色が同じなので差が小さい。最大で見る）
        let wrong = srgb8_to_lab(&px.map(|x| (x / 257) as u8));
        as_srgb = as_srgb.max(delta_e_2000(wrong, srgb8_to_lab(c)));
    }
    assert!(worst.0 < 1.0, "最大の色差 {worst:?}");
    assert!(as_srgb > 1.0, "sRGB とみなした色差の最大 {as_srgb}");
    println!(
        "composite onto Adobe RGB 16-bit: max ΔE2000 {:.3} at {:?}; read as sRGB {as_srgb:.1}",
        worst.0, worst.1
    );
}

/// 背景が無い時の「自動」は白の背景とみなして黒（段1設計 決め7・16）。
#[test]
fn auto_color_without_background_is_black() {
    let b = block(
        vec![text_layer(
            "花子",
            style_with(|s| s.color = ColorSpec::Auto),
        )],
        Anchor::Center,
    );
    let l = layout_of(&TemplateSnapshot { blocks: vec![b] }, (600, 400), None);
    assert_eq!(
        l.blocks[0].layers[0].text.as_ref().unwrap().color,
        Color::BLACK
    );
}

/// 字形を描く位置は1/4画素の単位（第4章 3.5。段1設計 決め15）。
#[test]
fn glyph_positions_snap_to_quarter_pixels() {
    let g = crate::shape::ShapedGlyph {
        font: crate::fonts::FontId(0),
        gid: 1,
        x: 10.1,
        y: 3.37,
        rotate90: false,
    };
    let t = crate::render::glyph_transform(&g, 1.0, (0.0, 0.0));
    assert_eq!((t.tx, t.ty), (10.0, 3.25));
    let t = crate::render::glyph_transform(&g, 2.0, (0.3, 0.0));
    assert_eq!((t.tx, t.ty), (20.5, 6.75));
    assert_eq!(crate::render::quarter(-1.13), -1.25);
}

/// 変換を呼んだ回数を数える色の部品。
struct CountingEngine {
    inner: Box<dyn core_image::color::ColorEngine>,
    converts: std::sync::atomic::AtomicUsize,
}

impl core_image::color::ColorEngine for CountingEngine {
    fn to_srgb(&self, image: &Image) -> Result<Image, core_common::error::Event> {
        self.inner.to_srgb(image)
    }
    fn convert_to(&self, image: &Image, icc: &[u8]) -> Result<Image, core_common::error::Event> {
        self.converts
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.inner.convert_to(image, icc)
    }
}

/// 読めない ICC（core-image の IMG-009）の写真は sRGB とみなし、重ねる面を変換しない（段1設計 決め14）。
#[test]
fn composite_treats_unusable_icc_as_srgb() {
    let engine = CountingEngine {
        inner: core_image::color::default_engine(),
        converts: 0.into(),
    };
    let mut photo = Image::new_rgb8(20, 20, vec![128; 20 * 20 * 3]);
    photo.icc = Some(vec![1, 2, 3]);
    photo.icc_source = IccSource::Unusable;
    let white = RgbaImage {
        width: 4,
        height: 4,
        rgba: [255, 255, 255, 255].repeat(16),
    };
    let out = Renderer::composite(&photo, &[(Arc::new(white), (2, 2))], &engine).unwrap();
    assert_eq!(
        engine.converts.load(std::sync::atomic::Ordering::SeqCst),
        0,
        "重ねる面を読めない ICC へ変換しない"
    );
    let Pixels::Rgb8(v) = &out.pixels else {
        panic!()
    };
    let i = (3 * 20 + 3) * 3;
    assert_eq!(&v[i..i + 3], &[255, 255, 255]);
    assert_eq!(out.icc, photo.icc, "元の ICC は持ったまま");
}

fn figure_png() -> Vec<u8> {
    let mut pm = tiny_skia::Pixmap::new(40, 30).unwrap();
    pm.fill(tiny_skia::Color::from_rgba8(220, 30, 30, 255));
    pm.encode_png().unwrap()
}

fn report(kind: DocKind, archival: Archival, lang: Lang, embedded: Vec<Embedded>) -> PdfDocument {
    PdfDocument {
        kind,
        title: "報告書".into(),
        lang,
        archival,
        sections: vec![
            Section::Heading { level: 1, text: "報告書".into() },
            Section::Paragraph("これは試験の文です。".repeat(30)),
            Section::Heading { level: 2, text: "Details / 詳細".into() },
            Section::Table {
                header: vec!["項目".into(), "値".into()],
                rows: vec![vec!["識別番号".into(), "00000-00000-000".into()], vec!["日付".into(), "2026-10-03".into()]],
            },
            Section::Figure { png: figure_png(), alt: "赤い四角".into(), width_pt: 100.0 },
            Section::Paragraph("Second paragraph with Latin text, wrapped by the shaper when it is long enough to exceed the width of the page.".into()),
        ],
        embedded,
        created: (2026, 10, 3),
    }
}

/// CI の veraPDF（第1章 10.11、第11章 8.1。tools/verapdf_check.sh）のために、`NRSD_PDF_OUT` が有れば PDF をそこへ書く。
fn pdf_out(name: &str, bytes: &[u8]) {
    if let Some(dir) = std::env::var_os("NRSD_PDF_OUT") {
        let p = std::path::Path::new(&dir).join(name);
        std::fs::write(&p, bytes).unwrap();
    }
}

#[test]
fn pdf_a3u_ua_validates_with_embedded_file() {
    let e = Embedded {
        name: "manifest-sha256.txt".into(),
        mime: "text/plain".into(),
        description: "hashes".into(),
        association: Association::Data,
        data: b"abc  file.jpg\n".to_vec(),
    };
    let bytes = Krilla
        .pdf_a(
            fonts(),
            &report(DocKind::CaseReport, Archival::A3u, Lang::Ja, vec![e]),
        )
        .unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    pdf_out("case-report-a3u-ja.pdf", &bytes);
    assert!(bytes.len() > 10_000, "フォントを埋め込む");
    let s = String::from_utf8_lossy(&bytes);
    assert!(
        s.contains("/EmbeddedFiles") || s.contains("/AF"),
        "埋め込みファイル"
    );
    assert!(s.contains("pdfaid:part"), "PDF/A の XMP");
    // 英語・中国語も
    let en = Krilla
        .pdf_a(
            fonts(),
            &report(DocKind::EmergencyKit, Archival::A2u, Lang::En, vec![]),
        )
        .unwrap();
    pdf_out("emergency-kit-a2u-en.pdf", &en);
    let zh = Krilla
        .pdf_a(
            fonts(),
            &report(DocKind::EmergencyKit, Archival::A2u, Lang::ZhHans, vec![]),
        )
        .unwrap();
    pdf_out("emergency-kit-a2u-zh.pdf", &zh);
}

#[test]
fn pdf_a2u_with_embedded_file_fails_validation() {
    let e = Embedded {
        name: "x.txt".into(),
        mime: "text/plain".into(),
        description: "x".into(),
        association: Association::Data,
        data: b"x".to_vec(),
    };
    let f = Krilla
        .pdf_a(
            fonts(),
            &report(DocKind::EmergencyKit, Archival::A2u, Lang::Ja, vec![e]),
        )
        .unwrap_err();
    assert_eq!((f.category, f.number), (Category::BAK, 1));
    let f = Krilla
        .pdf_a(
            fonts(),
            &report(
                DocKind::CaseReport,
                Archival::A2u,
                Lang::Ja,
                vec![Embedded {
                    name: "y.txt".into(),
                    mime: "text/plain".into(),
                    description: "y".into(),
                    association: Association::Data,
                    data: b"y".to_vec(),
                }],
            ),
        )
        .unwrap_err();
    assert_eq!((f.category, f.number), (Category::CAS, 1));
}

#[test]
fn style_serde_uses_chapter_15_names() {
    let s = TextStyle::default();
    let j = serde_json::to_value(&s).unwrap();
    assert_eq!(j["color"], "auto");
    assert_eq!(j["direction"], "horizontal");
    assert_eq!(j["align"], "start");
    let b = block(vec![], Anchor::BottomRight);
    let j = serde_json::to_value(&b).unwrap();
    assert_eq!(j["anchor"], "bottom-right");
    assert_eq!(j["placement"], "single");
    let t: Tiling = serde_json::from_str(
        r#"{"pattern":"diagonal","angle":-30,"spacing":[0.25,0.25],"opacity":0.2}"#,
    )
    .unwrap();
    assert_eq!(t, Tiling::default());
    let c: ColorSpec = serde_json::from_str("\"#FF8800\"").unwrap();
    assert_eq!(c, ColorSpec::Fixed(Color::rgb(255, 136, 0)));
    let layer = text_layer("x", s);
    let j = serde_json::to_value(&layer).unwrap();
    assert_eq!(j["kind"], "text");
}
