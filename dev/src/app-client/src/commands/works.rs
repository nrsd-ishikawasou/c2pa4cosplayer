// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-285：G-12・G-13・G-24（第1章 7.4、第3章 7・10.2、第2章 4.4、第5章 2.4）。

use std::path::{Path, PathBuf};

use core_case::matcher::{Clues, Matcher};
use core_common::error::Event;
use core_common::ids::{NoticeCode, WorkId};
use core_render::pdf::{Archival, DocKind, PdfDocument, PdfWriter, Section};
use core_rights::enclosure::{EnclosureBuilder, Holder, RightsRecord};
use core_rights::{
    transition_path, EnclosureVerifier, ErrataVerdict, Hop, PermittedScope, Transition,
    VerifyReport,
};
use core_sign::inspector::{Inspection, Inspector};
use core_sign::model::{Changed, ErrataKey, Published, WorkSummary, WorkView};
use core_sign::works::{errata_recorded, Query, ERRATA_FIELD, LOCATIONS_FIELD};
use serde::{Deserialize, Serialize};

use crate::guard::Guard;
use crate::{inp, App};

/// 作品の一覧（G-12）：作品データの索引の要約を作った日の新しい順で（連鎖の行を読まない。作品データを丸ごと送らない。
/// 段1設計 決め76、第10章 3.4）。詳細は `work_detail`。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn list_works(app: &App, q: &Query) -> Vec<WorkSummary> {
    let mut v = app.works.summaries(q);
    v.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    v
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn work_detail(app: &App, id: &str) -> Option<WorkView> {
    app.works.work(id)
}

/// G-12 の識別番号の欄（第10章 3.5、台帳 INP-001・002・005）：打った識別番号を読み、正規の表記を返す。小文字・区切り無し・
/// I L O の取り違えは読む（Crockford の Base32）。検査の字が合わなければ INP-002（打ち間違いの可能性）。段1設計 決め100 (b)。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn check_work_id(_app: &App, text: &str) -> Result<String, Event> {
    Ok(WorkId::parse(text)?.display())
}

/// 作品の縮小の画像（G-07・G-12。段1設計 決め56、段2設計 項3）：書き出した出力（無ければ原本）を中心が読み、
/// キャッシュに縮小の画像を作って場所を返す。画面は利用者のファイルを直に読まない（第1章 6.1・6.2）。出力は訂正の後の
/// 場所、原本は結び付け直しの後の場所で探す（段1設計 決め85）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn work_thumbnail(app: &App, id: &str) -> Option<PathBuf> {
    let w = app.works.work(id)?;
    let out = output_locations(&w)
        .into_iter()
        .map(|l| l.join(&w.data.output.file_name))
        .find(|p| p.is_file());
    let original = w
        .originals
        .iter()
        .find(|f| f.kind == "original")
        .map(|f| PathBuf::from(&f.path));
    let src = out.or_else(|| original.filter(|p| p.is_file()))?;
    let cache = app.paths.cache_dir().join("thumbs");
    std::fs::create_dir_all(&cache).ok()?;
    core_image::thumbs::Thumbs::thumbnail(&src, THUMB_SHORT_SIDE, &cache)
        .ok()
        .map(|(_, p)| p)
}

/// 作品の縮小の画像の短辺（画素。画面の 96 画素の枠の倍の解像度に足りる）。
const THUMB_SHORT_SIDE: u32 = 256;

