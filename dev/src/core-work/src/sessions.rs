// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-141・B-148・B-150：作業（第4章 11、12.1、15.2。段1設計 5・7・15）。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_image::header::probe;
use core_ref::RefBundle;
use core_store::schema::Schema;
use core_store::session_lock::SessionLock;
use serde_json::Value;
use uuid::Uuid;

use crate::limits;
use crate::model::*;
use crate::presets::{ExportPreset, PresetId};
use crate::{now, rfc3339, sto};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub seq: u32,
    pub path: PathBuf,
}

/// `precheck` の知らせ（第4章 12.2、14.5、16）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    NeedsFix(Vec<u32>),
    Unreadable(Vec<u32>),
    Reposition(Vec<u32>),
    /// Instagram の縦横比の外（写真の番号）。
    AspectOutOfRange(PresetId, Vec<u32>),
    /// 空きが足りない（見積もり、空き）。
    NotEnoughSpace {
        needed: u64,
        free: u64,
    },
    /// 原本と同じフォルダー。
    SameFolderAsOriginal,
}

pub struct Sessions {
    data_dir: PathBuf,
    schema: Arc<Schema>,
}

/// 写真1枚の記憶の見積もり（第4章 14.4）：w×h×bytes×3。
pub fn memory_estimate(width: u32, height: u32, bytes_per_px: u32) -> u64 {
    width as u64 * height as u64 * bytes_per_px as u64 * 3
}

/// 出力1枚の大きさの見積もり（第4章 14.5）。受け渡し用は原本の大きさ、SNS 用は出力の画素×3×0.3。
pub fn output_estimate(photo: &Photo, preset: &ExportPreset) -> u64 {
    match preset.target_size(photo.width, photo.height) {
        None => photo.bytes,
        Some(s) => (s.width as u64 * s.height as u64 * 3) * 3 / 10,
    }
}

impl Sessions {
    pub fn new(data_dir: &Path, schema: Arc<Schema>) -> Sessions {
        Sessions {
            data_dir: data_dir.to_path_buf(),
            schema,
        }
    }

    pub fn dir_of(&self, id: &Uuid) -> PathBuf {
        self.data_dir.join("sessions").join(id.to_string())
    }

    fn write_json<T: serde::Serialize>(
        &self,
        path: &Path,
        schema: &str,
        value: &T,
    ) -> Result<(), Event> {
        let v = serde_json::to_value(value).map_err(|_| sto(2))?;
        self.schema.validate(schema, &v)?;
        let bytes = serde_json::to_vec_pretty(&v).expect("json");
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        core_store::atomic::atomic_write(path, &bytes).map_err(|_| sto(6))
    }

