// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-140：テンプレートの管理・版・受け渡し（第4章 8、15.1。段1設計 5〜7・17）。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::text::Lang;
use core_image::header::validate_image;
use core_image::Format;
use core_render::snapshot::{Block, Layer, LayerKind, TextLayer};
use core_render::style::{Anchor, FontRefSpec, Placement, TextStyle};
use core_store::archive::{zip_read, zip_write, Entry, ZipLimits};
use core_store::schema::Schema;
use serde_json::Value;
use uuid::Uuid;

use crate::limits;
use crate::model::*;
use crate::{inp, now, rfc3339, sto};

#[derive(Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub enum ImportTplResult {
    Imported(Template),
    /// 同じ id で版が同じか古い。
    AlreadyHave,
    /// 同じ id で版が新しい。
    NewVersion(Template),
    /// 同じ id・同じ版で中身が違う →「（取り込み）」。
    ImportedAsCopy(Template),
    Rejected(Event),
}

pub struct Templates {
    data_dir: PathBuf,
    schema: Arc<Schema>,
}

/// 取り込みの確かめの一時の置き場（`templates/.import-<UUID>`。テンプレートの一覧は名前を UUID として読むので
/// 入らない）。抜ける時に必ず消す（段1設計 決め24）。
struct TempDir(PathBuf);

