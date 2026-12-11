// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 登録（第6章 2.1 の段1〜6、2.6、第1章 7.8 の4）。段ごとに `state/case-<番号>.json` に印を置く。

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::progress::{Cancel, Progress as StepProgress};
use core_common::url::{platforms, UrlKind, UrlNormalizer};
use core_sign::works::WorkSource;
use url::Url;

use crate::capture::Capture;
use crate::cases::Cases;
use crate::html::pick_images;
use crate::matcher::Matcher;
use crate::model::*;
use crate::status::Status;
use crate::wacz::{self, WaczParts, WaczSigner};
use crate::warc::WarcFile;
use crate::whois::Whois;
use crate::{
    cas, now_rfc3339, parse_rfc3339, sto, CaseEnv, IMAGE_PICK, PAGE_LIMIT, SCHEMA_CASE,
    SCREENSHOT_DATE_GAP_SECS, WARC_TOOL,
};
use core_common::hash::{hex, sha256};

pub struct Registrar<'a> {
    pub env: &'a CaseEnv,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RegisterResult {
    pub case: Case,
    #[cfg_attr(feature = "specta", specta(type = core_common::specta::Num64))]
    pub seq: u64,
    pub timestamp_pending: bool,
    pub date_confirm_needed: bool,
}

/// 段の印の記録の名（`SCHEMA_PROGRESS` の版を除いた物。読み口が版を見る）。
const PROGRESS_NAME: &str = "nrsd.case_progress";

/// 画像検索の頁（第6章 2.1 の（前））。写真は送らない。
pub const SEARCH_URLS: [&str; 2] = ["https://lens.google.com/", "https://tineye.com/search"];