    fn read_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &Path,
        schema: &str,
    ) -> Result<T, Event> {
        let text = std::fs::read_to_string(path).map_err(|_| sto(14))?;
        let v: Value = serde_json::from_str(&text).map_err(|_| sto(14))?;
        self.schema.validate(schema, &v).map_err(|_| sto(14))?;
        serde_json::from_value(v).map_err(|_| sto(14))
    }

    /// 写真を読み、作業を作る（第4章 11.2、12.1）。読めない写真は `Unreadable` で入れる。
    pub fn create(
        &self,
        name: &str,
        photos: &[PathBuf],
        template: &Template,
        presets: Vec<ExportPreset>,
        id_in_filename: bool,
        ctx: InsertContext,
    ) -> Result<Session, Event> {
        let t = rfc3339(now());
        let mut s = Session {
            schema: SCHEMA_SESSION.to_string(),
            id: Uuid::now_v7(),
            name: name.to_string(),
            created_at: t.clone(),
            updated_at: t,
            stage: Stage::Photos,
            save_seq: 0,
            template: TemplateCopy {
                source_id: template.id,
                source_version: template.version,
                template: template.clone(),
            },
            export_presets: presets,
            id_in_filename,
            rights: None,
            coholder: ctx.coholder.clone(),
            grant: ctx.grant_id,
            reference: RefPin::default(),
            inserts: ctx,
            photo_count: photos.len() as u32,
            photos: Vec::new(),
        };
        for (i, p) in photos.iter().enumerate() {
            s.photos.push(Self::probe_photo(i as u32, p));
        }
        std::fs::create_dir_all(self.dir_of(&s.id).join("photos")).map_err(|_| sto(6))?;
        self.save(&mut s)?;
        Ok(s)
    }

    pub fn probe_photo(index: u32, p: &Path) -> Photo {
        let meta = std::fs::metadata(p).ok();
        let bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        let mtime = meta
            .and_then(|m| m.modified().ok())
            .map(|t| rfc3339(time::OffsetDateTime::from(t)))
            .unwrap_or_default();
        let sha = core_hash::sha256::sha256_file(p)
            .map(|h| core_hash::sha256::hex(&h))
            .unwrap_or_default();
        let (w, h, status, taken_at) = match probe(p) {
            Ok(hd) if hd.kind == core_image::InputKind::Decodable => (
                hd.width,
                hd.height,
                PhotoStatus::Auto,
                // EXIF の `YYYY:MM:DD HH:MM:SS` → `YYYY-MM-DD`（第4章 3.1 の `{shot_date}`）。
                hd.taken_at
                    .as_deref()
                    .filter(|t| t.len() >= 10)
                    .map(|t| t[..10].replace(':', "-")),
            ),
            _ => (0, 0, PhotoStatus::Unreadable, None),
        };
        Photo {
            schema: SCHEMA_SESSION_PHOTO.to_string(),
            index,
            path: p.to_string_lossy().to_string(),
            sha256: sha,
            bytes,
            mtime,
            width: w,
            height: h,
            taken_at,
            status,
            overrides: Overrides::default(),
            exports: Vec::new(),
        }
    }

    /// 開く（写真のファイルは全部読む。索引だけが要る時は `snapshot`）。壊れていれば STO-014（控えの版で開く）。
    pub fn open(&self, id: &Uuid) -> Result<Session, Event> {
        let dir = self.dir_of(id);
        let mut s: Session = match self.read_json(&dir.join("work.json"), SCHEMA_SESSION) {
            Ok(s) => s,
            Err(e) => {
                // 控えの版（新しい順）。
                let mut opened = None;
                for v in self.versions(id).into_iter().rev() {
                    if let Ok(s) = self.read_json::<Session>(&v.path, SCHEMA_SESSION) {
                        tracing::warn!(
                            error_number = "STO-014",
                            seq = v.seq,
                            "work.json broken; opened a kept version"
                        );
                        opened = Some(s);
                        break;
                    }
                }
                opened.ok_or(e)?
            }
        };
        s.photos = self.read_photos(id, s.photo_count);
        Ok(s)
    }

    fn read_photos(&self, id: &Uuid, count: u32) -> Vec<Photo> {
        let dir = self.dir_of(id).join("photos");
        let mut v = Vec::new();
        for i in 0..count {
            if let Ok(p) =
                self.read_json::<Photo>(&dir.join(format!("{i}.json")), SCHEMA_SESSION_PHOTO)
            {
                v.push(p);
            }
        }
        v
    }

    pub fn snapshot(&self, id: &Uuid) -> SessionSnapshot {
        self.read_json(
            &self.dir_of(id).join("snapshot.json"),
            SCHEMA_SESSION_SNAPSHOT,
        )
        .unwrap_or_else(|_| {
            let s = self.open(id).ok();
            let snap = SessionSnapshot {
                schema: SCHEMA_SESSION_SNAPSHOT.to_string(),
                photos: s
                    .map(|s| s.photos.iter().map(SnapshotRow::of).collect())
                    .unwrap_or_default(),
            };
            let _ = self.write_json(
                &self.dir_of(id).join("snapshot.json"),
                SCHEMA_SESSION_SNAPSHOT,
                &snap,
            );
            snap
        })
    }

    /// 保存：連番を上げ、直前の `work.json` を `versions/` に残す（第4章 11.4）。
    pub fn save(&self, s: &mut Session) -> Result<(), Event> {
        let dir = self.dir_of(&s.id);
        let work = dir.join("work.json");
        if work.exists() {
            let vdir = dir.join("versions");
            std::fs::create_dir_all(&vdir).map_err(|_| sto(6))?;
            std::fs::copy(&work, vdir.join(format!("{}.json", s.save_seq))).map_err(|_| sto(6))?;
            let mut vs = self.versions(&s.id);
            while vs.len() > limits::SESSION_VERSIONS {
                let old = vs.remove(0);
                let _ = std::fs::remove_file(old.path);
            }
        }
        s.save_seq += 1;
        s.updated_at = rfc3339(now());
        s.photo_count = s.photos.len() as u32;
        self.write_json(&work, SCHEMA_SESSION, s)?;
        for p in &s.photos {
            self.write_json(
                &dir.join("photos").join(format!("{}.json", p.index)),
                SCHEMA_SESSION_PHOTO,
                p,
            )?;
        }
        self.write_snapshot(s)
    }

    fn write_snapshot(&self, s: &Session) -> Result<(), Event> {
        let snap = SessionSnapshot {
            schema: SCHEMA_SESSION_SNAPSHOT.to_string(),
            photos: s.photos.iter().map(SnapshotRow::of).collect(),
        };
        self.write_json(
            &self.dir_of(&s.id).join("snapshot.json"),
            SCHEMA_SESSION_SNAPSHOT,
            &snap,
        )
    }

    /// 自動の保存：ヘッダと変わった写真だけ（連番は上げない。第4章 11.3）。
    pub fn autosave(&self, s: &mut Session, changed_photos: &[u32]) -> Result<(), Event> {
        let dir = self.dir_of(&s.id);
        s.updated_at = rfc3339(now());
        s.photo_count = s.photos.len() as u32;
        self.write_json(&dir.join("work.json"), SCHEMA_SESSION, s)?;
        for p in s
            .photos
            .iter()
            .filter(|p| changed_photos.contains(&p.index))
        {
            self.write_json(
                &dir.join("photos").join(format!("{}.json", p.index)),
                SCHEMA_SESSION_PHOTO,
                p,
            )?;
        }
        self.write_snapshot(s)
    }

    pub fn versions(&self, id: &Uuid) -> Vec<Version> {
        let Ok(rd) = std::fs::read_dir(self.dir_of(id).join("versions")) else {
            return Vec::new();
        };
        let mut v: Vec<Version> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let seq = name.strip_suffix(".json")?.parse().ok()?;
                Some(Version {
                    seq,
                    path: e.path(),
                })
            })
            .collect();
        v.sort_by_key(|v| v.seq);
        v
    }

    /// 最近の順の作業（ホームの「途中の作業」、異常終了の後の「続きから開く」）。
    pub fn recover(&self) -> Vec<Session> {
        let Ok(rd) = std::fs::read_dir(self.data_dir.join("sessions")) else {
            return Vec::new();
        };
        let mut v: Vec<Session> = rd
            .flatten()
            .filter_map(|e| Uuid::parse_str(e.file_name().to_str()?).ok())
            .filter_map(|id| self.open(&id).ok())
            .collect();
        v.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        v
    }

    pub fn status(&self, id: &Uuid) -> Option<Stage> {
        self.read_json::<Session>(&self.dir_of(id).join("work.json"), SCHEMA_SESSION)
            .ok()
            .map(|s| s.stage)
    }

    /// 使用中の印（第4章 11.7）。取れなければ STO-009（読むだけで開く）。
    pub fn lock(&self, id: &Uuid) -> Result<SessionLock, Event> {
        SessionLock::acquire(&self.dir_of(id))
    }

    /// 元のテンプレートの新しい版を取り込む（第4章 8.2。手直しは残し、状態は `Auto` に戻す）。
    pub fn adopt_template_version(&self, s: &mut Session, t: &Template) {
        s.template = TemplateCopy {
            source_id: t.id,
            source_version: t.version,
            template: t.clone(),
        };
        for p in &mut s.photos {
            if p.status != PhotoStatus::Unreadable {
                p.status = PhotoStatus::Auto;
            }
        }
    }

    /// 写真の差し替え（第4章 11.6）。フォルダーなら中を SHA-256 で探す。合わなければ STO-015。
    pub fn relink_photo(
        &self,
        s: &mut Session,
        index: u32,
        path_or_folder: &Path,
    ) -> Result<(), Event> {
        let p = s
            .photos
            .iter_mut()
            .find(|p| p.index == index)
            .ok_or_else(|| sto(15))?;
        let candidate = if path_or_folder.is_dir() {
            find_by_hash(path_or_folder, &p.sha256).ok_or_else(|| sto(15))?
        } else {
            path_or_folder.to_path_buf()
        };
        let probed = Self::probe_photo(index, &candidate);
        if probed.status == PhotoStatus::Unreadable {
            return Err(sto(15));
        }
        if probed.sha256 != p.sha256 {
            // 中身が変わった（現像し直し）：縦横が同じなら手直しを保つ。違えば「位置を見直す」。
            if probed.width == p.width && probed.height == p.height {
                p.sha256 = probed.sha256;
            } else {
                p.sha256 = probed.sha256;
                p.width = probed.width;
                p.height = probed.height;
                p.status = PhotoStatus::Reposition;
            }
        } else if p.status == PhotoStatus::Unreadable {
            p.status = PhotoStatus::Auto;
        }
        p.path = probed.path;
        p.bytes = probed.bytes;
        p.mtime = probed.mtime;
        Ok(())
    }

    pub fn remove_photo(&self, s: &mut Session, index: u32) {
        s.photos.retain(|p| p.index != index);
        let _ = std::fs::remove_file(
            self.dir_of(&s.id)
                .join("photos")
                .join(format!("{index}.json")),
        );
        s.photo_count = s.photos.len() as u32;
    }

    pub fn set_insert_context(&self, s: &mut Session, ctx: InsertContext) {
        s.coholder = ctx.coholder.clone();
        s.grant = ctx.grant_id;
        s.inserts = ctx;
    }

    /// 参照情報の版と文言のファイルを固定する（第4章 11.2、第5章 4）。`reference/texts/` に写す。
    pub fn pin_reference(&self, s: &mut Session, bundle: &RefBundle) -> Result<(), Event> {
        let dir = self.dir_of(&s.id).join("reference");
        let mut files = Vec::new();
        for f in &bundle.index.files {
            if !f.path.starts_with("texts/") {
                continue;
            }
            let Some(b) = bundle.read(&f.path) else {
                continue;
            };
            let dest = dir.join(&f.path);
            if let Some(p) = dest.parent() {
                std::fs::create_dir_all(p).map_err(|_| sto(6))?;
            }
            core_store::atomic::atomic_write(&dest, &b).map_err(|_| sto(6))?;
            files.push((
                f.path.clone(),
                core_hash::sha256::hex(&core_hash::sha256::sha256_bytes(&b)),
            ));
        }
        s.reference = RefPin {
            version: bundle.version(),
            files,
        };
        Ok(())
    }

    /// 書き出しの前の確かめ（第4章 12.2、14.5、16）。`free` は書き出し先の空き。
    pub fn precheck(
        &self,
        s: &Session,
        output_dir: Option<&Path>,
        free: Option<u64>,
    ) -> Vec<Issue> {
        let mut out = Vec::new();
        let by = |st: PhotoStatus| -> Vec<u32> {
            s.photos
                .iter()
                .filter(|p| p.status == st)
                .map(|p| p.index)
                .collect()
        };
        let v = by(PhotoStatus::NeedsFix);
        if !v.is_empty() {
            out.push(Issue::NeedsFix(v));
        }
        let v = by(PhotoStatus::Unreadable);
        if !v.is_empty() {
            out.push(Issue::Unreadable(v));
        }
        let v = by(PhotoStatus::Reposition);
        if !v.is_empty() {
            out.push(Issue::Reposition(v));
        }
        for preset in &s.export_presets {
            if preset.aspect_range.is_some() {
                let v: Vec<u32> = s
                    .photos
                    .iter()
                    .filter(|p| {
                        p.status != PhotoStatus::Unreadable && !preset.aspect_ok(p.width, p.height)
                    })
                    .map(|p| p.index)
                    .collect();
                if !v.is_empty() {
                    out.push(Issue::AspectOutOfRange(preset.id.clone(), v));
                }
            }
        }
        if let Some(free) = free {
            let needed: u64 = s
                .export_presets
                .iter()
                .flat_map(|pr| {
                    s.photos
                        .iter()
                        .filter(|p| !p.exported(&pr.id))
                        .map(move |p| output_estimate(p, pr))
                })
                .sum();
            if needed > free {
                out.push(Issue::NotEnoughSpace { needed, free });
            }
        }
        if let Some(dir) = output_dir {
            let same = s.photos.iter().any(|p| {
                Path::new(&p.path)
                    .parent()
                    .map(|pp| same_dir(pp, dir))
                    .unwrap_or(false)
            });
            if same {
                out.push(Issue::SameFolderAsOriginal);
            }
        }
        out
    }

    /// 作業が参照する素材（画像の層と、その写真だけの層）。
    pub fn referenced_assets(&self) -> Vec<String> {
        let mut v = Vec::new();
        for s in self.recover() {
            v.extend(s.template.template.referenced_assets());
            for p in &s.photos {
                for e in &p.overrides.extra_layers {
                    if let core_render::snapshot::LayerKind::Image { image: i } = &e.layer.kind {
                        v.push(i.asset.clone());
                    }
                }
            }
        }
        v.sort();
        v.dedup();
        v
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    }
}

fn find_by_hash(dir: &Path, sha256_hex: &str) -> Option<PathBuf> {
    let rd = std::fs::read_dir(dir).ok()?;
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(f) = find_by_hash(&p, sha256_hex) {
                return Some(f);
            }
        } else if let Ok(h) = core_hash::sha256::sha256_file(&p) {
            if core_hash::sha256::hex(&h) == sha256_hex {
                return Some(p);
            }
        }
    }
    None
}
