// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-110：フォント（第4章 6.1〜6.4、3.3、3.4）。同梱の5本と持ち込み。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::text::Lang;
use read_fonts::TableProvider;
use skrifa::raw::types::NameId;
use skrifa::{FontRef, MetadataProvider};

use crate::inp;
use crate::style::{Direction, FontRefSpec};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontId(pub usize);

/// 持ち込みのフォントの上限（第4章 6.4）。
pub(crate) const MAX_FONT_BYTES: u64 = 50 * 1024 * 1024;

/// 同梱のフォント（第4章 6.1）：家族名と `assets/fonts/` からの相対の場所。
pub const BUNDLED: &[(&str, &str)] = &[
    ("Caveat", "caveat/Caveat[wght].ttf"),
    ("Klee One", "klee-one/KleeOne-Regular.ttf"),
    ("Yomogi", "yomogi/Yomogi-Regular.ttf"),
    (
        "LXGW WenKai Lite",
        "lxgw-wenkai-lite/LXGWWenKaiLite-Regular.ttf",
    ),
    (
        "Noto Color Emoji",
        "noto-color-emoji/NotoColorEmoji-Regular.ttf",
    ),
];

pub struct LoadedFont {
    pub family: String,
    pub sha256: String,
    pub data: Arc<Vec<u8>>,
    pub path: PathBuf,
    pub bundled: bool,
    pub has_vert: bool,
    pub has_colr: bool,
    pub has_wght: bool,
    pub upem: u16,
}

#[derive(Default)]
pub struct Fonts {
    fonts: Vec<LoadedFont>,
}

