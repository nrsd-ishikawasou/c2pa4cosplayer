// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 状況の追記（第6章 6.1）、今の状態の確かめ（6.2）、取り下げ（7）。

use base64::Engine as _;
use core_common::error::Event;
use core_sign::timestamps::TsResponse;
use core_store::chain::Row;
use url::Url;

use crate::capture::{body_sha256, Capture};
use crate::cases::Cases;
use crate::html::has_images;
use crate::model::*;
use crate::warc::WarcFile;
use crate::{cas, now_rfc3339, rfc3339, sto, CaseEnv, PAGE_LIMIT};
use core_common::hash::{hex, sha256};

pub struct Status<'a> {
    pub env: &'a CaseEnv,
}

impl<'a> Status<'a> {
    pub fn new(env: &'a CaseEnv) -> Status<'a> {
        Status { env }
    }

    fn own_stream(&self, id: &str) -> String {
        format!(
            "cases/{id}/status/{}",
            self.env.chain.signer().device_id().display()
        )
    }

    pub(crate) fn timestamped_row(
        &self,
        message: &str,
        responses: &[TsResponse],
        memo: Option<String>,
    ) -> StatusRow {
        let mut st = StatusRow::new(StatusKind::Timestamped, now_rfc3339());
        st.evidence_hashes_sha256 = Some(message.to_string());
        st.timestamps = responses
            .iter()
            .map(|r| TsRecord {
                tsa_id: r.tsa_id.clone(),
                gen_time: rfc3339(r.info.gen_time),
                response_b64: base64::engine::general_purpose::STANDARD.encode(&r.response_der),
                root_sha256: Some(r.root_sha256.clone()),
            })
            .collect();
        st.memo = memo;
        st
    }

    /// B-186：追記（取り下げ済みには追記しない。CAS-006）。`filing_copy` は `[REDACTED]` 済みの文面。
    pub fn append_status(
        &self,
        id: &str,
        mut row: StatusRow,
        filing_copy: Option<&str>,
    ) -> Result<Row, Event> {
        let view = Cases::new(self.env).case(id)?;
        if view.withdrawn && row.kind != StatusKind::Withdrawn {
            return Err(cas(6));
        }
        if let Some(copy) = filing_copy {
            let dir = self.env.case_dir(id).join("filings");
            std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
            let name = format!("{}.txt", uuid::Uuid::now_v7());
            // 記録でないテキストは core-common の B-017（段1設計 決め27）
            core_common::atomic::replace_file(&dir.join(&name), copy.as_bytes())
                .map_err(|_| sto(6))?;
            if let Some(f) = row.filing.as_mut() {
                f.copy_sha256 = Some(hex(&sha256(copy.as_bytes())));
            }
        }
        row.schema = crate::SCHEMA_STATUS.to_string();
        self.env.chain.append(
            &self.own_stream(id),
            serde_json::to_value(&row).map_err(|_| sto(6))?,
        )
    }

    /// B-185：登録した URL を1回取り、WARC を証拠に加え、`checked` の行を追記する（第6章 6.2）。
    pub fn check_now(&self, id: &str, refs: &CaseRefs) -> Result<StatusRow, Event> {
        let view = Cases::new(self.env).case(id)?;
        if view.withdrawn {
            return Err(cas(6));
        }
        let url_text = view
            .case
            .final_url
            .clone()
            .unwrap_or_else(|| view.case.url_normalized.clone());
        let url =
            Url::parse(&url_text).map_err(|_| Event::new(core_common::error::Category::INP, 7))?;
        let n = view
            .status
            .iter()
            .filter(|s| s.row.kind == StatusKind::Checked)
            .count()
            + 2;
        let warc_name = format!("capture-{n}.warc.gz");
        // 証拠の合計の上限（第6章 2.4 の和は再取得を含む。段1設計 決め35）：取得の前に見積もり、後に実測で確かめる
        let before = Cases::new(self.env).evidence_size(id);
        if before + PAGE_LIMIT > self.env.evidence_limit {
            return Err(cas(2));
        }
        let dir = self.env.case_dir(id).join("evidence");
        std::fs::create_dir_all(&dir).map_err(|_| sto(6))?;
        let tmp = dir.join(format!(".{warc_name}.tmp"));
        let at = now_rfc3339();
        let mut sink = WarcFile::begin(&tmp, &warc_name, &self.env.software(), &at)?;
        let fetched = match self.env.http.as_deref() {
            Some(http) => Capture {
                http,
                user_agent: self.env.page_user_agent.clone(),
                accept_language: self.env.page_accept_language.clone(),
                cancel: None,
            }
            .fetch_page(&url, &mut sink)?,
            None => crate::capture::Fetched {
                outcome: FetchOutcome::Unreachable,
                response: None,
                truncated: false,
                error: Some("NET-009".into()),
                fetched_at: at.clone(),
            },
        };
        let (path, h, len) = sink.finish()?;
        if before + len > self.env.evidence_limit {
            let _ = std::fs::remove_file(&path);
            return Err(cas(2));
        }
        let sha = hex(&h);
        let final_path = dir.join(format!("{sha}.warc.gz"));
        std::fs::rename(&path, &final_path).map_err(|_| sto(6))?;
        let check = CheckResult {
            outcome: fetched.outcome,
            http_status: fetched.response.as_ref().map(|r| r.status),
            body_sha256: fetched.response.as_ref().map(body_sha256),
            has_images: fetched
                .response
                .as_ref()
                .is_some_and(|r| has_images(&r.body)),
            warc_sha256: sha,
            truncated: fetched.truncated,
        };
        let check_json = serde_json::to_value(&check).map_err(|_| sto(6))?;
        let message = hex(&sha256(&core_store::jcs::canonicalize_ref(&check_json)));
        let mut row = StatusRow::new(StatusKind::Checked, at);
        row.evidence_hashes_sha256 = Some(message.clone());
        if let Some(http) = self.env.http.as_deref() {
            // 事件の選び（第6章 3.2。段1設計 決め60）。その事業者のアカウントの無い端末では `tsa_set` が無料だけにする
            let set = refs.tsa_set(&view.case.tsa);
            if let Ok(resps) = self
                .env
                .timestamps
                .timestamp(http, message.as_bytes(), &set)
            {
                row.timestamps = self.timestamped_row(&message, &resps, None).timestamps;
            }
        }
        row.check = Some(check);
        self.append_status(id, row.clone(), None)?;
        Ok(row)
    }

    /// 別の端末で取り下げた事件の証拠も OS のごみ箱へ（B-338。同期で取り下げの行が届いた後に呼ぶ。core-sync の
    /// 段1設計 決め26、app-client の (50)）。戻りはごみ箱へ移した事件の番号。移せなかった物はログだけ。
    pub fn trash_withdrawn_evidence(&self) -> Vec<String> {
        let cases = Cases::new(self.env);
        let mut out = Vec::new();
        for id in cases.ids() {
            let Ok(view) = cases.case(&id) else {
                continue;
            };
            if !view.withdrawn {
                continue;
            }
            let ev = self.env.case_dir(&id).join("evidence");
            if !ev.exists() {
                continue;
            }
            // ごみ箱は環境の口を通す（試験は試験の場所の中。段1設計 決め54）
            match self.env.trash.trash(&ev) {
                Ok(()) => out.push(id),
                Err(e) => {
                    tracing::warn!(case = %id, error = %e, "evidence of a withdrawn case not trashed")
                }
            }
        }
        out
    }

    /// B-187：取り下げ。証拠のフォルダーは OS のごみ箱へ（第6章 7）。
    pub fn withdraw(&self, id: &str, reason: WithdrawReason) -> Result<RetentionNotice, Event> {
        let view = Cases::new(self.env).case(id)?;
        if view.withdrawn {
            return Err(cas(6));
        }
        let mut row = StatusRow::new(StatusKind::Withdrawn, now_rfc3339());
        row.reason = Some(reason);
        self.append_status(id, row, None)?;
        let ev = self.env.case_dir(id).join("evidence");
        let trashed = ev.exists() && self.env.trash.trash(&ev).is_ok();
        if ev.exists() && !trashed {
            tracing::warn!(
                case = id,
                "evidence folder could not be moved to the OS trash"
            );
        }
        Ok(RetentionNotice {
            case_id: id.to_string(),
            message_keys: vec![
                "case.retention.jp_cn".into(),
                "case.retention.us".into(),
                "case.retention.export".into(),
            ],
            evidence_trashed: trashed,
            evidence_left: ev.exists().then(|| ev.to_string_lossy().into_owned()),
        })
    }

    /// 取り下げた事件のうち、証拠のフォルダーが残っている物（事件の番号と場所。フォルダーの有無だけを見る）。取り下げの時と
    /// 同期・起動の後の片付けで OS のごみ箱へ移せなかった物が、利用者が手で消すまでここに出る（段1設計 決め55）。
    pub fn withdrawn_evidence_left(&self) -> Vec<(String, std::path::PathBuf)> {
        let cases = Cases::new(self.env);
        cases
            .ids()
            .into_iter()
            .filter(|id| cases.case(id).is_ok_and(|v| v.withdrawn))
            .map(|id| {
                let ev = self.env.case_dir(&id).join("evidence");
                (id, ev)
            })
            .filter(|(_, ev)| ev.exists())
            .collect()
    }
}
