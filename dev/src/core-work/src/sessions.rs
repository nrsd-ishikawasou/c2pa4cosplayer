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

/// 控えの版（`versions/<連番>.json`、揃えの相手側は `versions/<連番>-remote.json`。段1設計 決め21・23・49）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub seq: u32,
    pub remote: bool,
    /// 控えのファイル（作業の全体。`nrsd.session_version/1`）。前の形（写真ごとのファイルのフォルダー）は消すためだけに
    /// 並べ、読まない（段1設計 決め49 CX6）。
    pub path: PathBuf,
}

/// 開いた結果（第4章 11.4・11.6・16。段1設計 決め20・21）：呼ぶ側が知らせる物の番号の列。
#[derive(Clone, Debug, PartialEq)]
pub struct Opened {
    pub session: Session,
    /// 記録の場所に無い写真（選び直すか除く）。
    pub missing: Vec<u32>,
    /// 中身が変わっていた写真（11.6 の2行目の扱いをした）。
    pub changed: Vec<u32>,
    /// `changed` のうち、読めなかったのが読めるようになった写真（「自動」に戻した。呼ぶ側が置き直す。12.2。
    /// 段2設計 Y9）。
    pub readable_again: Vec<u32>,
    /// 記録が読めず、控えにも無かった写真（外した）。
    pub broken: Vec<u32>,
    /// work.json が読めず控えの版で開いた（その連番）。
    pub restored_from: Option<u32>,
}

/// 開く時の写真のファイルの確かめの結果。
enum PhotoCheck {
    Same,
    Missing,
    /// 中身は同じで大きさか日時だけが違った（記録を直す）。
    Touched,
    /// 中身が変わった（11.6 の2行目）。
    Changed,
    /// 中身が変わり、読めなかったのが読めるようになった（12.2）。
    Readable,
}

/// `nrsd.session/1` → `nrsd.session`（B-024 の読み口の名）。
fn record_name(schema_id: &str) -> &str {
    schema_id.split('/').next().unwrap_or(schema_id)
}