fn family_name(font: &FontRef) -> Option<String> {
    for id in [NameId::TYPOGRAPHIC_FAMILY_NAME, NameId::FAMILY_NAME] {
        if let Some(s) = font.localized_strings(id).english_or_first() {
            let t = s.to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    None
}

fn has_gsub_feature(font: &FontRef, tag: &[u8; 4]) -> bool {
    let Ok(gsub) = font.gsub() else {
        return false;
    };
    let Ok(list) = gsub.feature_list() else {
        return false;
    };
    list.feature_records()
        .iter()
        .any(|r| r.feature_tag() == read_fonts::types::Tag::new(tag))
}

impl Fonts {
    pub fn new() -> Fonts {
        Fonts::default()
    }

    /// 同梱の5本を読む（無いファイルは INP-012）。
    pub fn load_bundled(&mut self, assets_dir: &Path) -> Result<(), Event> {
        for (_, rel) in BUNDLED {
            self.load_inner(&assets_dir.join("fonts").join(rel), true)?;
        }
        Ok(())
    }

    /// 持ち込み（TTF・OTF、50MB まで。第4章 6.4）。
    pub fn load(&mut self, path: &Path) -> Result<FontId, Event> {
        self.load_inner(path, false)
    }

    fn load_inner(&mut self, path: &Path, bundled: bool) -> Result<FontId, Event> {
        let meta = std::fs::metadata(path).map_err(|_| inp(12))?;
        if meta.len() > MAX_FONT_BYTES {
            return Err(inp(12));
        }
        let data = std::fs::read(path).map_err(|_| inp(12))?;
        let sha256 = core_common::hash::hex(&core_common::hash::sha256(&data));
        if let Some(i) = self.fonts.iter().position(|f| f.sha256 == sha256) {
            return Ok(FontId(i));
        }
        let font = FontRef::new(&data).map_err(|_| inp(12))?;
        let family = family_name(&font).ok_or_else(|| inp(12))?;
        let upem = font.head().map(|h| h.units_per_em()).map_err(|_| inp(12))?;
        let has_vert = has_gsub_feature(&font, b"vert");
        let has_colr = font.colr().is_ok();
        let has_wght = font
            .axes()
            .iter()
            .any(|a| a.tag() == read_fonts::types::Tag::new(b"wght"));
        // 輪郭か色の字形のどちらかは要る
        if font
            .outline_glyphs()
            .get(read_fonts::types::GlyphId::new(0))
            .is_none()
            && !has_colr
        {
            return Err(inp(12));
        }
        self.fonts.push(LoadedFont {
            family,
            sha256,
            data: Arc::new(data),
            path: path.to_path_buf(),
            bundled,
            has_vert,
            has_colr,
            has_wght,
            upem,
        });
        Ok(FontId(self.fonts.len() - 1))
    }

    pub fn get(&self, id: FontId) -> &LoadedFont {
        &self.fonts[id.0]
    }
    pub(crate) fn font_ref(&self, id: FontId) -> FontRef<'_> {
        FontRef::new(&self.fonts[id.0].data).expect("読めた時に確かめた")
    }
    pub fn bundled(&self) -> Vec<FontId> {
        (0..self.fonts.len())
            .filter(|i| self.fonts[*i].bundled)
            .map(FontId)
            .collect()
    }
    pub fn all(&self) -> Vec<FontId> {
        (0..self.fonts.len()).map(FontId).collect()
    }

    /// 家族名（同梱）または家族名と SHA-256（持ち込み）で引く。無ければ None（`Issue::FontMissing`）。
    pub fn resolve(&self, family: &str, sha256: Option<&str>) -> Option<FontId> {
        match sha256 {
            Some(h) => self.fonts.iter().position(|f| f.sha256 == h).map(FontId),
            None => self
                .fonts
                .iter()
                .position(|f| f.bundled && f.family == family)
                .map(FontId),
        }
    }

    pub fn by_family(&self, family: &str) -> Option<FontId> {
        self.fonts
            .iter()
            .position(|f| f.family == family)
            .map(FontId)
    }

    /// 既定の並び（第4章 6.2）。読めていないフォントは飛ばす。
    pub fn fallback_chain(&self, direction: Direction, lang: Lang) -> Vec<FontId> {
        let names: &[&str] = match (direction, lang) {
            (Direction::Horizontal, Lang::ZhHans) => {
                &["LXGW WenKai Lite", "Caveat", "Klee One", "Noto Color Emoji"]
            }
            (Direction::Horizontal, _) => {
                &["Caveat", "Klee One", "LXGW WenKai Lite", "Noto Color Emoji"]
            }
            (Direction::Vertical, Lang::ZhHans) => {
                &["LXGW WenKai Lite", "Klee One", "Noto Color Emoji", "Caveat"]
            }
            (Direction::Vertical, _) => {
                &["Klee One", "LXGW WenKai Lite", "Noto Color Emoji", "Caveat"]
            }
        };
        names.iter().filter_map(|n| self.by_family(n)).collect()
    }

    /// 文字の層のフォントの鎖（第4章 3.3・6.2・6.4。配置と足りない字の命令が同じ鎖で見る。段1設計 決め20）：書式の
    /// フォントを名と SHA-256 で引き（無い物があれば2つ目が真で `FontMissing`）、既定の並びを後ろに足し、縦書きは縦の
    /// 字形を持つフォントを主にする。
    pub fn text_chain(
        &self,
        fonts: &[FontRefSpec],
        direction: Direction,
        lang: Lang,
    ) -> (Vec<FontId>, bool) {
        let mut chain: Vec<FontId> = Vec::new();
        let mut font_missing = false;
        for f in fonts {
            match self.resolve(&f.name, f.sha256.as_deref()) {
                Some(id) => chain.push(id),
                None => font_missing = true,
            }
        }
        if chain.is_empty() {
            chain = self.fallback_chain(direction, lang);
        } else {
            for f in self.fallback_chain(direction, lang) {
                if !chain.contains(&f) {
                    chain.push(f);
                }
            }
        }
        if direction == Direction::Vertical {
            // 縦書きの字形を持たないフォントは主にしない（第4章 3.3）
            if let Some(p) = chain.iter().position(|&f| self.supports_vertical(f)) {
                let f = chain.remove(p);
                chain.insert(0, f);
            }
        }
        (chain, font_missing)
    }

    pub fn supports_vertical(&self, id: FontId) -> bool {
        self.fonts[id.0].has_vert
    }

    pub(crate) fn has_glyph(&self, id: FontId, ch: char) -> bool {
        let f = self.font_ref(id);
        matches!(f.charmap().map(ch), Some(g) if g.to_u32() != 0)
    }

    /// どのフォントにも無い字（空白・制御は除く。第4章 3.4）。
    pub fn missing_glyphs(&self, text: &str, chain: &[FontId]) -> Vec<char> {
        let mut out = Vec::new();
        for ch in text.chars() {
            if ch.is_whitespace() || ch.is_control() || ch == '\u{200D}' || ch == '\u{FE0F}' {
                continue;
            }
            if !chain.iter().any(|&f| self.has_glyph(f, ch)) && !out.contains(&ch) {
                out.push(ch);
            }
        }
        out
    }

    /// フォントが持つ太さの幅（可変の軸 `wght` の最小・既定・最大）。軸の無い固定のフォントは無し（画面が「フォントが
    /// 持つ太さから選ぶ」ため。第4章 3.2 の表の「太さ」。段1設計 決め21）。
    pub fn weight_range(&self, id: FontId) -> Option<(u16, u16, u16)> {
        let f = self.font_ref(id);
        let axes = f.axes();
        let w = axes.iter().find(|a| a.tag() == skrifa::Tag::new(b"wght"))?;
        let r = |v: f32| v.round().clamp(1.0, 1000.0) as u16;
        Some((r(w.min_value()), r(w.default_value()), r(w.max_value())))
    }

    /// 可変軸の位置（太さ）。無ければ空。
    pub fn location(&self, id: FontId, weight: Option<u16>) -> Vec<read_fonts::types::F2Dot14> {
        let f = self.font_ref(id);
        let axes = f.axes();
        if axes.is_empty() {
            return Vec::new();
        }
        let w = weight.unwrap_or(400) as f32;
        axes.location([("wght", w)]).coords().to_vec()
    }
}
