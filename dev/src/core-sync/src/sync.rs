// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 端末どうしの同期（第8章 5.4。段1設計 8）：先端の交換 → 足りない行 → ファイル（blob）→ テンプレート・作業 → 設定 → 端末の一覧 → 参照情報の版。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use core_common::error::Event;
use core_common::ids::DeviceId;
use core_store::archive::{zip_read, zip_write_paths, ZipLimits};
use core_store::chain::{all_streams, Conflict};
use core_work::merge::Merge;
use iroh::endpoint::Connection;
use iroh::EndpointId;
use uuid::Uuid;

use crate::blobs::{add_bytes, add_file, fetch_to};
use crate::node::{Inbound, Node, Shared};
use crate::peers::{Device, Peers};
use crate::proto::{self, BlobRef, FileInfo, HeadInfo, Msg, Role, SessionInfo, TplInfo};
use crate::server::{handshake_client, HelloOpts, Verified};
use crate::{hex, sha256_file, sto, syn, unhex, SyncEnv, PEER_BACKUPS_DIR, SYNC_OUT_DIR};

/// 同期するフォルダー（データの場所からの相対。連鎖の行と `.sig` は除く）。最上位の `filings` は置き場でない（届出の
/// 記録は事件の下。段1設計の監査の2回目、段2設計 9）。
pub(crate) const FILE_DIRS: &[&str] = &["cases", "assets", "approvals/docs", "identity/past_roots"];
const ROWS_BUDGET: usize = 8 * 1024 * 1024;
const SESSION_ZIP_LIMITS: ZipLimits = ZipLimits {
    max_entries: 20000,
    max_total_bytes: 8 * 1024 * 1024 * 1024,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyncReport {
    pub rows_received: Vec<(DeviceId, u32)>,
    pub blobs_received: u32,
    pub conflicts: Vec<Conflict>,
    pub bundle_version_offered: Option<u32>,
    /// 端末ごとの失敗（番号）。
    pub failed: Vec<(DeviceId, String)>,
    /// 身元の名乗り合いの判定と入れた結果（段2設計 2。`Diverged` は呼ぶ側が知らせる）。
    pub identity: Option<core_identity::identity::AdoptOutcome>,
    /// 身元を入れなかった理由の番号（AUT-013・AUT-014）。
    pub identity_error: Option<String>,
}

pub(crate) fn safe_rel(p: &Path) -> bool {
    !p.as_os_str().is_empty()
        && p.components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().into_owned();
        if p.is_dir() {
            if name == "quarantine" || name == "conflict" {
                continue;
            }
            walk(&p, root, out);
        } else if !(name.ends_with(".jsonl") || name.ends_with(".sig") || name == "lock") {
            if let Ok(rel) = p.strip_prefix(root) {
                out.push((rel.to_string_lossy().replace('\\', "/"), p));
            }
        }
    }
}

/// 連鎖の先端（stream ごと）。
pub(crate) fn local_heads(env: &SyncEnv) -> Vec<HeadInfo> {
    let mut out = Vec::new();
    for s in all_streams(env.paths.data_dir()) {
        if let Ok(read) = env.chain.read(&s) {
            if let Some(last) = read.rows.last() {
                out.push(HeadInfo {
                    stream: s,
                    seq: last.seq,
                    last_sha256: crate::sha256_hex(&last.stored_bytes()),
                });
            }
        }
    }
    out
}

/// `from_seq` 以後の行（保存したバイト列）。大きさの予算を超えたら途中まで。
pub(crate) fn rows_from(env: &SyncEnv, stream: &str, from_seq: u64) -> Result<Vec<Vec<u8>>, Event> {
    let read = env.chain.read(stream)?;
    let mut out = Vec::new();
    let mut total = 0usize;
    for r in read.rows.into_iter().filter(|r| r.seq >= from_seq) {
        let b = r.stored_bytes();
        total += b.len();
        if total > ROWS_BUDGET && !out.is_empty() {
            break;
        }
        out.push(b);
    }
    Ok(out)
}