/// 作品を書き出した作業（G-12「作業を開く」。第4章 11.9。段1設計 決め67、段2設計 項14）：作業の写真の記録の
/// `exports` に識別番号がある作業。読むだけで印を取らない。押した時だけ呼ぶ（作業の数だけ記録を読む）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn session_of_work(app: &App, work_id: &str) -> Option<uuid::Uuid> {
    let sessions = app.sessions();
    // `recover` は見出しだけなので写真の記録を読む（core-work の WA9。段2設計 DC13）
    sessions
        .recover()
        .into_iter()
        .find(|s| {
            sessions
                .photos_of(&s.id)
                .iter()
                .any(|p| p.exports.iter().any(|e| e.work_id == work_id))
        })
        .map(|s| s.id)
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// 作品データの `rights` から再生成に要る欄（第5章 4）。
pub fn rights_record(app: &App, w: &WorkView) -> Result<RightsRecord, Event> {
    let id = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let hashes: Vec<(String, [u8; 32])> = w
        .data
        .rights
        .enclosure_hashes
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(n, h)| unhex32(&h).map(|b| (n, b)))
        .collect();
    Ok(RightsRecord {
        scope: PermittedScope::parse(&w.data.rights.scope_id)?,
        countries: RightsRecord::countries_of(&hashes),
        holder: Holder {
            handle: id.handle.clone(),
            notice_code: id.notice_code.clone(),
            accounts: id
                .accounts
                .iter()
                .filter_map(|a| url::Url::parse(&a.url.canonical).ok())
                .collect(),
            grantor: w
                .data
                .grantor
                .as_ref()
                .map(|g| core_rights::enclosure::Party {
                    handle: g.clone(),
                    notice_code: String::new(),
                }),
            co_rights_holder: w
                .data
                .co_rights
                .as_ref()
                .map(|c| core_rights::enclosure::Party {
                    handle: c.handle.clone(),
                    notice_code: String::new(),
                }),
        },
        batch_id: uuid::Uuid::parse_str(&w.data.batch_id).map_err(|_| crate::sto(2))?,
        work_ids: vec![WorkId::parse(&w.data.id.display)?],
        ref_version: w.data.rights.ref_version,
        enclosure_hashes: hashes,
    })
}

/// 同封文書の再生成（当時の版の参照情報で。違った名前は示す）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn regenerate_enclosure(
    app: &App,
    id: &str,
    dest: &Path,
) -> Result<(PathBuf, Vec<String>), Event> {
    Guard::scope(app, dest)?;
    let w = app.works.work(id).ok_or_else(|| crate::sto(14))?;
    let record = rights_record(app, &w)?;
    let pinned = app
        .ref_store
        .pinned(record.ref_version)
        .ok_or_else(|| Event::new(core_common::error::Category::REF, 11))?;
    let r = EnclosureBuilder::regenerate(&record, &pinned)?;
    std::fs::create_dir_all(dest).map_err(|_| crate::sto(6))?;
    for f in &r.enclosure.files {
        core_common::atomic::replace_file(&dest.join(&f.name), &f.bytes)
            .map_err(|_| crate::sto(6))?;
    }
    Ok((dest.to_path_buf(), r.differs))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct PendingCorrection {
    pub work_id: String,
    pub file: String,
    /// 誤りを含む最初の版。
    pub since: u32,
    /// 訂正した版。
    pub fixed: u32,
    /// 訂正の理由（利用者の言語）。
    pub reason: String,
}

/// 作品の出力の場所（当て方は core-sign の1か所。段1設計 決め80 (g)、core-sign の決め48 (c)）。
pub fn output_locations(w: &WorkView) -> Vec<PathBuf> {
    core_sign::works::output_locations(w)
        .into_iter()
        .map(PathBuf::from)
        .collect()
}

/// 作品に効く訂正の行（第5章 2.4。段1設計 決め51）：core-rights の `errata_applies`（誤りを含む版から訂正の前の版
/// までで書き出し、そのファイルを使った）が真で、作品データに記録した訂正版の版より後に訂正した行。判定の値は作品の
/// 要約から（段1設計 決め80 (e)）。
fn applicable(corrections: &[core_ref::Correction], k: &ErrataKey) -> Vec<core_ref::Correction> {
    if !k.enclosure {
        return Vec::new();
    }
    // `errata_applies` は使ったファイルのパスだけを見る（core-rights の enclosure.rs）。要約はパスだけを持つ
    let used: Vec<(String, String)> = k
        .text_files
        .iter()
        .map(|p| (p.clone(), String::new()))
        .collect();
    corrections
        .iter()
        .filter(|c| c.fixed > k.errata_done && core_rights::errata_applies(k.ref_version, &used, c))
        .cloned()
        .collect()
}

fn text3(t: &core_ref::Text3, lang: core_common::text::Lang) -> String {
    match lang {
        core_common::text::Lang::Ja => t.ja.clone(),
        core_common::text::Lang::ZhHans => t.zh.clone(),
        core_common::text::Lang::En => t.en.clone(),
    }
}

/// 参照情報の訂正が効く作品（第5章 2.4。段1設計 決め51）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn corrections_pending(app: &App) -> Vec<PendingCorrection> {
    let lang = app.lang();
    let mut out = Vec::new();
    // 参照情報に訂正が無ければ作品を読まない（G-12 を開くたびの全部の読みを、普段は無くす。段1設計 決め78 (a)）
    let corrections = app.ref_store.corrections();
    if corrections.is_empty() {
        return out;
    }
    // 訂正が有る時も作品の要約の判定の値から（連鎖の行を読まない。段1設計 決め80 (e)）
    for k in app.works.errata_keys() {
        for c in applicable(&corrections, &k) {
            out.push(PendingCorrection {
                work_id: k.id.clone(),
                file: c.file.clone(),
                since: c.since,
                fixed: c.fixed,
                reason: text3(&c.reason, lang),
            });
        }
    }
    out
}