impl<'a> Registrar<'a> {
    pub fn new(env: &'a CaseEnv) -> Registrar<'a> {
        Registrar { env }
    }

    fn progress_path(&self, id: &str) -> PathBuf {
        self.env.paths.state_dir().join(format!("case-{id}.json"))
    }

    /// 段の印は記録の書き口（B-024。形の確かめ・版・読み取り専用は書き口が持つ。段1設計 決め26）。
    fn save_progress(&self, p: &Progress) -> Result<(), Event> {
        let v = serde_json::to_value(p).map_err(|_| sto(6))?;
        std::fs::create_dir_all(self.env.paths.state_dir()).map_err(|_| sto(6))?;
        self.env.chain.schema().write_record(
            &self.progress_path(&p.case_id),
            crate::SCHEMA_PROGRESS,
            &v,
        )
    }

    /// B-192。
    pub fn search_urls(&self) -> Vec<String> {
        SEARCH_URLS.iter().map(|s| s.to_string()).collect()
    }

    /// B-181：正規化と判定、同じドメイン・URL の件数（第6章 2.1 の段1）。
    pub fn normalize_and_hint(&self, url: &str, refs: &CaseRefs) -> Result<Hint, Event> {
        let n =
            core_common::algo::url_normalizer().normalize(url, UrlKind::Repost, &refs.clearurls)?;
        let platform = platforms::detect(&n, &refs.rules()).map(|(id, _)| id.0);
        let cases = Cases::new(self.env);
        let mut same_domain = 0;
        let mut same_url = 0;
        for id in cases.ids() {
            if let Ok(v) = cases.case(&id) {
                if v.withdrawn {
                    continue;
                }
                if v.case.host == n.host_punycode {
                    same_domain += 1;
                }
                if v.case.url_normalized == n.canonical {
                    same_url += 1;
                }
            }
        }
        Ok(Hint {
            url_normalized: n.canonical,
            url_as_entered: n.as_entered,
            host_unicode: n.host_unicode,
            mixed_script: n.mixed_script,
            platform,
            same_domain,
            same_url,
            ip_visible: true,
        })
    }

    /// B-180：段6（進みと取り消しの無い形）。作品は照合の値で探し、一致した1件だけを引く（段1設計 決め43 (c)）。
    pub fn register<W: WorkSource + ?Sized>(
        &self,
        input: &CaseInput,
        refs: &CaseRefs,
        works: &W,
    ) -> Result<RegisterResult, Event> {
        self.register_ctl(input, refs, works, &|_| {}, &Cancel::new())
    }

    /// B-180：段6。段ごと（取り込み・取得・照合・記録・時刻証明）に `progress`（全体は5）を知らせ、段の境で取り消しを
    /// 見る（第1章 10.5。段1設計 決め40）。記録の段より前の取り消しは証拠と印を消して CAS-007、時刻証明の段の取り消しは
    /// 時刻証明を後付けに回して終える（第6章 2.1）。
    pub fn register_ctl<W: WorkSource + ?Sized>(
        &self,
        input: &CaseInput,
        refs: &CaseRefs,
        works: &W,
        progress: &dyn Fn(StepProgress),
        cancel: &Cancel,
    ) -> Result<RegisterResult, Event> {
        let id = core_common::ids::misc::case_id();
        let mut p = Progress::new(&id, input.clone(), now_rfc3339());
        self.save_progress(&p)?;
        self.run(&mut p, Source::Manual, refs, works, progress, cancel)
    }

    /// B-191：第2段からの登録（利用者が承認した後に呼ぶ。第6章 2.6）。
    pub fn accept_auto<W: WorkSource + ?Sized>(
        &self,
        input: &CaseInput,
        refs: &CaseRefs,
        works: &W,
    ) -> Result<RegisterResult, Event> {
        let id = core_common::ids::misc::case_id();
        let mut p = Progress::new(&id, input.clone(), now_rfc3339());
        self.save_progress(&p)?;
        self.run(&mut p, Source::Auto, refs, works, &|_| {}, &Cancel::new())
    }

    /// B-194：途中で止まった登録を記録した段から続ける（第1章 7.8 の4）。
    pub fn resume_pending<W: WorkSource + ?Sized>(
        &self,
        refs: &CaseRefs,
        works: &W,
    ) -> Vec<Result<RegisterResult, Event>> {
        let mut out = Vec::new();
        let Ok(rd) = std::fs::read_dir(self.env.paths.state_dir()) else {
            return out;
        };
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("case-") && n.ends_with(".json"))
            })
            .collect();
        files.sort();
        for f in files {
            // 記録の読み口（段1設計 決め36）：形の合わない印は `.bad` に退いて飛ばす
            let Ok(Some(r)) = self.env.chain.schema().read_record(&f, PROGRESS_NAME) else {
                continue;
            };
            let Ok(mut p) = serde_json::from_value::<Progress>(r.value) else {
                continue;
            };
            let source = p.draft.as_ref().map(|d| d.source).unwrap_or(Source::Manual);
            // 起動の裏の続きは利用者の取り消しの外（段2設計 EC3）
            out.push(self.run(&mut p, source, refs, works, &|_| {}, &Cancel::new()));
        }
        out
    }

    pub fn pending_count(&self) -> usize {
        std::fs::read_dir(self.env.paths.state_dir())
            .map(|rd| {
                rd.flatten()
                    .filter(|e| {
                        e.file_name()
                            .to_str()
                            .is_some_and(|n| n.starts_with("case-") && n.ends_with(".json"))
                    })
                    .count()
            })
            .unwrap_or(0)
    }

    fn evidence_dir(&self, id: &str) -> PathBuf {
        self.env.case_dir(id).join("evidence")
    }

    /// ファイルを `evidence/<SHA-256>.<拡張子>` に写す。
    fn intake_file(
        &self,
        id: &str,
        src: &Path,
        kind: EvidenceKind,
        provenance: Provenance,
    ) -> Result<Evidence, Event> {
        let h = core_common::hash::sha256_file(src).map_err(|_| sto(7))?;
        let size = std::fs::metadata(src).map_err(|_| sto(7))?.len();
        let original_name = src
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file")
            .to_string();
        let ev = Evidence {
            original_name,
            kind,
            sha256: hex(&h),
            size,
            provenance,
            taken_at: None,
            date_source: None,
            truncated: false,
        };
        let dir = self.evidence_dir(id);
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let dest = dir.join(ev.file_name());
        if !dest.exists() {
            std::fs::copy(src, &dest).map_err(|_| sto(6))?;
        }
        Ok(ev)
    }

    fn signer<'b>(
        &'b self,
        tsa_set: &'b [core_sign::timestamps::TsaCredential],
        signing_cert: &'b [u8],
    ) -> WaczSigner<'b> {
        WaczSigner {
            keystore: &self.env.keystore,
            signing_cert_der: signing_cert,
            http: self.env.http.as_deref(),
            tsa_set,
            timestamps: &self.env.timestamps,
            software: self.env.software(),
        }
    }

    /// 再開の記録を先に消し、次に事件の場所（場所の消しに失敗しても印が無いので次の起動は続けない。残った場所は行の無い
    /// 場所で一覧に出ない。段2設計 項3）。
    fn abort(&self, id: &str) {
        let _ = std::fs::remove_file(self.progress_path(id));
        let _ = std::fs::remove_dir_all(self.env.case_dir(id));
    }

    /// 記録の段より前の取り消し（第1章 10.5、第6章 2.1）：証拠と印を消して CAS-007。
    fn cancelled(&self, id: &str, cancel: &Cancel) -> Result<(), Event> {
        if cancel.is_requested() {
            self.abort(id);
            return Err(cas(7));
        }
        Ok(())
    }

    fn run<W: WorkSource + ?Sized>(
        &self,
        p: &mut Progress,
        source: Source,
        refs: &CaseRefs,
        works: &W,
        progress: &dyn Fn(StepProgress),
        cancel: &Cancel,
    ) -> Result<RegisterResult, Event> {
        let step = |done: u32| {
            progress(StepProgress {
                done,
                total: 5,
                eta: None,
            })
        };
        let id = p.case_id.clone();
        let identity = self
            .env
            .identity
            .current()
            .ok_or_else(|| Event::new(core_common::error::Category::AUT, 2))?;
        let tsa_set = refs.tsa_set(&p.input.tsa);
        let signing_cert = identity.signing_cert.clone();
        let n = core_common::algo::url_normalizer().normalize(
            &p.input.url,
            UrlKind::Repost,
            &refs.clearurls,
        )?;
        let platform = platforms::detect(&n, &refs.rules()).map(|(pid, _)| pid.0);
        let target_url = Url::parse(&n.canonical)
            .map_err(|_| Event::new(core_common::error::Category::INP, 7))?;

        // 段 intake
        if !p.is_done(Step::Intake) {
            if let Some(ImageInput::File(f)) = &p.input.image {
                let ev = self.intake_file(&id, f, EvidenceKind::Image, Provenance::UserProvided)?;
                p.evidence.push(ev);
            }
            for s in &p.input.screenshots.clone() {
                let mut ev =
                    self.intake_file(&id, s, EvidenceKind::Screenshot, Provenance::UserProvided)?;
                let (at, src) = Capture::screenshot_date(s);
                if let (Some(a), Some(t)) = (
                    at.as_deref().and_then(parse_rfc3339),
                    parse_rfc3339(&p.started_at),
                ) {
                    if (t - a).whole_seconds().abs() >= SCREENSHOT_DATE_GAP_SECS {
                        p.date_confirm_needed = true;
                    }
                }
                ev.taken_at = at;
                ev.date_source = Some(src);
                p.evidence.push(ev);
            }
            if let Some(w) = &p.input.wacz.clone() {
                let signer = self.signer(&tsa_set, &signing_cert);
                let imported = wacz::import(
                    w,
                    &self.evidence_dir(&id),
                    &self.env.app_version,
                    &signer,
                    &p.started_at,
                )?;
                p.evidence.push(Evidence {
                    original_name: w
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("capture.wacz")
                        .to_string(),
                    kind: EvidenceKind::Wacz,
                    sha256: imported.sha256,
                    size: imported.size,
                    provenance: Provenance::Extension,
                    taken_at: imported.extension.created.clone(),
                    date_source: None,
                    truncated: false,
                });
                p.extension = Some(imported.extension);
            }
            let estimate: u64 = p.evidence.iter().map(|e| e.size).sum::<u64>()
                + if p.input.capture_page {
                    PAGE_LIMIT * (IMAGE_PICK as u64 + 1)
                } else {
                    0
                };
            if estimate > self.env.evidence_limit {
                self.abort(&id);
                return Err(cas(2));
            }
            p.done.push(Step::Intake);
            self.save_progress(p)?;
        }
        step(1);
        self.cancelled(&id, cancel)?;

        // 段 capture
        if !p.is_done(Step::Capture) {
            let at = now_rfc3339();
            let tmp = self.env.case_dir(&id).join(".capture");
            std::fs::create_dir_all(&tmp).map_err(|_| sto(6))?;
            let warc_name = "capture-1.warc.gz".to_string();
            let mut sink =
                WarcFile::begin(&tmp.join(&warc_name), &warc_name, &self.env.software(), &at)?;
            let mut fetch_outcome = FetchOutcome::NotFetched;
            let mut final_url: Option<String> = None;
            let mut html: Option<Vec<u8>> = None;
            let mut fetched_images = Vec::new();
            let mut server_ips = Vec::new();
            let mut page_truncated = false;
            let declined = !p.input.capture_page;
            if !declined {
                if let Some(http) = self.env.http.as_deref() {
                    let cap = Capture {
                        http,
                        user_agent: self.env.page_user_agent.clone(),
                        accept_language: self.env.page_accept_language.clone(),
                        cancel: Some(cancel),
                    };
                    let f = cap.fetch_page(&target_url, &mut sink)?;
                    fetch_outcome = f.outcome;
                    page_truncated = f.truncated;
                    if let Some(r) = &f.response {
                        final_url = Some(r.final_url.to_string());
                        if let Some(ip) = r.ip {
                            server_ips.push(ip.to_string());
                        }
                        if matches!(f.outcome, FetchOutcome::Ok | FetchOutcome::LoginRedirect) {
                            let urls = pick_images(&r.body, &r.final_url, IMAGE_PICK);
                            fetched_images =
                                cap.fetch_images(&urls, &mut sink, &tmp.join("img"))?;
                        }
                        html = Some(r.body.clone());
                    }
                    // 画像の URL の指定（段2）は段6で取る
                    if let Some(ImageInput::Url(u)) = &p.input.image {
                        if let Ok(u) = Url::parse(u) {
                            let imgs = cap.fetch_images(
                                std::slice::from_ref(&u),
                                &mut sink,
                                &tmp.join("img"),
                            )?;
                            if let Some(fi) = imgs.first() {
                                if let Ok(r) = http.fetch_recorded(
                                    core_net::limits::Target::RepostPage,
                                    &u,
                                    &core_net::headers::Headers::for_page(
                                        &self.env.page_user_agent,
                                        &self.env.page_accept_language,
                                    ),
                                ) {
                                    let name = format!(
                                        "repost-image.{}",
                                        fi.mime
                                            .as_deref()
                                            .and_then(|m| m.rsplit('/').next())
                                            .unwrap_or("bin")
                                    );
                                    let tmpf = tmp.join(&name);
                                    std::fs::write(&tmpf, &r.response.body).map_err(|_| sto(6))?;
                                    let ev = self.intake_file(
                                        &id,
                                        &tmpf,
                                        EvidenceKind::Image,
                                        Provenance::AppFetched,
                                    )?;
                                    p.evidence.push(ev);
                                }
                            }
                        }
                    }
                } else {
                    fetch_outcome = FetchOutcome::Unreachable;
                }
            }
            // 取得の中の区切り（ページと写真の取得の後。写真は1枚ごとに `Capture` が見る。段2設計 項2）
            if cancel.is_requested() {
                // 開いた WARC を閉じてから消す（Windows は開いたファイルのあるフォルダーを消せない）
                drop(sink);
                self.abort(&id);
                return Err(cas(7));
            }
            let whois = Whois {
                http: self.env.http.as_deref(),
                dns: self.env.dns.as_deref(),
                app_version: self.env.app_version.clone(),
            }
            .lookup(
                &final_url
                    .as_deref()
                    .and_then(|u| Url::parse(u).ok())
                    .unwrap_or(target_url.clone()),
                &refs.rdap,
                html.as_deref(),
                &mut sink,
            );
            let cdxj = sink.cdxj();
            let (warc_path, _, _) = sink.finish()?;
            // 取得の中の区切り（RDAP・DNS の後、WACZ を作る前）
            self.cancelled(&id, cancel)?;
            let screenshots: Vec<(String, PathBuf)> = p
                .evidence
                .iter()
                .filter(|e| e.kind == EvidenceKind::Screenshot)
                .map(|e| (e.file_name(), self.evidence_dir(&id).join(e.file_name())))
                .collect();
            let signer = self.signer(&tsa_set, &signing_cert);
            let packed = wacz::pack(
                &WaczParts {
                    warc_path,
                    warc_name: warc_name.clone(),
                    cdxj,
                    pages: vec![(
                        final_url.clone().unwrap_or(n.canonical.clone()),
                        at.clone(),
                        None,
                    )],
                    screenshots,
                    main_url: final_url.clone().unwrap_or(n.canonical.clone()),
                    created: at.clone(),
                },
                &tmp.join("wacz"),
                &self.evidence_dir(&id),
                &self.env.software(),
                &signer,
            )?;
            let _ = std::fs::remove_dir_all(&tmp);
            p.evidence.push(Evidence {
                original_name: "capture-1.wacz".into(),
                kind: EvidenceKind::Wacz,
                sha256: packed.sha256,
                size: packed.size,
                provenance: Provenance::AppFetched,
                taken_at: Some(at.clone()),
                date_source: None,
                truncated: page_truncated,
            });
            let actual = Cases::new(self.env).evidence_size(&id);
            if actual > self.env.evidence_limit {
                self.abort(&id);
                return Err(cas(2));
            }
            let icp = whois.icp.clone();
            p.draft = Some(Case {
                schema: SCHEMA_CASE.to_string(),
                case_id: id.clone(),
                source,
                url: n.as_entered.clone(),
                url_normalized: n.canonical.clone(),
                host: n.host_punycode.clone(),
                final_url,
                platform: platform.clone(),
                fetch_outcome,
                page_capture_declined: declined,
                match_level: MatchLevel::Unconfirmed,
                work_refs: Vec::new(),
                evidence: Vec::new(),
                whois: Some(whois),
                user_notes: p.input.notes.clone(),
                rights_ref: None,
                violations: Vec::new(),
                signer: SignerRef {
                    cert_serial: identity.signing_serial.clone(),
                    notice_code: identity.notice_code.display(),
                },
                collection: Collection {
                    collector_handle: identity.handle.clone(),
                    collector_code: identity.notice_code.display(),
                    started_at: p.input.screen_opened_at.clone(),
                    finished_at: String::new(),
                    target_urls: vec![n.as_entered.clone(), n.canonical.clone()],
                    server_ips,
                    dns: DnsRecord::default(),
                    fetched_images,
                    evidence_hashes: Vec::new(),
                    evidence_hashes_sha256: String::new(),
                    app_version: self.env.app_version.clone(),
                    tool_version: WARC_TOOL.to_string(),
                    extension: p.extension.clone(),
                },
                icp,
            });
            if let Some(d) = p.draft.as_mut() {
                d.collection.dns = d.whois.as_ref().map(|w| w.dns.clone()).unwrap_or_default();
            }
            p.done.push(Step::Capture);
            self.save_progress(p)?;
        }
        step(2);
        self.cancelled(&id, cancel)?;

        // 段 match
        if !p.is_done(Step::Match) {
            let image = p
                .evidence
                .iter()
                .find(|e| e.kind == EvidenceKind::Image)
                .map(|e| self.evidence_dir(&id).join(e.file_name()));
            let draft = p.draft.as_mut().ok_or_else(|| sto(2))?;
            if let Some(path) = image {
                let m = Matcher::match_image(&path, works, self.env.watermark.as_deref())?;
                draft.match_level = m.level;
                draft.work_refs = m.work_refs.clone();
                if let Some(first) = m.work_refs.first() {
                    // 最初の一致の作品だけを引く（段1設計 決め43 (c)）
                    if let Some(w) = works.work(&first.work_id) {
                        draft.rights_ref = Some(RightsRef {
                            work_id: first.work_id.clone(),
                            scope_id: w.data.rights.scope_id.clone(),
                            scope_version: w.data.rights.scope_version,
                            ref_version: w.data.rights.ref_version,
                        });
                        let public = draft.fetch_outcome != FetchOutcome::LoginRedirect;
                        draft.violations = Matcher::violations(
                            &w,
                            &draft.user_notes,
                            public,
                            Matcher::c2pa_missing(&path),
                            Matcher::pixels_identical(&path, &w),
                            refs.survival(draft.platform.as_deref()),
                        )?;
                    }
                }
            }
            p.done.push(Step::Match);
            self.save_progress(p)?;
        }
        step(3);
        self.cancelled(&id, cancel)?;

        // 段 record（行を書く間は1つの組で、取り消しを見ない。段2設計 項2）
        let device = self.env.chain.signer().device_id().display();
        let status_stream = format!("cases/{id}/status/{device}");
        let mut seq = 0;
        if !p.is_done(Step::Record) {
            let draft = p.draft.as_mut().ok_or_else(|| sto(2))?;
            draft.evidence = p.evidence.clone();
            let mut hashes: Vec<(String, String)> = p
                .evidence
                .iter()
                .map(|e| (e.file_name(), e.sha256.clone()))
                .collect();
            hashes.sort();
            let list_json = serde_json::to_vec(&hashes.iter().map(|(_, h)| h).collect::<Vec<_>>())
                .map_err(|_| sto(6))?;
            draft.collection.evidence_hashes = hashes;
            draft.collection.evidence_hashes_sha256 = hex(&sha256(&list_json));
            draft.collection.finished_at = now_rfc3339();
            let body = serde_json::to_value(&*draft).map_err(|_| sto(6))?;
            self.env.keystore.begin_batch()?;
            let r = (|| {
                let row = self.env.chain.append(&format!("cases/{id}/case"), body)?;
                let mut st = StatusRow::new(StatusKind::Registered, now_rfc3339());
                st.evidence_hashes_sha256 = Some(draft.collection.evidence_hashes_sha256.clone());
                self.env.chain.append(
                    &status_stream,
                    serde_json::to_value(&st).map_err(|_| sto(6))?,
                )?;
                Ok::<u64, Event>(row.seq)
            })();
            self.env.keystore.end_batch();
            seq = r?;
            p.done.push(Step::Record);
            self.save_progress(p)?;
        }
        step(4);

        // 段 timestamp（取り消しが立っていれば取りに行かず後付けに回す。行は消せないので登録は終える。第6章 2.1）
        let draft = p.draft.clone().ok_or_else(|| sto(2))?;
        let mut pending = true;
        if !p.is_done(Step::Timestamp) {
            if let Some(http) = self.env.http.as_deref().filter(|_| !cancel.is_requested()) {
                // 時計を持つ口で（core-sign の段1設計 決め25）
                if let Ok(resps) = self.env.timestamps.timestamp(
                    http,
                    draft.collection.evidence_hashes_sha256.as_bytes(),
                    &tsa_set,
                ) {
                    let st = Status::new(self.env).timestamped_row(
                        &draft.collection.evidence_hashes_sha256,
                        &resps,
                        None,
                    );
                    self.env.chain.append(
                        &status_stream,
                        serde_json::to_value(&st).map_err(|_| sto(6))?,
                    )?;
                    pending = false;
                }
            }
            p.done.push(Step::Timestamp);
        }
        step(5);
        let _ = std::fs::remove_file(self.progress_path(&id));
        Ok(RegisterResult {
            case: draft,
            seq,
            timestamp_pending: pending,
            date_confirm_needed: p.date_confirm_needed,
        })
    }
}