/// 同期するファイルの一覧。`for_device` があれば、その端末へ渡す控え（`sync-out/<端末>/`）を `backup:`、その端末から
/// 受けて持つ控え（`peer-backups/<端末>/`）を `held:` として入れる（段2設計 7。相手の `backup:X` は自分の `held:X`）。
pub(crate) fn local_files(env: &SyncEnv, for_device: Option<DeviceId>) -> Vec<FileInfo> {
    let data = env.paths.data_dir();
    let mut found = Vec::new();
    for d in FILE_DIRS {
        walk(&data.join(d), data, &mut found);
    }
    let mut out: Vec<FileInfo> = found
        .into_iter()
        .filter_map(|(rel, p)| {
            let size = std::fs::metadata(&p).ok()?.len();
            Some(FileInfo {
                path: format!("file:{rel}"),
                sha256: sha256_file(&p)?,
                size,
            })
        })
        .collect();
    if let Some(dev) = for_device {
        // 相手へ渡す控え（sync-out/<相手>/）と、相手から受けて持つ控え（peer-backups/<相手>/）。受けた物も並べるので、
        // 同じ控えを毎回取り直さない（名で分け、相手のまとめ直しで消えた物を受けた側が片づける）。
        for (prefix, dir) in [
            ("backup", data.join(SYNC_OUT_DIR).join(dev.display())),
            ("held", data.join(PEER_BACKUPS_DIR).join(dev.display())),
        ] {
            let mut v = Vec::new();
            walk(&dir, &dir, &mut v);
            for (rel, p) in v {
                if let (Some(sha), Ok(m)) = (sha256_file(&p), std::fs::metadata(&p)) {
                    out.push(FileInfo {
                        path: format!("{prefix}:{rel}"),
                        sha256: sha,
                        size: m.len(),
                    });
                }
            }
        }
    }
    out
}

/// 控えの名（`backup-<日時15字>-<seq>.<拡張子>`。core-backup の形）から（日時, seq）。
fn backup_name_parts(name: &str) -> Option<(String, u32)> {
    let stem = name.rsplit_once('.')?.0;
    let rest = stem.strip_prefix("backup-")?;
    let (stamp, seq) = rest.rsplit_once('-')?;
    (stamp.len() == 15).then(|| Some((stamp.to_string(), seq.parse().ok()?)))?
}

/// 相手のまとめ直しの後の片づけ（段2設計 7）：相手の `backup:` の並びに全体の控え（seq 1）があれば、その日時より古く
/// 並びに無い控えを `peer-backups/<相手>/` から消す。
fn prune_held(env: &SyncEnv, from: DeviceId, their_backups: &[String]) {
    let Some(full) = their_backups
        .iter()
        .filter_map(|n| backup_name_parts(n))
        .filter(|(_, seq)| *seq == 1)
        .map(|(stamp, _)| stamp)
        .max()
    else {
        return;
    };
    let dir = env
        .paths
        .data_dir()
        .join(PEER_BACKUPS_DIR)
        .join(from.display());
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Some((stamp, _)) = backup_name_parts(&name) else {
            continue;
        };
        if stamp < full && !their_backups.contains(&name) {
            if let Err(err) = std::fs::remove_file(e.path()) {
                tracing::warn!(error = %err, "old peer backup not removed");
            }
        }
    }
}

pub(crate) fn local_tpls(env: &SyncEnv) -> Vec<TplInfo> {
    env.templates()
        .list()
        .into_iter()
        .map(|t| TplInfo {
            id: t.id.to_string(),
            version: t.version,
        })
        .collect()
}

pub(crate) fn local_sessions(env: &SyncEnv) -> Vec<SessionInfo> {
    env.sessions()
        .recover()
        .into_iter()
        .map(|s| SessionInfo {
            id: s.id.to_string(),
            updated_at: s.updated_at,
            save_seq: s.save_seq,
        })
        .collect()
}

fn work_file(env: &SyncEnv, name: &str) -> PathBuf {
    let d = env.work_dir().join(Uuid::now_v7().to_string());
    let _ = std::fs::create_dir_all(&d);
    d.join(name)
}