/// G-12 の原本の印の材料（段1設計 決め82）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct OriginalChecks {
    /// この端末の番号（表示の形）。原本のファイルの `device` と違えば、その原本はこの端末では確かめない。
    pub device: String,
    /// 問題のある原本の作品ごとの行。
    pub issues: Vec<core_sign::works::OriginalIssue>,
}

/// G-12 の原本の印（第2章 4.2「無い・変わった原本は G-12『作品』に印を付け」。段1設計 決め82）：端末の確かめの記録から、
/// 問題のある原本の作品ごとの行（ファイルも連鎖も読まない）。端末の番号が取れなければ空。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn original_issues(app: &App) -> OriginalChecks {
    match app.keystore.device_id() {
        Ok(own) => OriginalChecks {
            device: own.display(),
            issues: app.works.original_issues(&own.display()),
        },
        Err(_) => OriginalChecks::default(),
    }
}

/// 見つからない原本（段1設計 決め83）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct MissingOriginal {
    pub sha256: String,
    /// `original`・`raw`・`redeveloped`。
    pub file_kind: String,
    pub work_ids: Vec<String>,
    /// この端末がその原本を入れた控えの置き場（帳簿から。core-backup の決め48）。
    pub in_backups: Vec<core_backup::writer::DestHit>,
}

/// 原本を探した結果（段1設計 決め83）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FoundOriginals {
    /// 結び付け直した原本の数。
    pub linked: u32,
    pub missing: Vec<MissingOriginal>,
}

/// 原本を探す（第2章 4.2「同じ SHA-256 のものを端末と控えの置き場から探す」。段1設計 決め83、core-sign の決め51）：
/// 選んだフォルダーの下で、この端末の確かめの記録で問題のある原本の全部を大きさで絞って探し、見つかった物を、それを使う
/// 作品ごとに結び付け直す（SHA-256 が合う時だけ）。その後に確かめの記録を読み直す。見つからない原本には、この端末が
/// 入れた控えの置き場を添える。種類ごとに1つ（INP-022）、進み `find_originals` と取り消し（`cancel_find_originals`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn find_originals(app: &App, dir: &Path) -> Result<FoundOriginals, Event> {
    let dir = Guard::scope(app, dir)?;
    let _running = crate::RunFlag::take(&app.finding_originals).ok_or_else(|| inp(22))?;
    let cancel = core_common::progress::Cancel::new();
    *app.find_cancel.lock().unwrap() = cancel.clone();
    let Ok(own) = app.keystore.device_id() else {
        return Ok(FoundOriginals::default());
    };
    let own = own.display();
    let missing = app.works.missing_originals(&own);
    let wanted: Vec<(String, Option<u64>)> = missing
        .iter()
        .map(|(f, _, size)| (f.sha256.clone(), *size))
        .collect();
    let total = wanted.len() as u32;
    app.events().progress("find_originals", 0, total, None);
    let found = core_sign::works::Works::find_originals(&dir, &wanted, &cancel, &|_| {});
    let mut linked = 0u32;
    for (sha, path) in &found {
        if let Some((_, ids, _)) = missing.iter().find(|(f, _, _)| f.sha256 == *sha) {
            for id in ids {
                app.works.link_original(id, path)?;
            }
            linked += 1;
        }
    }
    app.events().progress("find_originals", total, total, None);
    // 結び付けた原本の印を消す（記録を読み直す）
    let _ = app.works.verify_originals(&own, crate::now());
    let env = app.backup_env();
    let out = app
        .works
        .missing_originals(&own)
        .into_iter()
        .map(|(f, work_ids, _)| MissingOriginal {
            in_backups: core_backup::writer::originals_in_destinations(&env, &f.sha256),
            sha256: f.sha256,
            file_kind: f.kind,
            work_ids,
        })
        .collect();
    Ok(FoundOriginals {
        linked,
        missing: out,
    })
}