/// `precheck` の知らせ（第4章 12.2、14.5、16）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Issue {
    /// 置く前の写真が残っている（最初の自動配置を取り消した時。第4章 12.2。段1設計 決め52）。止める理由ではない。
    Pending(Vec<u32>),
    /// どのフォントにも無い字のある写真（第4章 3.4。作るのは app-client の前の確かめで、`Sessions::precheck` はフォントを
    /// 持たないので作らない。段1設計 決め53）。止める理由ではない。
    MissingGlyph(Vec<u32>),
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
pub(crate) fn output_estimate(photo: &Photo, preset: &ExportPreset) -> u64 {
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
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        // B-024 の書き口（形の確かめ、読み取り専用、新しい版、書き切り。段1設計 決め19）
        self.schema.write_record(path, schema, &v)
    }

    /// B-024 の読み口。無ければ `None`、読めない記録は読み口が `.bad` に退けて誤り。`bool` は新しい版の記録。
    fn read_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &Path,
        schema: &str,
    ) -> Result<Option<(T, bool)>, Event> {
        match self.schema.read_record(path, record_name(schema))? {
            None => Ok(None),
            Some(r) => {
                let t = serde_json::from_value(r.value).map_err(|_| sto(2))?;
                Ok(Some((t, r.newer)))
            }
        }
    }

    /// 読むだけの作業に書こうとした（第4章 11.7。段1設計 決め27）。app-client の取り消し・やり直しも使う。
    pub fn writable(s: &Session) -> Result<(), Event> {
        if s.read_only {
            Err(sto(16))
        } else {
            Ok(())
        }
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
            dest: None,
            reference: RefPin::default(),
            inserts: ctx,
            photo_count: photos.len() as u32,
            photos: Vec::new(),
            read_only: false,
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
        let sha = core_common::hash::sha256_file(p)
            .map(|h| core_common::hash::hex(&h))
            .unwrap_or_default();
        let (w, h, status, taken_at) = match probe(p) {
            Ok(hd) if hd.kind == core_image::InputKind::Decodable => (
                hd.width,
                hd.height,
                // 作業に入った読める写真は「置く前」で始める（第4章 7.2 の「時間」の1。段1設計 決め50）
                PhotoStatus::Pending,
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

    /// 作業のヘッダだけ（ホームの一覧・異常終了の後の「続きから開く」。写真は確かめない。段1設計 決め20）。
    /// work.json が読めなければ新しい控えから順に開ける版（その連番）。どれも開けなければ STO-014。
    pub(crate) fn open_header(&self, id: &Uuid) -> Result<(Session, Option<u32>), Event> {
        let dir = self.dir_of(id);
        if let Ok(Some((mut s, newer))) =
            self.read_json::<Session>(&dir.join("work.json"), SCHEMA_SESSION)
        {
            s.read_only = newer;
            return Ok((s, None));
        }
        for v in self.versions(id).into_iter().rev().filter(|v| !v.remote) {
            let Some(mut doc) = self.read_version(&v.path) else {
                continue;
            };
            let Some(work) = doc.get_mut("work").map(Value::take) else {
                continue;
            };
            if let Some((mut s, newer)) = self.embedded::<Session>(work, SCHEMA_SESSION) {
                tracing::warn!(
                    error_number = "STO-014",
                    seq = v.seq,
                    "work.json broken; opened a kept version"
                );
                s.read_only = newer;
                return Ok((s, Some(v.seq)));
            }
        }
        Err(sto(14))
    }

    /// 控えの版のファイルを読む（読み口が包みの形を確かめる。前の形のフォルダーは読まない。段1設計 決め49）。
    fn read_version(&self, path: &Path) -> Option<Value> {
        if !path.is_file() {
            return None;
        }
        self.read_json::<Value>(path, SCHEMA_SESSION_VERSION)
            .ok()
            .flatten()
            .map(|(v, _)| v)
    }

    /// 控えの中の記録を、その記録の形で確かめて型にする。読み口と同じく、自分より新しい版は確かめずに読み、読むだけの
    /// 印を返す。古い版は移していないので使わない（段2設計 決め49 の CY4：中の形を上げる時は包みの形も上げて移す）。
    fn embedded<T: serde::de::DeserializeOwned>(
        &self,
        v: Value,
        schema_id: &str,
    ) -> Option<(T, bool)> {
        let (name, ver) = schema_id.rsplit_once('/')?;
        let ver: u32 = ver.parse().ok()?;
        let (vn, vv) = Schema::version_of(&v)?;
        if vn != name || vv < ver {
            return None;
        }
        if vv > ver {
            return serde_json::from_value(v).ok().map(|t| (t, true));
        }
        self.schema.validate(schema_id, &v).ok()?;
        serde_json::from_value(v).ok().map(|t| (t, false))
    }

    /// 開く（第4章 11.4・11.6。段1設計 決め20・21）：ヘッダ、写真の記録の全部（番号の順。読めない記録は控えから
    /// 戻す）、写真のファイルの確かめ（大きさと変更の日時だけ。違う時だけ SHA-256 を取り直す）。新しい版の記録が
    /// 1つでもあれば読むだけで開く（決め27 の A1）。直した写真の記録は書く（読むだけの時は書かない）。
    pub fn open(&self, id: &Uuid) -> Result<Opened, Event> {
        let (mut s, restored_from) = self.open_header(id)?;
        let (photos, broken, newer) = self.read_photos(id);
        s.photos = photos;
        s.read_only |= newer;
        let mut missing = Vec::new();
        let mut changed = Vec::new();
        let mut readable_again = Vec::new();
        let mut touched = Vec::new();
        for p in s.photos.iter_mut() {
            match Self::check_photo(p) {
                PhotoCheck::Same => {}
                PhotoCheck::Missing => missing.push(p.index),
                PhotoCheck::Touched => touched.push(p.index),
                PhotoCheck::Changed => {
                    changed.push(p.index);
                    touched.push(p.index);
                }
                PhotoCheck::Readable => {
                    changed.push(p.index);
                    readable_again.push(p.index);
                    touched.push(p.index);
                }
            }
        }
        if !touched.is_empty() && !s.read_only {
            self.autosave(&mut s, &touched)?;
        }
        Ok(Opened {
            session: s,
            missing,
            changed,
            readable_again,
            broken,
            restored_from,
        })
    }

    /// 確かめずに読む（揃え。写真のファイルは見ず、何も書かない。core-sync が受けた作業を読む）。
    pub fn load(&self, id: &Uuid) -> Result<Session, Event> {
        let (mut s, _) = self.open_header(id)?;
        let (photos, _, newer) = self.read_photos(id);
        s.photos = photos;
        s.read_only |= newer;
        Ok(s)
    }

    /// 揃えで相手の作業をそのまま置く（連番を上げない。書き口が形を確かめる。相手に無い写真の記録は消す。
    /// 段1設計 決め19）。
    pub(crate) fn put_raw(&self, s: &mut Session) -> Result<(), Event> {
        let dir = self.dir_of(&s.id);
        s.photo_count = s.photos.len() as u32;
        self.write_json(&dir.join("work.json"), SCHEMA_SESSION, s)?;
        let keep: Vec<u32> = s.photos.iter().map(|p| p.index).collect();
        if let Ok(rd) = std::fs::read_dir(dir.join("photos")) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let index = name
                    .strip_suffix(".json")
                    .and_then(|x| x.parse::<u32>().ok());
                if index.is_some_and(|i| !keep.contains(&i)) {
                    std::fs::remove_file(e.path()).map_err(|_| sto(6))?;
                }
            }
        }
        for p in &s.photos {
            self.write_json(
                &dir.join("photos").join(format!("{}.json", p.index)),
                SCHEMA_SESSION_PHOTO,
                p,
            )?;
        }
        self.write_snapshot(s)
    }

    /// 写真の記録を全部（`photos/<番号>.json` を番号の順に。`0..photo_count` で読まない。段1設計 決め21）。
    /// 読めない記録は読み口が `.bad` に退け、新しい控えから順にその番号の記録を戻す。戻せなければ番号を返す。
    fn read_photos(&self, id: &Uuid) -> (Vec<Photo>, Vec<u32>, bool) {
        let dir = self.dir_of(id).join("photos");
        let mut indices: Vec<u32> = std::fs::read_dir(&dir)
            .map(|rd| {
                rd.flatten()
                    .filter_map(|e| {
                        let name = e.file_name().to_str()?.to_string();
                        name.strip_suffix(".json")?.parse().ok()
                    })
                    .collect()
            })
            .unwrap_or_default();
        indices.sort_unstable();
        let mut photos = Vec::new();
        let mut broken = Vec::new();
        let mut newer = false;
        for i in indices {
            let path = dir.join(format!("{i}.json"));
            match self.read_json::<Photo>(&path, SCHEMA_SESSION_PHOTO) {
                Ok(Some((p, n))) => {
                    newer |= n;
                    photos.push(p);
                }
                Ok(None) => {}
                Err(_) => broken.push(i),
            }
        }
        // 読めない記録は、相手側でない控えを新しい順に1つずつ1度だけ読んで戻す（段1設計 決め49 (c)）
        if !broken.is_empty() {
            for v in self.versions(id).into_iter().rev().filter(|v| !v.remote) {
                if broken.is_empty() {
                    break;
                }
                let Some(mut doc) = self.read_version(&v.path) else {
                    continue;
                };
                let Some(Value::Array(kept)) = doc.get_mut("photos").map(Value::take) else {
                    continue;
                };
                for rec in kept {
                    let Some(i) = rec.get("index").and_then(Value::as_u64) else {
                        continue;
                    };
                    let Some(pos) = broken.iter().position(|b| u64::from(*b) == i) else {
                        continue;
                    };
                    if let Some((p, _)) = self.embedded::<Photo>(rec, SCHEMA_SESSION_PHOTO) {
                        tracing::warn!(
                            error_number = "STO-014",
                            photo = i,
                            "photo record restored from a kept version"
                        );
                        let path = dir.join(format!("{i}.json"));
                        let _ = self.write_json(&path, SCHEMA_SESSION_PHOTO, &p);
                        photos.push(p);
                        broken.remove(pos);
                    }
                }
            }
            photos.sort_by_key(|p| p.index);
        }
        (photos, broken, newer)
    }

    /// 写真のファイルの確かめ（第4章 11.6）。大きさと変更の日時が記録と同じなら読まない。違えば SHA-256 を取り
    /// 直し、同じなら記録の日時だけを直す。違えば2行目：縦横が同じなら手直しを保ち、違えば「位置を見直す」。
    fn check_photo(p: &mut Photo) -> PhotoCheck {
        let path = PathBuf::from(&p.path);
        let Ok(meta) = std::fs::metadata(&path) else {
            return PhotoCheck::Missing;
        };
        let mtime = meta
            .modified()
            .ok()
            .map(|t| rfc3339(time::OffsetDateTime::from(t)))
            .unwrap_or_default();
        if meta.len() == p.bytes && mtime == p.mtime {
            return PhotoCheck::Same;
        }
        let probed = Self::probe_photo(p.index, &path);
        if probed.sha256 == p.sha256 {
            p.bytes = probed.bytes;
            p.mtime = probed.mtime;
            return PhotoCheck::Touched;
        }
        let mut check = PhotoCheck::Changed;
        if probed.status == PhotoStatus::Unreadable {
            p.status = PhotoStatus::Unreadable;
        } else if p.status == PhotoStatus::Unreadable {
            // 読めなかった写真が読めるようになった：「置く前」に戻し、呼ぶ側が置き直す（12.2 の状態の移り。決め50）
            p.width = probed.width;
            p.height = probed.height;
            p.status = PhotoStatus::Pending;
            check = PhotoCheck::Readable;
        } else if probed.width != p.width || probed.height != p.height {
            p.width = probed.width;
            p.height = probed.height;
            p.status = PhotoStatus::Reposition;
        }
        p.sha256 = probed.sha256;
        p.bytes = probed.bytes;
        p.mtime = probed.mtime;
        check
    }

    /// 一覧の索引（11.3。無い・読めなければ写真の記録から作り直す。写真のファイルは確かめない）。
    pub fn snapshot(&self, id: &Uuid) -> SessionSnapshot {
        if let Ok(Some((snap, _))) = self.read_json::<SessionSnapshot>(
            &self.dir_of(id).join("snapshot.json"),
            SCHEMA_SESSION_SNAPSHOT,
        ) {
            return snap;
        }
        let s = self.load(id).ok();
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
    }

    /// 保存：連番を上げ、直前の作業の全体を `versions/` に残す（第4章 11.4）。
    /// 保存（第4章 11.3・11.4）：書く前に今の作業の全体（work.json と写真の記録の全部）を1つのファイル
    /// `versions/<今の連番>.json` に写し（控えは5つまで。段1設計 決め21・49）、写真の記録は今のファイルと違う物だけを
    /// 書く（書く量は変更の量に比例し、写真の数に比例しない。決め49）。
    pub fn save(&self, s: &mut Session) -> Result<(), Event> {
        Self::writable(s)?;
        let dir = self.dir_of(&s.id);
        let work = dir.join("work.json");
        let on_disk = self.photo_files(&s.id);
        if work.exists() {
            self.copy_version(&s.id, &s.save_seq.to_string(), &on_disk)?;
        }
        s.save_seq += 1;
        s.updated_at = rfc3339(now());
        s.photo_count = s.photos.len() as u32;
        self.write_json(&work, SCHEMA_SESSION, s)?;
        for p in &s.photos {
            // `write_json` が書くのと同じバイト列（値にしてから整えて並べる）で比べる（段2設計 決め49 の CY1）
            let bytes = serde_json::to_value(p)
                .and_then(|v| serde_json::to_vec_pretty(&v))
                .map_err(|_| sto(2))?;
            if on_disk.get(&p.index) == Some(&bytes) {
                continue;
            }
            self.write_json(
                &dir.join("photos").join(format!("{}.json", p.index)),
                SCHEMA_SESSION_PHOTO,
                p,
            )?;
        }
        self.write_snapshot(s)
    }

    /// 写真の記録のファイルの中身（`photos/<番号>.json` の全部。番号の順。段1設計 決め49）。
    fn photo_files(&self, id: &Uuid) -> std::collections::BTreeMap<u32, Vec<u8>> {
        let dir = self.dir_of(id).join("photos");
        let Ok(rd) = std::fs::read_dir(&dir) else {
            return Default::default();
        };
        rd.flatten()
            .filter_map(|e| {
                let name = e.file_name().to_str()?.to_string();
                let index: u32 = name.strip_suffix(".json")?.parse().ok()?;
                Some((index, std::fs::read(e.path()).ok()?))
            })
            .collect()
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

    /// 今の作業の全体（読み口で読んだ work.json と、写真の記録のファイルのうち JSON として解ける物）を1つの控えの
    /// ファイルに写す。work.json が読めなければ控えを書かない（ヘッダの無い控えは戻せない。段2設計 決め49 の 2 (c)）。
    fn copy_version(
        &self,
        id: &Uuid,
        name: &str,
        on_disk: &std::collections::BTreeMap<u32, Vec<u8>>,
    ) -> Result<(), Event> {
        let Ok(Some((work, _))) =
            self.read_json::<Value>(&self.dir_of(id).join("work.json"), SCHEMA_SESSION)
        else {
            return Ok(());
        };
        let photos = on_disk
            .values()
            .filter_map(|b| serde_json::from_slice::<Value>(b).ok())
            .collect();
        self.write_version(id, name, work, photos)
    }

    /// 控えの版を1つのファイル `versions/<名>.json` に書き口で1度だけ書き（第1章 10.2 の書き切りは1回）、控えを
    /// 5つまでにする（段1設計 決め21・49）。
    fn write_version(
        &self,
        id: &Uuid,
        name: &str,
        work: Value,
        photos: Vec<Value>,
    ) -> Result<(), Event> {
        let doc = serde_json::json!({
            "schema": SCHEMA_SESSION_VERSION,
            "work": work,
            "photos": photos,
        });
        let path = self
            .dir_of(id)
            .join("versions")
            .join(format!("{name}.json"));
        self.write_json(&path, SCHEMA_SESSION_VERSION, &doc)?;
        let mut vs = self.versions(id);
        while vs.len() > limits::SESSION_VERSIONS {
            let old = vs.remove(0);
            let _ = if old.path.is_dir() {
                std::fs::remove_dir_all(&old.path)
            } else {
                std::fs::remove_file(&old.path)
            };
        }
        Ok(())
    }

    /// 揃えで中身の違う相手側の作業を `versions/<連番>-remote.json` に残す（第4章 8.2。段1設計 決め23・49）。
    pub(crate) fn keep_remote(&self, local_id: &Uuid, remote: &Session) -> Result<(), Event> {
        let work = serde_json::to_value(remote).map_err(|_| sto(2))?;
        let photos = remote
            .photos
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| sto(2))?;
        self.write_version(
            local_id,
            &format!("{}-remote", remote.save_seq),
            work,
            photos,
        )
    }

    /// 揃えで古い方の手元の作業を控えに残す（第4章 8.2）。
    pub(crate) fn keep_local(&self, id: &Uuid, save_seq: u32) -> Result<(), Event> {
        let on_disk = self.photo_files(id);
        self.copy_version(id, &save_seq.to_string(), &on_disk)
    }

    /// 自動の保存：ヘッダと変わった写真だけ（連番は上げない。第4章 11.3）。
    pub fn autosave(&self, s: &mut Session, changed_photos: &[u32]) -> Result<(), Event> {
        Self::writable(s)?;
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

    /// 控えの版（古い順。相手側の写しも入る。段1設計 決め21・23）。
    pub fn versions(&self, id: &Uuid) -> Vec<Version> {
        let Ok(rd) = std::fs::read_dir(self.dir_of(id).join("versions")) else {
            return Vec::new();
        };
        let mut v: Vec<Version> = rd
            .flatten()
            .filter_map(|e| {
                // 1つのファイルの版（`<連番>.json`）と、前の形のフォルダー（消すため。段1設計 決め49 CX6）
                let file = e.file_name().to_str()?.to_string();
                let name = if e.path().is_dir() {
                    file
                } else {
                    file.strip_suffix(".json")?.to_string()
                };
                let (seq, remote) = match name.strip_suffix("-remote") {
                    Some(n) => (n.parse().ok()?, true),
                    None => (name.parse().ok()?, false),
                };
                Some(Version {
                    seq,
                    remote,
                    path: e.path(),
                })
            })
            .collect();
        v.sort_by_key(|v| (v.seq, v.remote));
        v
    }

    /// 最近の順の作業（ホームの「途中の作業」、異常終了の後の「続きから開く」）。ヘッダだけ（写真は確かめない）。
    pub fn recover(&self) -> Vec<Session> {
        let Ok(rd) = std::fs::read_dir(self.data_dir.join("sessions")) else {
            return Vec::new();
        };
        let mut v: Vec<Session> = rd
            .flatten()
            .filter_map(|e| Uuid::parse_str(e.file_name().to_str()?).ok())
            .filter_map(|id| self.open_header(&id).ok().map(|(s, _)| s))
            .collect();
        v.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        v
    }

    /// 写真の記録を読む（写真のファイルは確かめず、何も書かない。`recover` は見出しだけなので、素材の掃除・作品から
    /// 作業を引く所はこれを使う。段2設計 WA9）。
    pub fn photos_of(&self, id: &Uuid) -> Vec<Photo> {
        self.read_photos(id).0
    }

    /// 1枚の写真の記録（ホームの行の縮小の画像。段2設計 WA9）。
    pub fn photo_record(&self, id: &Uuid, index: u32) -> Option<Photo> {
        let path = self.dir_of(id).join("photos").join(format!("{index}.json"));
        self.read_json::<Photo>(&path, SCHEMA_SESSION_PHOTO)
            .ok()
            .flatten()
            .map(|(p, _)| p)
    }

    pub fn status(&self, id: &Uuid) -> Option<Stage> {
        self.open_header(id).ok().map(|(s, _)| s.stage)
    }

    /// 使用中の印（第4章 11.7）。取れなければ STO-009（読むだけで開く）。
    pub fn lock(&self, id: &Uuid) -> Result<SessionLock, Event> {
        SessionLock::acquire(&self.dir_of(id))
    }

    /// 元のテンプレートの新しい版を取り込む（第4章 8.2。手直しは残し、状態は `Auto` に戻す）。
    /// 取り込みの中身（履歴の1段は `Editor::adopt_template_version`。段2設計 Y13）。
    pub(crate) fn adopt_template_version(s: &mut Session, t: &Template) {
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

    /// 写真の場所の選び直し（第4章 11.6 の1行目。段1設計 決め20）：選んだファイルの SHA-256 が記録と同じ時
    /// だけ受ける。違う・読めなければ STO-015。記録の場所の中身が変わった時の扱い（2行目）は開く時に行う。
    pub fn relink_photo(&self, s: &mut Session, index: u32, file: &Path) -> Result<(), Event> {
        Self::writable(s)?;
        let p = s
            .photos
            .iter_mut()
            .find(|p| p.index == index)
            .ok_or_else(|| sto(15))?;
        let probed = Self::probe_photo(index, file);
        if probed.status == PhotoStatus::Unreadable || probed.sha256 != p.sha256 {
            return Err(sto(15));
        }
        Self::relinked(p, probed);
        self.autosave(s, &[index])
    }

    /// フォルダーを選んだ時（11.6 の1行目「中の写真を SHA-256 でまとめて探す」。段2設計 A2）：フォルダーの中（下の
    /// フォルダーも）を1度だけ歩き、記録の場所に無い写真の全部を大きさで絞ってから SHA-256 で合わせる。合った番号を返す。
    pub fn relink_folder(&self, s: &mut Session, folder: &Path) -> Result<Vec<u32>, Event> {
        Self::writable(s)?;
        if !folder.is_dir() {
            return Err(sto(15));
        }
        let mut files: Vec<(PathBuf, u64)> = Vec::new();
        files_under(folder, &mut files);
        let mut hashes: std::collections::HashMap<PathBuf, String> =
            std::collections::HashMap::new();
        let mut done = Vec::new();
        for p in s.photos.iter_mut() {
            if Path::new(&p.path).exists() {
                continue;
            }
            for (f, len) in &files {
                if *len != p.bytes {
                    continue;
                }
                let h = hashes.entry(f.clone()).or_insert_with(|| {
                    core_common::hash::sha256_file(f)
                        .map(|h| core_common::hash::hex(&h))
                        .unwrap_or_default()
                });
                if *h == p.sha256 {
                    let probed = Self::probe_photo(p.index, f);
                    Self::relinked(p, probed);
                    done.push(p.index);
                    break;
                }
            }
        }
        if !done.is_empty() {
            self.autosave(s, &done)?;
        }
        Ok(done)
    }

    fn relinked(p: &mut Photo, probed: Photo) {
        // 読めなかった写真を選び直した：まだ置いていないので「置く前」（段1設計 決め50）
        if p.status == PhotoStatus::Unreadable {
            p.status = PhotoStatus::Pending;
        }
        p.path = probed.path;
        p.bytes = probed.bytes;
        p.mtime = probed.mtime;
    }

    /// 消えた写真を作業から除く（第4章 11.6 の3行目。手直しの記録は消す。番号は詰めない。段1設計 決め21）。
    pub fn remove_photo(&self, s: &mut Session, index: u32) -> Result<(), Event> {
        Self::writable(s)?;
        s.photos.retain(|p| p.index != index);
        let path = self
            .dir_of(&s.id)
            .join("photos")
            .join(format!("{index}.json"));
        if path.exists() {
            std::fs::remove_file(&path).map_err(|_| sto(6))?;
        }
        s.photo_count = s.photos.len() as u32;
        self.autosave(s, &[])
    }

    /// 参照情報の版と文言のファイルを固定する（第4章 11.2、第5章 4）。`reference/texts/` に写す。
    pub fn pin_reference(&self, s: &mut Session, bundle: &RefBundle) -> Result<(), Event> {
        Self::writable(s)?;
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
            core_common::atomic::replace_file(&dest, &b).map_err(|_| sto(6))?;
            files.push((
                f.path.clone(),
                core_common::hash::hex(&core_common::hash::sha256(&b)),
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
        let v = by(PhotoStatus::Pending);
        if !v.is_empty() {
            out.push(Issue::Pending(v));
        }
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
            // `recover` は見出しだけなので写真の記録を読む（段2設計 WA9）
            for p in self.photos_of(&s.id) {
                for e in &p.overrides.extra_layers {
                    v.extend(crate::model::layer_asset_refs(&e.layer));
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

/// フォルダーの中のファイル（下のフォルダーも。大きさつき）。
fn files_under(dir: &Path, out: &mut Vec<(PathBuf, u64)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else {
            continue;
        };
        if m.is_dir() {
            files_under(&e.path(), out);
        } else if m.is_file() {
            out.push((e.path(), m.len()));
        }
    }
}