/// 名前（`file:`・`backup:`・`tpl:`・`session:`・`bundle:`）の物を blob にする。
pub(crate) async fn prepare_blob(
    shared: &Shared,
    name: &str,
    for_device: DeviceId,
) -> Result<BlobRef, Event> {
    let env = &shared.env;
    let data = env.paths.data_dir();
    if let Some(rel) = name.strip_prefix("file:") {
        if !safe_rel(Path::new(rel)) {
            return Err(syn(1));
        }
        return add_file(&shared.store, &data.join(rel), name).await;
    }
    if let Some(n) = name.strip_prefix("backup:") {
        if !safe_rel(Path::new(n)) {
            return Err(syn(1));
        }
        let p = data.join(SYNC_OUT_DIR).join(for_device.display()).join(n);
        return add_file(&shared.store, &p, name).await;
    }
    if let Some(id) = name.strip_prefix("tpl:") {
        let id = Uuid::parse_str(id).map_err(|_| syn(1))?;
        let out = work_file(env, "tpl");
        let _ = std::fs::create_dir_all(&out);
        // 自分の別の端末へは持ち込みのフォントも移す（第4章 6.4）
        let p = env.templates().export_tpl(&id, &out, true)?;
        return add_file(&shared.store, &p, name).await;
    }
    if let Some(id) = name.strip_prefix("session:") {
        let id = Uuid::parse_str(id).map_err(|_| syn(1))?;
        let dir = env.sessions().dir_of(&id);
        let mut files = Vec::new();
        walk(&dir, &dir, &mut files);
        let dest = work_file(env, "session.zip");
        let p = zip_write_paths(&dest, &files, SESSION_ZIP_LIMITS)?;
        return add_file(&shared.store, &p, name).await;
    }
    if name.strip_prefix("bundle:").is_some() {
        let f = env.ref_export.as_ref().ok_or_else(|| syn(1))?;
        let bytes = f()?;
        return add_bytes(&shared.store, bytes, name).await;
    }
    Err(syn(1))
}

/// 受けた blob を名前の種類に従って置く。
/// 確認済みの相手から頼まずに届く1つのファイル（テンプレート・参照情報の包み）の上限。端末の空きを埋めさせない（core-work の
/// テンプレートの上限 100 MiB と core-ref の包みの展開の上限 32 MiB を含む大きさ。段2設計の実装の敵対的監査 SI1）。自分の
/// 端末（控えを含む）には置かない。
pub(crate) const CONTACT_BLOB_MAX: u64 = 128 * 1024 * 1024;

/// 相手の言った大きさと、取った後の実の大きさ（取る前は `None`）が上限の内か。
pub(crate) fn contact_blob_fits(declared: u64, actual: Option<u64>) -> bool {
    declared <= CONTACT_BLOB_MAX && actual.is_none_or(|a| a <= CONTACT_BLOB_MAX)
}