/// 原本を探す処理を取り消す（段1設計 決め83）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn cancel_find_originals(app: &App) {
    app.find_cancel.lock().unwrap().request();
}

/// 訂正版を作った結果（第5章 2.4）。
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ErrataMade {
    /// 訂正した同封ファイルの名前。
    pub files: Vec<String>,
    /// 作品を書き出した後に個人のルートを作り直していて、今のルートまでの作り直しの宣言が手元に無く添えられなかった
    /// （購入者の確かめで正当と示されない。第5章 2.4、第13章 H-43）。
    pub untraceable: bool,
    /// 書いた訂正版の名（`00_RIGHTS_ERRATA_<版>.txt`。書かなければ空）。
    pub name: String,
    /// 作品の出力の場所が無く、置き場所を選ぶ必要がある（何も書いていない。第5章 2.4）。
    pub needs_dest: bool,
    /// 選ぶ窓の始めの場所（消えた出力の場所の親。第5章 2.4 の既定）。
    pub default_dest: Option<PathBuf>,
}

/// 訂正版の同封文書（`00_RIGHTS_ERRATA_<版>.txt` と `.sig`）を作品の出力の場所に作る。`dest` が無く出力の場所も無い時は
/// 書かずに `needs_dest`（第5章 2.4。段1設計 決め51）。作り直しを経ていれば、作品の C2PA署名のルートから今のルートまでの
/// 作り直しの宣言を、全端末の変更の履歴から選んで添える（第2章 3.6）。作ったら作品データに版（と新しい場所）を記録する。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn errata(app: &App, id: &str, dest: Option<&Path>) -> Result<ErrataMade, Event> {
    let w = app.works.work(id).ok_or_else(|| crate::sto(14))?;
    let locations = output_locations(&w);
    let dir = match dest {
        Some(d) => Guard::scope(app, d)?,
        None => match locations.iter().find(|p| p.is_dir()) {
            Some(p) => p.clone(),
            None => {
                return Ok(ErrataMade {
                    needs_dest: true,
                    default_dest: locations
                        .first()
                        .and_then(|l| l.parent().map(Path::to_path_buf)),
                    ..Default::default()
                })
            }
        },
    };
    let rows = applicable(&app.ref_store.corrections(), &ErrataKey::of(&w));
    if rows.is_empty() {
        return Ok(ErrataMade::default());
    }
    let record = rights_record(app, &w)?;
    let current = app
        .identity
        .current()
        .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
    let pool: Vec<Transition> = app
        .identity
        .root_transitions()
        .into_iter()
        .filter_map(|v| serde_json::from_value(v).ok())
        .collect();
    let path = unhex32(&w.data.signer.root_sha256)
        .and_then(|from| transition_path(&from, &current.root_cert, &pool));
    let untraceable = path.is_none();
    let transitions = path.unwrap_or_default();
    let old = app
        .ref_store
        .pinned(record.ref_version)
        .ok_or_else(|| Event::new(core_common::error::Category::REF, 11))?;
    let new = app.bundle()?;
    // 作品ごとに1回に1つ。当てはまる行の理由を全部書き、名は今の参照情報の版（core-rights の決め20）
    let made =
        EnclosureBuilder::errata(&record, &old, &new, &rows, app.chain.signer(), &transitions)?;
    let mut out = ErrataMade::default();
    if let Some(e) = made {
        std::fs::create_dir_all(&dir).map_err(|_| crate::sto(6))?;
        core_common::atomic::replace_file(&dir.join(&e.name), &e.text)
            .map_err(|_| crate::sto(6))?;
        core_common::atomic::replace_file(&dir.join(format!("{}.sig", e.name)), &e.sig)
            .map_err(|_| crate::sto(6))?;
        out = ErrataMade {
            untraceable: untraceable && !e.changed.is_empty(),
            files: e.changed,
            name: e.name,
            ..Default::default()
        };
    }
    // 作った版を作品データに記録する（差が無かった時も、その版までの訂正では再び並べない）。新しい場所なら追記する
    let mut changed = vec![Changed {
        field: ERRATA_FIELD.into(),
        before: serde_json::json!(errata_recorded(&w)),
        after: serde_json::json!(new.version()),
    }];
    if !out.name.is_empty() && !locations.contains(&dir) {
        let mut after: Vec<String> = locations
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        after.push(dir.to_string_lossy().into_owned());
        changed.push(Changed {
            field: LOCATIONS_FIELD.into(),
            before: serde_json::json!(locations
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect::<Vec<_>>()),
            after: serde_json::json!(after),
        });
    }
    app.works.correct(id, changed, &app.app_version)?;
    Ok(out)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn correct_work(app: &App, id: &str, changed: Vec<Changed>) -> Result<(), Event> {
    // 表示の訂正の欄（撮影の名前・共同の権利者の名）だけを受ける。許可範囲は訂正しない（第5章 2.4）。共同の権利者の名は
    // 共同の権利の書面のある作品だけ（段1設計 決め79、core-sign の決め47）。内部の記録（訂正版の版・出力の場所）は
    // 訂正版の口が core-sign の `correct` を直に呼ぶ
    if changed
        .iter()
        .any(|ch| !core_sign::works::DISPLAY_FIELDS.contains(&ch.field.as_str()))
    {
        return Err(inp(24));
    }
    if changed.iter().any(|ch| ch.field == "coholder") {
        let w = app
            .works
            .work(id)
            .ok_or_else(|| Event::new(core_common::error::Category::STO, 2))?;
        if w.data.co_rights.is_none() {
            return Err(inp(24));
        }
    }
    app.works.correct(id, changed, &app.app_version)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn record_published(app: &App, id: &str, mut published: Published) -> Result<(), Event> {
    // 投稿先が無ければ URL から転載の登録と同じ投稿先の規則で補う（読めなければ無いまま。第3章 7.2。段1設計 決め130）
    if published.platform.is_none() {
        published.platform = crate::commands::cases::normalize_url(app, &published.url)
            .ok()
            .and_then(|h| h.platform);
    }
    app.works.record_published(id, published)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn link_original(app: &App, id: &str, path: &Path) -> Result<(), Event> {
    Guard::scope(app, path)?;
    app.works.link_original(id, path)
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn search_urls(app: &App) -> Vec<String> {
    core_case::registrar::Registrar::new(&app.case_env()).search_urls()
}

/// G-13：C2PA署名・時刻証明・透かし・照合・手がかり（判定はしない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn inspect_image(app: &App, path: &Path) -> Result<Inspection, Event> {
    Guard::scope(app, path)?;
    let own = app.identity.current().map(|i| i.handle);
    // 透かしは処理の間だけ持つ（段1設計 決め41）
    let watermark = app.watermark().ok();
    Inspector::inspect(
        path,
        Some(&app.identity),
        watermark.as_deref(),
        &app.known_roots(),
        own.as_deref(),
    )
}

/// 期待される告知コードの表示（第2章 4.1）。
pub fn expected_notice_code(insp: &Inspection) -> Option<String> {
    insp.expected_notice_code.as_ref().map(NoticeCode::display)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct FolderVerify {
    pub images: Vec<PathBuf>,
    pub matched: Vec<String>,
    pub mismatched: Vec<String>,
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    /// 一覧に無い `00_RIGHTS_ERRATA*` ごとの判定（第5章 3.4）。
    pub errata: Vec<ErrataView>,
}

/// 訂正版の判定（第5章 3.4）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum ErrataJudgement {
    Legitimate,
    NotLegitimate,
    Unsigned,
}

/// 訂正版1つの判定と、正当でない理由・経た作り直し（第5章 3.4）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct ErrataView {
    pub name: String,
    pub judgement: ErrataJudgement,
    /// 正当でない理由（`signature`・`root`・`transition <番号>`・`no image root`・`original <名前>` 等）。
    pub reasons: Vec<String>,
    /// 経た作り直し（正当で、作り直しを経た時だけ）。
    pub hops: Vec<Hop>,
}

impl ErrataView {
    fn of(name: String, v: ErrataVerdict) -> ErrataView {
        let (judgement, reasons, hops) = match v {
            ErrataVerdict::Legitimate(h) => (ErrataJudgement::Legitimate, Vec::new(), h),
            ErrataVerdict::NotLegitimate(r) => (ErrataJudgement::NotLegitimate, r, Vec::new()),
            ErrataVerdict::Unsigned => (ErrataJudgement::Unsigned, Vec::new(), Vec::new()),
        };
        ErrataView {
            name,
            judgement,
            reasons,
            hops,
        }
    }
}

/// 受け渡しのフォルダー（画像と同封文書）の確かめ（第3章 10.2、第5章 4）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn verify_enclosure_folder(app: &App, folder: &Path) -> Result<FolderVerify, Event> {
    Guard::scope(app, folder)?;
    let mut images = Vec::new();
    let mut hashes: Vec<(String, [u8; 32])> = Vec::new();
    let mut root: Option<Vec<u8>> = None;
    for e in std::fs::read_dir(folder)
        .map_err(|_| crate::sto(6))?
        .flatten()
    {
        let p = e.path();
        if core_image::Decoder::probe(&p).is_err() {
            continue;
        }
        images.push(p.clone());
        if let Ok(insp) = inspect_image(app, &p) {
            if let Some(id) = insp.watermark_id {
                if let Some(w) = app.works.work(&id.display()) {
                    for (n, h) in w.data.rights.enclosure_hashes.clone().unwrap_or_default() {
                        if let Some(b) = unhex32(&h) {
                            if !hashes.iter().any(|(x, _)| x == &n) {
                                hashes.push((n, b));
                            }
                        }
                    }
                }
            }
            if root.is_none() {
                root = insp
                    .signer
                    .as_ref()
                    .and_then(|s| s.cert_chain_der.last().cloned());
            }
        }
    }
    let r: VerifyReport = EnclosureVerifier::verify(folder, &hashes, root.as_ref());
    Ok(FolderVerify {
        images,
        matched: r.matched,
        mismatched: r.mismatched,
        missing: r.missing,
        extra: r.extra,
        errata: r
            .errata
            .into_iter()
            .map(|(n, v)| ErrataView::of(n, v))
            .collect(),
    })
}