impl TempDir {
    fn new(parent: &Path) -> Result<TempDir, Event> {
        let p = parent.join(format!(".import-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&p).map_err(|_| sto(6))?;
        Ok(TempDir(p))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// 同梱のフォントの名前（core-render の `BUNDLED` と同じ家族名）。
pub(crate) const FONT_CAVEAT: &str = "Caveat";
pub(crate) const FONT_KLEE: &str = "Klee One";
pub(crate) const FONT_WENKAI: &str = "LXGW WenKai Lite";
pub(crate) const FONT_EMOJI: &str = "Noto Color Emoji";

/// 既定の並び（第4章 6.2）。
pub(crate) fn default_fonts(lang: Lang) -> Vec<FontRefSpec> {
    let names: &[&str] = match lang {
        Lang::ZhHans => &[FONT_WENKAI, FONT_KLEE, FONT_CAVEAT, FONT_EMOJI],
        _ => &[FONT_CAVEAT, FONT_KLEE, FONT_WENKAI, FONT_EMOJI],
    };
    names
        .iter()
        .map(|n| FontRefSpec {
            name: n.to_string(),
            sha256: None,
        })
        .collect()
}

fn text_layer(id: &str, name: &str, content: &str, lang: Lang) -> Layer {
    Layer {
        id: id.to_string(),
        name: name.to_string(),
        visible: true,
        locked: false,
        opacity: 1.0,
        offset: (0.0, 0.0),
        rotation: 0.0,
        kind: LayerKind::Text {
            text: TextLayer {
                content: content.to_string(),
                style: TextStyle {
                    fonts: default_fonts(lang),
                    ..TextStyle::default()
                },
                date_format: Default::default(),
                account_url: None,
            },
        },
    }
}

fn block(id: &str, name: &str, anchor: Anchor, layers: Vec<Layer>) -> Block {
    Block {
        id: id.to_string(),
        name: name.to_string(),
        anchor,
        inset: (limits::DEFAULT_INSET, limits::DEFAULT_INSET),
        rotation: 0.0,
        auto_place: true,
        placement: Placement::Single,
        tile: None,
        layers,
        scale: 1.0,
    }
}

/// 既定のテンプレートの id は固定（URL の名前空間の v5）。控えから戻した時に同じ既定が id で merge され、重複しないため（第4章 8.2）。
fn default_template_id(key: &str) -> Uuid {
    Uuid::new_v5(
        &Uuid::NAMESPACE_URL,
        format!("https://c2pa4cosplayer.nrsd.jp/template/{key}").as_bytes(),
    )
}

/// 既定のテンプレートの日時も固定（同じ言語の端末どうしで JSON が同じになり、控えから戻した時に merge で同一と判る）。
const DEFAULT_TEMPLATE_AT: &str = "2026-10-12T00:00:00Z";

fn new_template(key: &str, name: &str, blocks: Vec<Block>) -> Template {
    let t = DEFAULT_TEMPLATE_AT.to_string();
    Template {
        schema: SCHEMA_TEMPLATE.to_string(),
        id: default_template_id(key),
        name: name.to_string(),
        version: 1,
        created_at: t.clone(),
        updated_at: t,
        delivery_too: false,
        blocks,
        assets: Vec::new(),
    }
}

impl Templates {
    pub fn new(data_dir: &Path, schema: Arc<Schema>) -> Templates {
        Templates {
            data_dir: data_dir.to_path_buf(),
            schema,
        }
    }

    pub fn dir_of(&self, id: &Uuid) -> PathBuf {
        self.data_dir.join("templates").join(id.to_string())
    }
    pub fn assets_dir(&self) -> PathBuf {
        self.data_dir.join("assets")
    }

    /// B-024 の読み口（段1設計 決め19）。無い・読めない（読み口が `.bad` に退ける）は STO-014。
    fn read_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &Path,
        schema: &str,
    ) -> Result<T, Event> {
        let name = schema.split('/').next().unwrap_or(schema);
        let r = self
            .schema
            .read_record(path, name)
            .map_err(|_| sto(14))?
            .ok_or_else(|| sto(14))?;
        serde_json::from_value(r.value).map_err(|_| sto(14))
    }

    /// B-024 の書き口（形の確かめ、読み取り専用、新しい版、書き切り。段1設計 決め19）。
    pub(crate) fn write_json<T: serde::Serialize>(
        &self,
        path: &Path,
        schema: &str,
        value: &T,
    ) -> Result<(), Event> {
        let v = serde_json::to_value(value).map_err(|_| sto(2))?;
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        self.schema.write_record(path, schema, &v)
    }

    pub fn load(&self, id: &Uuid) -> Result<Template, Event> {
        self.read_json(&self.dir_of(id).join("template.json"), SCHEMA_TEMPLATE)
    }

    pub fn local(&self, id: &Uuid) -> TemplateLocal {
        self.read_json(&self.dir_of(id).join("local.json"), SCHEMA_TEMPLATE_LOCAL)
            .unwrap_or_default()
    }

    fn save_local(&self, id: &Uuid, local: &TemplateLocal) -> Result<(), Event> {
        self.write_json(
            &self.dir_of(id).join("local.json"),
            SCHEMA_TEMPLATE_LOCAL,
            local,
        )
    }

    /// 並べ替えた順があればその順、無ければ最近使った順（段1設計 6）。
    pub fn list(&self) -> Vec<Template> {
        let Ok(rd) = std::fs::read_dir(self.data_dir.join("templates")) else {
            return Vec::new();
        };
        let mut items: Vec<(Option<u32>, String, Template)> = rd
            .flatten()
            .filter_map(|e| {
                let id = Uuid::parse_str(e.file_name().to_str()?).ok()?;
                let t = self.load(&id).ok()?;
                let l = self.local(&id);
                Some((l.order, l.last_used_at.unwrap_or_default(), t))
            })
            .collect();
        if items.iter().all(|(o, _, _)| o.is_some()) && !items.is_empty() {
            items.sort_by_key(|(o, _, _)| o.unwrap_or(u32::MAX));
        } else {
            items.sort_by(|a, b| {
                b.1.cmp(&a.1)
                    .then_with(|| b.2.updated_at.cmp(&a.2.updated_at))
            });
        }
        items.into_iter().map(|(_, _, t)| t).collect()
    }

    /// 初回：テンプレートが1つも無ければ第4章 8.4 の3つを置く（第10章 10「初回は『名前だけ』」）。置いた数を返す。L4 の流れ2で露見した穴（2026-10-12）。
    pub fn ensure_defaults(&self, lang: Lang) -> Result<usize, Event> {
        if !self.list().is_empty() {
            return Ok(0);
        }
        let all = Self::bundled_templates(lang);
        let n = all.len();
        for (i, t) in all.into_iter().enumerate() {
            let t = self.store_new(t)?;
            let mut l = self.local(&t.id);
            l.order = Some(i as u32);
            self.save_local(&t.id, &l)?;
        }
        Ok(n)
    }

    /// 「名前だけ」の既定から（第4章 8.4）。
    pub fn create(&self, lang: Lang) -> Result<Template, Event> {
        let mut t = Self::bundled_templates(lang).remove(0);
        t.id = Uuid::now_v7();
        t.created_at = rfc3339(now());
        t.updated_at = t.created_at.clone();
        self.store_new(t)
    }

    fn store_new(&self, t: Template) -> Result<Template, Event> {
        self.write_json(
            &self.dir_of(&t.id).join("template.json"),
            SCHEMA_TEMPLATE,
            &t,
        )?;
        self.touch(&t.id)?;
        Ok(t)
    }

    fn touch(&self, id: &Uuid) -> Result<(), Event> {
        let mut l = self.local(id);
        l.last_used_at = Some(rfc3339(now()));
        self.save_local(id, &l)
    }

    /// 第4章 8.4 の3つ。
    pub fn bundled_templates(lang: Lang) -> Vec<Template> {
        let notice = "無断転載禁止 / Do not repost / 禁止转载";
        vec![
            new_template(
                "name_only",
                "名前だけ",
                vec![block(
                    "credit",
                    "クレジット",
                    Anchor::BottomRight,
                    vec![text_layer("handle", "{handle}", "{handle}", lang)],
                )],
            ),
            new_template(
                "shoot_and_cosplayer",
                "撮影とコスプレイヤー",
                vec![block(
                    "credit",
                    "クレジット",
                    Anchor::BottomRight,
                    vec![text_layer(
                        "handle",
                        "{handle}",
                        "{handle}\n{coholder_role}：{coholder}",
                        lang,
                    )],
                )],
            ),
            new_template(
                "name_and_notice",
                "名前と無断転載禁止",
                vec![
                    block(
                        "credit",
                        "クレジット",
                        Anchor::BottomRight,
                        vec![text_layer("handle", "{handle}", "{handle}", lang)],
                    ),
                    block(
                        "notice",
                        "注意書き",
                        Anchor::TopLeft,
                        vec![text_layer("notice", "注意書き", notice, lang)],
                    ),
                ],
            ),
        ]
    }

    pub fn duplicate(&self, id: &Uuid) -> Result<Template, Event> {
        let mut t = self.load(id)?;
        t.id = Uuid::now_v7();
        t.name = format!("{}（写し）", t.name);
        t.version = 1;
        t.created_at = rfc3339(now());
        t.updated_at = t.created_at.clone();
        self.store_new(t)
    }

    pub fn rename(&self, id: &Uuid, name: &str) -> Result<(), Event> {
        let mut t = self.load(id)?;
        t.name = name.to_string();
        self.save(&mut t)
    }

    /// 消しても作業は自分の写しを持つ（DD-4-10）。
    pub fn delete(&self, id: &Uuid) -> Result<(), Event> {
        std::fs::remove_dir_all(self.dir_of(id)).map_err(|_| sto(6))
    }

    pub fn reorder(&self, ids: &[Uuid]) -> Result<(), Event> {
        for (i, id) in ids.iter().enumerate() {
            let mut l = self.local(id);
            l.order = Some(i as u32);
            self.save_local(id, &l)?;
        }
        Ok(())
    }

    /// 保存のたびに版を1つ上げる（第4章 8.2）。下書きは消す。
    pub fn save(&self, t: &mut Template) -> Result<(), Event> {
        t.version += 1;
        t.updated_at = rfc3339(now());
        self.write_json(
            &self.dir_of(&t.id).join("template.json"),
            SCHEMA_TEMPLATE,
            t,
        )?;
        let _ = std::fs::remove_file(self.dir_of(&t.id).join("draft.json"));
        self.touch(&t.id)
    }

    /// 確定前の下書き（版は上げない）。
    pub fn draft_autosave(&self, t: &Template) -> Result<(), Event> {
        self.write_json(&self.dir_of(&t.id).join("draft.json"), SCHEMA_TEMPLATE, t)
    }

    pub fn draft(&self, id: &Uuid) -> Option<Template> {
        self.read_json(&self.dir_of(id).join("draft.json"), SCHEMA_TEMPLATE)
            .ok()
    }

    /// 確定していない下書きのあるテンプレート（第4章 11.5）。
    pub fn drafts(&self) -> Vec<Template> {
        self.list()
            .into_iter()
            .filter_map(|t| self.draft(&t.id))
            .collect()
    }

    pub fn set_sample_photo(&self, id: &Uuid, kind: &str, path: &Path) -> Result<(), Event> {
        let mut l = self.local(id);
        l.sample_photos
            .insert(kind.to_string(), path.to_string_lossy().to_string());
        self.save_local(id, &l)
    }

    /// 作業の写しを元のテンプレートの新しい版として確定する（第4章 13.1）。
    pub fn save_from_session(&self, session: &Session) -> Result<Template, Event> {
        let mut t = session.template.template.clone();
        t.id = session.template.source_id;
        let current = self.load(&t.id).map(|c| c.version).unwrap_or(0);
        t.version = current.max(session.template.source_version);
        self.save(&mut t)?;
        Ok(t)
    }

    /// 画像の層の素材を取り込む（第4章 5）。`assets/<SHA-256>` に写す。
    pub fn add_asset(&self, path: &Path) -> Result<String, Event> {
        validate_image(
            path,
            &[Format::Png, Format::Jpeg],
            limits::IMAGE_MAX_BYTES,
            limits::IMAGE_MAX_SIDE,
        )?;
        let bytes = std::fs::read(path).map_err(|_| sto(6))?;
        let hex = core_common::hash::hex(&core_common::hash::sha256(&bytes));
        let dest = self.assets_dir().join(&hex);
        if !dest.exists() {
            std::fs::create_dir_all(self.assets_dir()).map_err(|_| sto(6))?;
            core_common::atomic::replace_file(&dest, &bytes).map_err(|_| sto(6))?;
        }
        Ok(hex)
    }

    pub(crate) fn asset_path(&self, sha256_hex: &str) -> PathBuf {
        self.assets_dir().join(sha256_hex)
    }

    /// どのテンプレート・作業からも参照されない素材（第1章 8.4）。`session_refs` は作業が参照する素材。
    pub fn assets_gc_candidates(&self, session_refs: &[String]) -> Vec<String> {
        let mut used: Vec<String> = self
            .list()
            .iter()
            .flat_map(|t| t.referenced_assets())
            .collect();
        for t in self.drafts() {
            used.extend(t.referenced_assets());
        }
        used.extend(session_refs.iter().cloned());
        used.sort();
        used.dedup();
        let Ok(rd) = std::fs::read_dir(self.assets_dir()) else {
            return Vec::new();
        };
        rd.flatten()
            .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
            .filter(|n| n.len() == 64 && !used.contains(n))
            .collect()
    }

    /// `.nrsdtpl`（第4章 8.3）。画像の層の素材と、`include_fonts` の時だけ持ち込みのフォントを入れる（既定は
    /// 入れない。再配布の許諾の旨を示すのは画面。段1設計 決め24）。
    pub fn export_tpl(
        &self,
        id: &Uuid,
        out_dir: &Path,
        include_fonts: bool,
    ) -> Result<PathBuf, Event> {
        let t = self.load(id)?;
        let mut entries = vec![Entry {
            path: "template.json".into(),
            bytes: serde_json::to_vec_pretty(&t).expect("json"),
        }];
        let is_font = |sha: &str| {
            t.assets
                .iter()
                .any(|a| a.sha256 == sha && matches!(a.kind, AssetKind::Font))
        };
        for sha in t.referenced_assets() {
            if !include_fonts && is_font(&sha) {
                continue;
            }
            if let Ok(b) = std::fs::read(self.asset_path(&sha)) {
                entries.push(Entry {
                    path: format!("assets/{sha}"),
                    bytes: b,
                });
            }
        }
        let safe = core_common::ids::misc::sanitize_filename(&t.name);
        let short = &t.id.to_string()[..8];
        let dest = out_dir.join(format!("{safe}-{short}.nrsdtpl"));
        zip_write(
            &dest,
            &entries,
            ZipLimits {
                max_entries: limits::TPL_MAX_ENTRIES,
                max_total_bytes: limits::TPL_MAX_BYTES,
            },
        )
    }

    pub fn import_tpl(&self, path: &Path) -> ImportTplResult {
        match self.import_inner(path) {
            Ok(r) => r,
            Err(e) => ImportTplResult::Rejected(e),
        }
    }

    fn import_inner(&self, path: &Path) -> Result<ImportTplResult, Event> {
        let entries = zip_read(
            path,
            ZipLimits {
                max_entries: limits::TPL_MAX_ENTRIES,
                max_total_bytes: limits::TPL_MAX_BYTES,
            },
        )?;
        let mut template: Option<Value> = None;
        let mut assets: Vec<(String, Vec<u8>)> = Vec::new();
        for e in entries {
            if e.path == "template.json" {
                template = Some(serde_json::from_slice(&e.bytes).map_err(|_| inp(16))?);
            } else if let Some(sha) = e.path.strip_prefix("assets/") {
                if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err(inp(16));
                }
                if core_common::hash::hex(&core_common::hash::sha256(&e.bytes)) != sha {
                    return Err(inp(16));
                }
                assets.push((sha.to_string(), e.bytes));
            } else {
                return Err(inp(16));
            }
        }
        let v = template.ok_or_else(|| inp(16))?;
        self.schema
            .validate(SCHEMA_TEMPLATE, &v)
            .map_err(|_| inp(16))?;
        let mut t: Template = serde_json::from_value(v).map_err(|_| inp(16))?;
        if t.blocks.len() > limits::MAX_BLOCKS
            || t.blocks.iter().map(|b| b.layers.len()).sum::<usize>() > limits::MAX_LAYERS
        {
            return Err(inp(15));
        }
        // 画像の層の素材は包みか手元に要る（第4章 8.3。段1設計 決め24）。
        let in_package = |sha: &str| assets.iter().any(|(s, _)| s == sha);
        for b in &t.blocks {
            for l in &b.layers {
                if let LayerKind::Image { image } = &l.kind {
                    if !in_package(&image.asset) && !self.asset_path(&image.asset).is_file() {
                        return Err(inp(16));
                    }
                }
            }
        }
        // 素材の確かめ：種類はテンプレートの `assets`（15.1）。画像は第4章 5、フォントは 6.4（INP-012）。
        // 一時の置き場は抜ける時に必ず消す（決め24）。
        let tmp = TempDir::new(&self.data_dir.join("templates"))?;
        let image_refs: Vec<String> = t
            .blocks
            .iter()
            .flat_map(|b| b.layers.iter())
            .filter_map(|l| match &l.kind {
                LayerKind::Image { image } => Some(image.asset.clone()),
                _ => None,
            })
            .collect();
        for (sha, bytes) in &assets {
            // 種類は `assets` の欄、無ければ画像の層が指す物は画像。どちらにも無い素材は入れない
            let kind = t
                .assets
                .iter()
                .find(|a| &a.sha256 == sha)
                .map(|a| a.kind.clone())
                .or_else(|| image_refs.contains(sha).then_some(AssetKind::Image))
                .ok_or_else(|| inp(16))?;
            let p = tmp.0.join(sha);
            std::fs::write(&p, bytes).map_err(|_| sto(6))?;
            match kind {
                AssetKind::Image => validate_image(
                    &p,
                    &[Format::Png, Format::Jpeg],
                    limits::IMAGE_MAX_BYTES,
                    limits::IMAGE_MAX_SIDE,
                )
                .map(|_| ())?,
                AssetKind::Font => core_render::Fonts::new().load(&p).map(|_| ())?,
            }
        }
        drop(tmp);
        for (sha, bytes) in &assets {
            let dest = self.asset_path(sha);
            if !dest.exists() {
                std::fs::create_dir_all(self.assets_dir()).map_err(|_| sto(6))?;
                core_common::atomic::replace_file(&dest, bytes).map_err(|_| sto(6))?;
            }
        }
        // 同じ id の扱い（第4章 8.3）。
        if let Ok(have) = self.load(&t.id) {
            if t.version < have.version {
                return Ok(ImportTplResult::AlreadyHave);
            }
            if t.version == have.version {
                let same = serde_json::to_value(&t).ok() == serde_json::to_value(&have).ok();
                if same {
                    return Ok(ImportTplResult::AlreadyHave);
                }
                t.id = Uuid::now_v7();
                t.name = format!("{}（取り込み）", t.name);
                t.version = 1;
                let t = self.store_new(t)?;
                return Ok(ImportTplResult::ImportedAsCopy(t));
            }
            self.write_json(
                &self.dir_of(&t.id).join("template.json"),
                SCHEMA_TEMPLATE,
                &t,
            )?;
            self.touch(&t.id)?;
            return Ok(ImportTplResult::NewVersion(t));
        }
        let t = self.store_new(t)?;
        Ok(ImportTplResult::Imported(t))
    }
}