pub(crate) async fn place_blob(shared: &Shared, from: &Verified, b: &BlobRef) -> Result<(), Event> {
    let env = &shared.env;
    let data = env.paths.data_dir();
    if from.role == Role::Contact && !contact_blob_fits(b.size, None) {
        tracing::warn!(path = %b.path, size = b.size, "contact blob over the limit");
        return Err(syn(1));
    }
    let tmp = work_file(env, "blob");
    fetch_to(
        shared.endpoint(),
        &shared.store,
        &from.addr,
        &b.blake3,
        &tmp,
    )
    .await?;
    if from.role == Role::Contact {
        let actual = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(u64::MAX);
        if !contact_blob_fits(b.size, Some(actual)) {
            tracing::warn!(path = %b.path, size = actual, "contact blob over the limit");
            if let Some(d) = tmp.parent() {
                let _ = std::fs::remove_dir_all(d);
            }
            return Err(syn(1));
        }
    }
    let name = &b.path;
    let r: Result<(), Event> = (|| {
        if let Some(rel) = name.strip_prefix("file:") {
            if from.role != Role::Device || !safe_rel(Path::new(rel)) {
                return Err(syn(1));
            }
            let dest = data.join(rel);
            move_file(&tmp, &dest)
        } else if let Some(n) = name.strip_prefix("backup:") {
            if from.role != Role::Device || !safe_rel(Path::new(n)) {
                return Err(syn(1));
            }
            let dest = data
                .join(PEER_BACKUPS_DIR)
                .join(from.device_id.display())
                .join(n);
            move_file(&tmp, &dest)
        } else if let Some(id) = name.strip_prefix("tpl:") {
            match from.role {
                Role::Device => {
                    let p = tmp.with_extension("nrsdtpl");
                    std::fs::rename(&tmp, &p).map_err(|_| sto(6))?;
                    match env.templates().import_tpl(&p) {
                        core_work::templates::ImportTplResult::Rejected(e) => Err(e),
                        _ => Ok(()),
                    }
                }
                Role::Contact => {
                    let safe = core_common::ids::misc::sanitize_filename(id);
                    let dest = env.inbox_templates_dir().join(format!(
                        "{safe}-{}.nrsdtpl",
                        &Uuid::now_v7().to_string()[..8]
                    ));
                    move_file(&tmp, &dest)?;
                    shared.push(Inbound::Template(dest));
                    Ok(())
                }
                Role::Link => Err(syn(1)),
            }
        } else if let Some(id) = name.strip_prefix("session:") {
            if from.role != Role::Device {
                return Err(syn(1));
            }
            let id = Uuid::parse_str(id).map_err(|_| syn(1))?;
            let root = tmp.parent().unwrap().join("remote");
            let sdir = root.join("sessions").join(id.to_string());
            for e in zip_read(&tmp, SESSION_ZIP_LIMITS)? {
                let rel = Path::new(&e.path);
                if !safe_rel(rel) {
                    return Err(syn(1));
                }
                let p = sdir.join(rel);
                if let Some(pp) = p.parent() {
                    std::fs::create_dir_all(pp).map_err(|_| sto(6))?;
                }
                std::fs::write(&p, &e.bytes).map_err(|_| sto(6))?;
            }
            let remote = core_work::sessions::Sessions::new(&root, env.schema.clone());
            // 受けた作業は確かめずに読む（写真の場所は相手の端末の道。揃えた後に開く時に確かめる）
            let s = remote.load(&id)?;
            Merge::merge_remote(&env.templates(), &env.sessions(), vec![], vec![s])?;
            Ok(())
        } else if let Some(v) = name.strip_prefix("bundle:") {
            let v: u32 = v.parse().map_err(|_| syn(1))?;
            let bytes = std::fs::read(&tmp).map_err(|_| sto(6))?;
            *shared.bundle.lock().unwrap() = Some((v, bytes));
            shared.push(Inbound::BundleOffered(v));
            Ok(())
        } else {
            Err(syn(1))
        }
    })();
    if let Some(d) = tmp.parent() {
        let _ = std::fs::remove_dir_all(d);
    }
    r
}

fn move_file(from: &Path, to: &Path) -> Result<(), Event> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p).map_err(|_| sto(6))?;
    }
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to).map_err(|_| sto(6))?;
        let _ = std::fs::remove_file(from);
    }
    Ok(())
}

/// 相手の端末の一覧を足す（自分と相手を除く）。戻りは自分の一覧（自分を含む）。
pub(crate) fn merge_devices(shared: &Shared, theirs: &[Device]) -> Result<Vec<Device>, Event> {
    let env = &shared.env;
    let peers = Peers::new(env);
    let me = hex(&shared.device_pubkey());
    for d in theirs {
        if d.node == me || peers.device_by_node(&d.node).is_some() {
            continue;
        }
        if let Err(e) = peers.add_device(d.clone()) {
            tracing::warn!(error_number = %e.number_text(), "device not added");
        }
    }
    let mut mine = peers.load().devices;
    mine.push(Device {
        id: env.device_id()?,
        node: me,
        name: env.device_name.clone(),
        linked_at: String::new(),
        last_synced: None,
    });
    Ok(mine)
}

pub(crate) fn node_of(d: &Device) -> Option<EndpointId> {
    let b = unhex(&d.node)?;
    let b: [u8; 32] = b.try_into().ok()?;
    EndpointId::from_bytes(&b).ok()
}

pub struct Sync<'a> {
    pub node: &'a Node,
}