/// G-24：手がかりを並べる（第2章 4.4。判定はしない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn clues(app: &App, path: &Path) -> Result<Clues, Event> {
    Guard::scope(app, path)?;
    let watermark = app.watermark().ok();
    // 自分の作品は透かしの識別番号の1件だけを引く（段1設計 決め80 (b)）
    Matcher::clues(
        path,
        &*app.works,
        Some(&app.identity),
        watermark.as_deref(),
        &app.known_roots(),
    )
}

/// 手がかりの一覧を PDF（PDF/A）と TXT に書き出す。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn export_clues(app: &App, path: &Path, dest: &Path) -> Result<(PathBuf, PathBuf), Event> {
    Guard::scope(app, dest)?;
    let c = clues(app, path)?;
    std::fs::create_dir_all(dest).map_err(|_| crate::sto(6))?;
    // 第6章 3.4 の報告書の形（文言の題と欄の名。事件の報告書と同じ表。core-case の決め47、段1設計 決め96）
    let (sections, text) = core_case::bundle::clue_report(&c, app.lang());
    let title = match sections.first() {
        Some(Section::Heading { text, .. }) => text.clone(),
        _ => String::new(),
    };
    let txt = dest.join("clues.txt");
    core_common::atomic::replace_file(&txt, text.as_bytes()).map_err(|_| crate::sto(6))?;
    let d = crate::today();
    let doc = PdfDocument {
        kind: DocKind::CaseReport,
        title,
        lang: app.lang(),
        archival: Archival::A3u,
        sections,
        embedded: vec![],
        created: (d.year() as u16, u8::from(d.month()), d.day()),
    };
    let fonts = app.fonts();
    let pdf = core_render::Krilla
        .pdf_a(&fonts, &doc)
        .map_err(|_| Event::new(core_common::error::Category::CAS, 1))?;
    let pdf_path = dest.join("clues.pdf");
    core_common::atomic::replace_file(&pdf_path, &pdf).map_err(|_| crate::sto(6))?;
    Ok((pdf_path, txt))
}
