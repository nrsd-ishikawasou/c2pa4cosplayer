// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-162〜B-165：時刻証明の取得・確かめ・保留の後付け・束ねた時刻証明と ERS（第3章 4。段1設計 3〜5）。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine as _;
use core_common::error::Event;
use core_net::http::Http;
use core_store::chain::Head;
use core_store::paths::Paths;
use core_store::schema::Schema;
use der::{Decode, Encode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::ers::{ArchiveTimeStamp, Ers, EvidenceRecord, HashTree};
use crate::model::{SCHEMA_CHAIN_HEADS, SCHEMA_ERS};
use crate::rfc3161::{Imprint, Rfc3161, TsInfo};
use crate::{now, rfc3339, sto, tsa};

/// TSA の1行（`tsa.json`。呼ぶ側が core-ref の `TsaEntry` から写す）と、`basic` の時の利用者名と合言葉（鍵保管の `tsa-<id>`）。
#[derive(Clone, Debug)]
pub struct TsaCredential {
    pub id: String,
    pub url: String,
    /// 信頼の起点（PEM）。
    pub roots: Vec<String>,
    pub order: u32,
    pub auth: Option<(String, String)>,
    /// 退役（第3章 4。2026-10-11）：新しい要求には使わず、`roots` は検証にだけ使う。
    pub retired: bool,
}

#[derive(Clone, Debug)]
pub struct TsResponse {
    pub tsa_id: String,
    /// `TimeStampResp` の DER。
    pub response_der: Vec<u8>,
    pub info: TsInfo,
    /// 照合に使った信頼の起点の証明書（DER）の SHA-256（16進。第3章 4。2026-10-11）。
    pub root_sha256: String,
}

/// 保留の対象（作品データ、または事件の状況の追記。呼ぶ側が集める）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingTarget {
    pub kind: String,
    pub id: String,
    /// 時刻証明の対象（出力の SHA-256 の16進など）。
    pub message: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeadRecord {
    pub stream: String,
    pub seq: u64,
    pub last_bytes_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainHeads {
    pub schema: String,
    pub at: String,
    pub heads: Vec<HeadRecord>,
}

impl ChainHeads {
    /// 葉（各先端の `last_bytes_sha256` の文字列の SHA-256）。
    pub fn leaves(&self) -> Vec<Vec<u8>> {
        self.heads
            .iter()
            .map(|h| core_common::hash::sha256(h.last_bytes_sha256.as_bytes()).to_vec())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AtsRecord {
    pub der_b64: String,
    pub leaves_hex: Vec<String>,
    pub tsa_id: String,
    pub gen_time: String,
    pub tsa_not_after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErsChain {
    pub ats: Vec<AtsRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ErsFile {
    pub schema: String,
    pub chains: Vec<ErsChain>,
    /// 次の更新の日（`YYYY-MM-DD`。最も早い TSA の期限の1年前）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_renewal: Option<String>,
}

impl Default for ErsFile {
    fn default() -> Self {
        ErsFile {
            schema: SCHEMA_ERS.to_string(),
            chains: Vec::new(),
            next_renewal: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AttachReport {
    pub attached: Vec<String>,
    pub failed: Vec<String>,
}

/// 初めて時刻証明を得た日を受ける口（core-identity の `set_epoch`。組み立てる側が渡す。段1設計 決め41）。
pub type EpochHook = std::sync::Arc<dyn Fn(time::Date) + Send + Sync>;

pub struct Timestamps {
    paths: Paths,
    /// 1回の時刻証明の応答の全部を渡してずれを学ぶ（第1章 10.7。段1設計 決め25）。
    clock: std::sync::Arc<core_common::clock::Clock>,
    /// `ers.json`・`chain-heads.json` の読み口・書き口（B-024。段1設計 決め29）。
    schema: std::sync::Arc<Schema>,
    /// 確かめに通った応答の日を渡す口（第2章 3.1・3.4 の延ばしと起点。段1設計 決め41）。
    epoch_hook: Option<EpochHook>,
}

/// 更新の猶予（TSA の証明書の期限の1年前。第3章 4）。
const RENEWAL_LEAD_DAYS: i64 = 365;
/// 並行して求める TSA の数（第3章 4）。
const PARALLEL: usize = 3;

impl Timestamps {
    pub fn new(
        paths: Paths,
        clock: std::sync::Arc<core_common::clock::Clock>,
        schema: std::sync::Arc<Schema>,
    ) -> Timestamps {
        Timestamps {
            paths,
            clock,
            schema,
            epoch_hook: None,
        }
    }

    /// 確かめに通った応答の日を渡す口を付ける（段1設計 決め41）。
    pub fn with_epoch_hook(mut self, hook: EpochHook) -> Timestamps {
        self.epoch_hook = Some(hook);
        self
    }

    /// B-162：`order` の先頭3つに並行して求め、確かめに通った応答を届いた順に返す。1つも無ければ TSA-001。
    /// 応答が1つでもあれば、その回を時計に記録する（決め25）。刻印は `message` の SHA-256。
    pub fn timestamp(
        &self,
        http: &Http,
        message: &[u8],
        tsa_set: &[TsaCredential],
    ) -> Result<Vec<TsResponse>, Event> {
        self.timestamp_imprint(http, Imprint::Message(message), tsa_set)
    }

    /// `timestamp` の本体。刻印の元をハッシュ前のバイト列か SHA-256 の値そのもの（ERS の根。段1設計 決め61）で渡す。
    pub fn timestamp_imprint(
        &self,
        http: &Http,
        imprint: Imprint<'_>,
        tsa_set: &[TsaCredential],
    ) -> Result<Vec<TsResponse>, Event> {
        let mut set: Vec<&TsaCredential> = tsa_set.iter().collect();
        set.retain(|c| !c.retired);
        set.sort_by_key(|c| c.order);
        let set: Vec<&TsaCredential> = set.into_iter().take(PARALLEL).collect();
        if set.is_empty() {
            return Err(tsa(1));
        }
        let requested_at = now();
        let results: Mutex<Vec<(usize, TsResponse)>> = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for (i, cred) in set.iter().enumerate() {
                let results = &results;
                s.spawn(move || {
                    let nonce = Rfc3161::random_nonce();
                    let Ok(req) = Rfc3161::request_imprint(imprint, &nonce) else {
                        return;
                    };
                    let Ok(url) = Url::parse(&cred.url) else {
                        return;
                    };
                    match http.post_timestamp(&url, &req, cred.auth.clone()) {
                        Ok(bytes) => match Rfc3161::verify_imprint(&bytes, imprint, Some(&nonce), &cred.roots) {
                            Ok(info) => results.lock().unwrap().push((
                                i,
                                TsResponse {
                                    tsa_id: cred.id.clone(),
                                    response_der: bytes,
                                    root_sha256: info.root_sha256.clone(),
                                    info,
                                },
                            )),
                            Err(e) => {
                                tracing::warn!(tsa = %cred.id, error_number = %e.number_text(), "timestamp response rejected");
                            }
                        },
                        Err(e) => {
                            tracing::info!(tsa = %cred.id, error_number = %e.number_text(), "timestamp request failed");
                        }
                    }
                });
            }
        });
        let received_at = now();
        let mut v = results.into_inner().unwrap();
        v.sort_by_key(|(i, _)| *i);
        let v: Vec<TsResponse> = v.into_iter().map(|(_, r)| r).collect();
        if v.is_empty() {
            return Err(tsa(1));
        }
        self.clock.record_round(&core_common::clock::Round {
            requested_at,
            received_at,
            responses: v
                .iter()
                .map(|r| core_common::clock::TsaTime {
                    tsa: r.tsa_id.clone(),
                    gen_time: r.info.gen_time,
                    accuracy: r.info.accuracy,
                })
                .collect(),
        });
        // 初めて時刻証明を得た日（第2章 3.4）：確かめに通った応答の最も早い genTime の UTC の日。口の失敗は口が記録し、
        // 時刻証明の結果は変えない（段1設計 決め41）。
        if let (Some(hook), Some(first)) =
            (&self.epoch_hook, v.iter().map(|r| r.info.gen_time).min())
        {
            hook(first.to_offset(time::UtcOffset::UTC).date());
        }
        Ok(v)
    }

    /// B-163：保留の対象に時刻証明を取り、`on_attached` で記録する（作品データの行の追記は core-sign の `Works`、事件は core-case）。
    pub fn attach_pending_timestamps(
        &self,
        http: &Http,
        targets: &[PendingTarget],
        tsa_set: &[TsaCredential],
        mut on_attached: impl FnMut(&PendingTarget, &[TsResponse]) -> Result<(), Event>,
    ) -> AttachReport {
        let mut report = AttachReport::default();
        for t in targets {
            match self.timestamp(http, &t.message, tsa_set) {
                Ok(resps) => match on_attached(t, &resps) {
                    Ok(()) => report.attached.push(t.id.clone()),
                    Err(_) => report.failed.push(t.id.clone()),
                },
                Err(_) => report.failed.push(t.id.clone()),
            }
        }
        report
    }

    fn heads_file(&self) -> PathBuf {
        self.paths.data_dir().join("chain-heads.json")
    }
    fn ers_file(&self) -> PathBuf {
        self.paths.state_dir().join("ers.json")
    }

    /// 全 stream の先端（`<stream>.sig`）を集める。
    pub fn collect_heads(&self) -> ChainHeads {
        let root = self.paths.data_dir();
        let mut heads = Vec::new();
        for stream in core_store::chain::all_streams(root) {
            let p = root.join(format!("{stream}.sig"));
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(h) = serde_json::from_str::<Head>(&text) {
                    heads.push(HeadRecord {
                        stream,
                        seq: h.seq,
                        last_bytes_sha256: h.last_bytes_sha256,
                    });
                }
            }
        }
        heads.sort_by(|a, b| a.stream.cmp(&b.stream));
        ChainHeads {
            schema: SCHEMA_CHAIN_HEADS.to_string(),
            at: rfc3339(now()),
            heads,
        }
    }

    /// 記録の読み口で（B-024。段1設計 決め29）。読めない記録は読み口が `.bad` に退け、台帳の TSA-003 で知らせる。
    pub fn load_ers(&self) -> Result<ErsFile, Event> {
        match self.schema.read_record(&self.ers_file(), "nrsd.ers") {
            Ok(Some(r)) => serde_json::from_value(r.value).map_err(|_| tsa(3)),
            Ok(None) => Ok(ErsFile::default()),
            Err(_) => Err(tsa(3)),
        }
    }

    fn save_ers(&self, f: &ErsFile) -> Result<(), Event> {
        Self::write(&self.schema, &self.ers_file(), SCHEMA_ERS, f)
    }

    /// 記録の書き口（書く前に形を確かめる。B-024）。
    fn write(schema: &Schema, path: &Path, id: &str, v: &impl Serialize) -> Result<(), Event> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        let value = serde_json::to_value(v).map_err(|_| sto(6))?;
        schema.write_record(path, id, &value)
    }

    fn next_renewal_of(f: &ErsFile) -> Option<String> {
        f.chains
            .iter()
            .filter_map(|c| c.ats.last())
            .filter_map(|a| {
                time::OffsetDateTime::parse(
                    &a.tsa_not_after,
                    &time::format_description::well_known::Rfc3339,
                )
                .ok()
            })
            .min()
            .map(|t| {
                (t - time::Duration::days(RENEWAL_LEAD_DAYS))
                    .date()
                    .to_string()
            })
    }

    /// B-164：先端を集めて `chain-heads.json` に書き、根に時刻証明を取って新しい連なりを ERS に足す。
    pub fn timestamp_chain_head(
        &self,
        http: &Http,
        tsa_set: &[TsaCredential],
    ) -> Result<ChainHeads, Event> {
        let heads = self.collect_heads();
        Self::write(&self.schema, &self.heads_file(), SCHEMA_CHAIN_HEADS, &heads)?;
        let leaves = heads.leaves();
        if leaves.is_empty() {
            return Ok(heads);
        }
        let root = Ers::root_of(&leaves);
        // 刻印は根の値そのもの（RFC 4998 4.2 の5・4.3 の4。段1設計 決め61）
        let resp = self.timestamp_imprint(http, Imprint::Digest(&root), tsa_set)?;
        let first = &resp[0];
        let ats = Ers::archive_timestamp(&leaves, 0, &first.info.token_der)?;
        let mut f = self.load_ers()?;
        f.chains.push(ErsChain {
            ats: vec![AtsRecord {
                der_b64: base64::engine::general_purpose::STANDARD
                    .encode(ats.to_der().map_err(|_| tsa(3))?),
                leaves_hex: leaves.iter().map(|l| core_common::hash::hex(l)).collect(),
                tsa_id: first.tsa_id.clone(),
                gen_time: rfc3339(first.info.gen_time),
                tsa_not_after: rfc3339(first.info.tsa_cert_not_after),
            }],
        });
        f.next_renewal = Self::next_renewal_of(&f);
        self.save_ers(&f)?;
        Ok(heads)
    }

    /// B-164：期限の1年前を過ぎた連なりに更新の ATS を足す。足した数を返す。
    pub fn ers_update(
        &self,
        http: &Http,
        tsa_set: &[TsaCredential],
        today: time::Date,
    ) -> Result<u32, Event> {
        let mut f = self.load_ers()?;
        let mut n = 0;
        for chain in f.chains.iter_mut() {
            let Some(last) = chain.ats.last() else {
                continue;
            };
            let not_after = time::OffsetDateTime::parse(
                &last.tsa_not_after,
                &time::format_description::well_known::Rfc3339,
            )
            .map_err(|_| tsa(3))?;
            if today < (not_after - time::Duration::days(RENEWAL_LEAD_DAYS)).date() {
                continue;
            }
            let prev_der = base64::engine::general_purpose::STANDARD
                .decode(&last.der_b64)
                .map_err(|_| tsa(3))?;
            let prev = ArchiveTimeStamp::from_der(&prev_der).map_err(|_| tsa(3))?;
            let message = Ers::renewal_message(&prev)?;
            let resp = self.timestamp(http, &message, tsa_set)?;
            let first = &resp[0];
            let ats = Ers::renewal(&prev, &first.info.token_der)?;
            chain.ats.push(AtsRecord {
                der_b64: base64::engine::general_purpose::STANDARD
                    .encode(ats.to_der().map_err(|_| tsa(3))?),
                leaves_hex: last.leaves_hex.clone(),
                tsa_id: first.tsa_id.clone(),
                gen_time: rfc3339(first.info.gen_time),
                tsa_not_after: rfc3339(first.info.tsa_cert_not_after),
            });
            n += 1;
        }
        f.next_renewal = Self::next_renewal_of(&f);
        self.save_ers(&f)?;
        Ok(n)
    }

    /// B-165：その葉（連鎖の先端のハッシュ）を含む連なりの EvidenceRecord（DER）。無ければ `None`。
    pub fn ers_for(&self, leaf: &[u8]) -> Result<Option<Vec<u8>>, Event> {
        let f = self.load_ers()?;
        let leaf_hex = core_common::hash::hex(leaf);
        for chain in &f.chains {
            let Some(first) = chain.ats.first() else {
                continue;
            };
            let Some(idx) = first.leaves_hex.iter().position(|l| *l == leaf_hex) else {
                continue;
            };
            let leaves: Vec<Vec<u8>> = first
                .leaves_hex
                .iter()
                .map(|h| {
                    (0..h.len())
                        .step_by(2)
                        .map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0))
                        .collect()
                })
                .collect();
            let mut ats_list = Vec::new();
            for (i, rec) in chain.ats.iter().enumerate() {
                let der = base64::engine::general_purpose::STANDARD
                    .decode(&rec.der_b64)
                    .map_err(|_| tsa(3))?;
                let mut ats = ArchiveTimeStamp::from_der(&der).map_err(|_| tsa(3))?;
                if i == 0 {
                    // 葉が1つなら置かない（RFC 4998 4.1。段1設計 決め61 の ER8）
                    let reduced = HashTree::build(&leaves).reduced_for(idx);
                    ats.reduced_hashtree = (!reduced.is_empty()).then_some(reduced);
                }
                ats_list.push(ats);
            }
            let record = Ers::record(vec![ats_list]);
            return Ok(Some(record.to_der().map_err(|_| tsa(3))?));
        }
        Ok(None)
    }

    /// 記録の確かめ（専門家の道具と同じ手順。TSA の起点は `tsa.json`）。
    pub fn verify_record(
        record_der: &[u8],
        leaf: &[u8],
        roots_pem: &[String],
    ) -> Result<Vec<TsInfo>, Event> {
        let record = EvidenceRecord::from_der(record_der).map_err(|_| tsa(3))?;
        let chain = record
            .archive_time_stamp_sequence
            .first()
            .ok_or_else(|| tsa(3))?;
        Ers::verify_chain(chain, leaf, roots_pem)
    }

    pub fn heads_path(&self) -> PathBuf {
        self.heads_file()
    }
    pub fn ers_path(&self) -> PathBuf {
        self.ers_file()
    }
    pub fn data_dir(&self) -> &Path {
        self.paths.data_dir()
    }
}