impl<'a> Sync<'a> {
    pub fn new(node: &'a Node) -> Sync<'a> {
        Sync { node }
    }

    /// 相手の端末へ渡す控えの置き場（core-backup の `Device` の置き場。app-client がつなぐ）。
    pub fn backup_folder(&self, device: DeviceId) -> PathBuf {
        let p = self
            .node
            .shared
            .env
            .paths
            .data_dir()
            .join(SYNC_OUT_DIR)
            .join(device.display());
        let _ = std::fs::create_dir_all(&p);
        p
    }

    /// B-264：リンクした端末の全部と順に同期する。届かない端末は飛ばす（次につながった時に続ける）。
    pub fn sync_now(&self) -> SyncReport {
        let mut total = SyncReport::default();
        let devices = Peers::new(&self.node.shared.env).load().devices;
        for d in devices {
            match self.sync_with(&d) {
                Ok(r) => {
                    total.rows_received.extend(r.rows_received);
                    total.blobs_received += r.blobs_received;
                    total.conflicts.extend(r.conflicts);
                    if r.bundle_version_offered.is_some() {
                        total.bundle_version_offered = r.bundle_version_offered;
                    }
                    // 身元：入れた・分かれた・断った物を残す（同じ物を2つの端末から受けても1つ）
                    if r.identity
                        .is_some_and(|o| o != core_identity::identity::AdoptOutcome::Same)
                        || total.identity.is_none()
                    {
                        total.identity = r.identity;
                    }
                    if r.identity_error.is_some() {
                        total.identity_error = r.identity_error;
                    }
                }
                Err(e) => total.failed.push((d.id, e.number_text())),
            }
        }
        total
    }

    pub fn sync_with(&self, d: &Device) -> Result<SyncReport, Event> {
        let shared = self.node.shared.clone();
        let id = node_of(d).ok_or_else(|| syn(1))?;
        self.node.block_on(async move {
            let conn = self.node.connect_async(&id, crate::ALPN).await?;
            let v = handshake_client(
                &shared,
                &conn,
                &HelloOpts {
                    role: Role::Device,
                    qr_nonce: None,
                    pake: None,
                    expect_root_sha256: None,
                    expect_device_pubkey: None,
                },
            )
            .await?;
            let r = sync_session(&shared, &conn, &v).await;
            let _ = proto::call(&conn, &Msg::Done).await;
            conn.close(0u32.into(), b"done");
            let _ = Peers::new(&shared.env).touch_synced(d.id);
            r
        })
    }
}

async fn sync_session(
    shared: &Arc<Shared>,
    conn: &Connection,
    v: &Verified,
) -> Result<SyncReport, Event> {
    let env = &shared.env;
    let mut report = SyncReport::default();
    // 1. 行
    let mine = local_heads(env);
    let Msg::Heads(theirs) = proto::call(conn, &Msg::Heads(mine.clone())).await? else {
        return Err(syn(1));
    };
    let my_map: BTreeMap<&str, &HeadInfo> = mine.iter().map(|h| (h.stream.as_str(), h)).collect();
    let their_map: BTreeMap<&str, &HeadInfo> =
        theirs.iter().map(|h| (h.stream.as_str(), h)).collect();
    for h in &theirs {
        let my_seq = my_map.get(h.stream.as_str()).map(|m| m.seq).unwrap_or(0);
        let mut from = my_seq + 1;
        while from <= h.seq {
            let Msg::Rows { rows, .. } = proto::call(
                conn,
                &Msg::WantRows {
                    stream: h.stream.clone(),
                    from_seq: from,
                },
            )
            .await?
            else {
                return Err(syn(1));
            };
            if rows.is_empty() {
                break;
            }
            let parsed: Vec<core_store::chain::Row> = rows
                .iter()
                .filter_map(|b| serde_json::from_slice(b).ok())
                .collect();
            let last = parsed.last().map(|r| r.seq).unwrap_or(h.seq);
            let rep = env.chain.merge_rows(&h.stream, parsed)?;
            if rep.added > 0 {
                report.rows_received.push((v.device_id, rep.added));
            }
            report.conflicts.extend(rep.conflicts);
            from = last + 1;
        }
    }
    for h in &mine {
        let their_seq = their_map.get(h.stream.as_str()).map(|m| m.seq).unwrap_or(0);
        if h.seq > their_seq {
            let mut from = their_seq + 1;
            while from <= h.seq {
                let rows = rows_from(env, &h.stream, from)?;
                if rows.is_empty() {
                    break;
                }
                let last_seq = rows
                    .last()
                    .and_then(|b| serde_json::from_slice::<core_store::chain::Row>(b).ok())
                    .map(|r| r.seq)
                    .unwrap_or(h.seq);
                proto::call(
                    conn,
                    &Msg::Rows {
                        stream: h.stream.clone(),
                        rows,
                    },
                )
                .await?;
                from = last_seq + 1;
            }
        }
    }
    // 1b. 身元の名乗り合い（行を揃えた後。段2設計 2、core-identity の段2設計の監査 DJ3）。引き出すのは始めた側だけ
    let mine_hello = crate::server::my_identity_hello(env)?;
    if let Msg::IdentityHello {
        root_cert,
        signing_serial,
        transitions,
    } = proto::call(conn, &mine_hello).await?
    {
        let tv: Vec<serde_json::Value> = transitions
            .iter()
            .filter_map(|t| serde_json::to_value(t).ok())
            .collect();
        match env.identity.compare(&root_cert, &signing_serial, &tv) {
            Ok(core_identity::identity::AdoptOutcome::Newer { .. }) => {
                let Msg::Identity(r) = proto::call(conn, &Msg::WantIdentity).await? else {
                    return Err(syn(1));
                };
                match env.identity.adopt(&r) {
                    Ok(o) => report.identity = Some(o),
                    Err(e) => report.identity_error = Some(e.number_text()),
                }
            }
            Ok(o) => report.identity = Some(o),
            Err(e) => report.identity_error = Some(e.number_text()),
        }
    }
    // 2. ファイル（証拠・素材・書類・過去のルート・控え）
    let my_files = local_files(env, Some(v.device_id));
    let Msg::Files(their_files) = proto::call(conn, &Msg::Files(vec![])).await? else {
        return Err(syn(1));
    };
    let their_backups: Vec<String> = their_files
        .iter()
        .filter_map(|f| f.path.strip_prefix("backup:").map(str::to_string))
        .collect();
    report.blobs_received += exchange_blobs(
        shared,
        conn,
        v,
        my_files
            .iter()
            .map(|f| (f.path.clone(), f.sha256.clone()))
            .collect(),
        their_files
            .iter()
            .map(|f| (f.path.clone(), f.sha256.clone()))
            .collect(),
    )
    .await?;
    prune_held(env, v.device_id, &their_backups);
    // 3. テンプレート（版が新しい方）
    let my_t = local_tpls(env);
    let Msg::Tpls(their_t) = proto::call(conn, &Msg::Tpls(vec![])).await? else {
        return Err(syn(1));
    };
    let mut want = Vec::new();
    let mut offer = Vec::new();
    for t in &their_t {
        match my_t.iter().find(|m| m.id == t.id) {
            None => want.push(format!("tpl:{}", t.id)),
            Some(m) if t.version > m.version => want.push(format!("tpl:{}", t.id)),
            _ => {}
        }
    }
    for m in &my_t {
        match their_t.iter().find(|t| t.id == m.id) {
            None => offer.push(format!("tpl:{}", m.id)),
            Some(t) if m.version > t.version => offer.push(format!("tpl:{}", m.id)),
            _ => {}
        }
    }
    report.blobs_received += want_and_offer(shared, conn, v, want, offer).await?;
    // 4. 作業（更新の日時が新しい方。同じなら何もしない）
    let my_s = local_sessions(env);
    let Msg::Sessions(their_s) = proto::call(conn, &Msg::Sessions(vec![])).await? else {
        return Err(syn(1));
    };
    let mut want = Vec::new();
    let mut offer = Vec::new();
    for t in &their_s {
        match my_s.iter().find(|m| m.id == t.id) {
            None => want.push(format!("session:{}", t.id)),
            Some(m)
                if (t.updated_at.as_str(), t.save_seq) > (m.updated_at.as_str(), m.save_seq) =>
            {
                want.push(format!("session:{}", t.id))
            }
            _ => {}
        }
    }
    for m in &my_s {
        match their_s.iter().find(|t| t.id == m.id) {
            None => offer.push(format!("session:{}", m.id)),
            Some(t)
                if (m.updated_at.as_str(), m.save_seq) > (t.updated_at.as_str(), t.save_seq) =>
            {
                offer.push(format!("session:{}", m.id))
            }
            _ => {}
        }
    }
    report.blobs_received += want_and_offer(shared, conn, v, want, offer).await?;
    // 5. 設定（端末に依らない項目は新しい方）
    let mine = serde_json::to_vec(&env.settings.all()).map_err(|_| syn(1))?;
    if let Msg::Settings(theirs) = proto::call(conn, &Msg::Settings(mine)).await? {
        let remote: BTreeMap<String, core_store::settings::SettingEntry> =
            serde_json::from_slice(&theirs).map_err(|_| syn(1))?;
        env.settings.merge_remote(remote)?;
    }
    // 6. 端末の一覧
    let mine = merge_devices(shared, &[])?;
    if let Msg::Devices(theirs) = proto::call(conn, &Msg::Devices(mine)).await? {
        merge_devices(shared, &theirs)?;
    }
    // 7. 参照情報の版
    let my_v = env.ref_store.current_version();
    if let Msg::BundleOffer(their_v) = proto::call(conn, &Msg::BundleOffer(my_v)).await? {
        if their_v > my_v {
            report.bundle_version_offered = Some(their_v);
            report.blobs_received +=
                want_and_offer(shared, conn, v, vec![format!("bundle:{their_v}")], vec![]).await?;
        } else if my_v > their_v && env.ref_export.is_some() {
            want_and_offer(shared, conn, v, vec![], vec![format!("bundle:{my_v}")]).await?;
        }
    }
    Ok(report)
}

/// 相手に無い物を渡し、自分に無い物を取る。戻りは受けた blob の数。控えは名で対応させる（段2設計 7）：相手の
/// `backup:X`（相手が自分のために作った物）は自分の `held:X` と、自分の `backup:Y` は相手の `held:Y` と比べ、`held:` は
/// 渡しも求めもしない（持つ側の物で、消えた物は片づけで消す）。
async fn exchange_blobs(
    shared: &Arc<Shared>,
    conn: &Connection,
    v: &Verified,
    mine: Vec<(String, String)>,
    theirs: Vec<(String, String)>,
) -> Result<u32, Event> {
    let has = |list: &[(String, String)], p: &str, sha: &str| {
        list.iter().any(|(q, s)| q == p && s == sha)
    };
    let counterpart = |p: &str| -> Option<String> {
        if p.starts_with("file:") {
            Some(p.to_string())
        } else {
            p.strip_prefix("backup:").map(|n| format!("held:{n}"))
        }
    };
    let want: Vec<String> = theirs
        .iter()
        .filter(|(p, sha)| counterpart(p).is_some_and(|c| !has(&mine, &c, sha)))
        .map(|(p, _)| p.clone())
        .collect();
    let offer: Vec<String> = mine
        .iter()
        .filter(|(p, sha)| counterpart(p).is_some_and(|c| !has(&theirs, &c, sha)))
        .map(|(p, _)| p.clone())
        .collect();
    want_and_offer(shared, conn, v, want, offer).await
}

async fn want_and_offer(
    shared: &Arc<Shared>,
    conn: &Connection,
    v: &Verified,
    want: Vec<String>,
    offer: Vec<String>,
) -> Result<u32, Event> {
    let mut got = 0u32;
    if !want.is_empty() {
        let Msg::Blobs(refs) = proto::call(conn, &Msg::WantFiles(want)).await? else {
            return Err(syn(1));
        };
        for b in refs {
            match place_blob(shared, v, &b).await {
                Ok(()) => got += 1,
                Err(e) => tracing::warn!(error_number = %e.number_text(), path = %b.path, "blob"),
            }
        }
    }
    if !offer.is_empty() {
        let mut refs = Vec::new();
        for n in offer {
            match prepare_blob(shared, &n, v.device_id).await {
                Ok(b) => refs.push(b),
                Err(e) => tracing::warn!(error_number = %e.number_text(), path = %n, "blob"),
            }
        }
        if !refs.is_empty() {
            proto::call(conn, &Msg::Blobs(refs)).await?;
        }
    }
    Ok(got)
}
