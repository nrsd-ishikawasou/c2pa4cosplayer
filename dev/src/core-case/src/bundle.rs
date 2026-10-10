// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 証拠一式の書き出し（第6章 3.4）。BagIt 1.0（RFC 8493）の ZIP、報告書（TXT と PDF/A-3u）、検証の手順書、ERS。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use core_common::error::Event;
use core_common::text::Lang;
use core_render::pdf::{
    Archival, Association, DocKind, Embedded, Krilla, PdfDocument, PdfWriter, Section,
};
use core_render::Fonts;
use core_sign::model::WorkView;
use core_sign::works::Works;
use core_store::archive::{zip_write_paths, ZipLimits};
use core_store::schema::Schema;

use crate::cases::{CaseView, Cases};
use crate::matcher::Clues;
use crate::model::*;
use crate::{hex, now, rfc3339, sha256_hex, sto, CaseEnv, APP_NAME, EVIDENCE_LIMIT};

pub struct Bundle<'a> {
    pub env: &'a CaseEnv,
    pub fonts: &'a Fonts,
}

fn t(lang: Lang, ja: &str, zh: &str, en: &str) -> String {
    match lang {
        Lang::Ja => ja,
        Lang::ZhHans => zh,
        Lang::En => en,
    }
    .to_string()
}

/// 検証の手順書（日・中・英。第6章 3.4）。
pub const VERIFY_TEXT: &str = r#"# 検証の手順 / 验证步骤 / Verification steps

## 1. ハッシュ / 哈希 / Hashes
- Linux: sha256sum -c manifest-sha256.txt
- macOS: shasum -a 256 -c manifest-sha256.txt
- Windows: certutil -hashfile <file> SHA256 （manifest-sha256.txt の各行と比べる / 与 manifest-sha256.txt 各行比较 / compare with each line of manifest-sha256.txt）

## 2. 時刻証明 / 可信时间戳 / RFC 3161 timestamps
- status/*.jsonl の timestamped の行の response_b64 を base64 で戻して response.tsr に保存する / 将 status/*.jsonl 中 timestamped 行的 response_b64 以 base64 解码保存为 response.tsr / Decode response_b64 of a timestamped row in status/*.jsonl into response.tsr
- 対象の文字列（evidence_hashes_sha256 の値）を data.txt に保存する / 将 evidence_hashes_sha256 的值保存为 data.txt / Save the evidence_hashes_sha256 string as data.txt
- openssl ts -verify -data data.txt -in response.tsr -token_in -CAfile <TSA root PEM> （token_in は TimeStampToken だけの時 / 仅为 TimeStampToken 时加 token_in / use -token_in only for a bare TimeStampToken）
- openssl ts -reply -in response.tsr -text （genTime を見る / 查看 genTime / shows genTime）

## 3. 記録の電子署名と連鎖 / 记录的电子签名与链 / Record signatures and the chain
- 各行は JSON（prev, seq, device, clock, body, sig）。prev は前の行のバイト列の SHA-256、最初の行は 64 個の 0 / 每行为 JSON；prev 为上一行字节的 SHA-256，首行为 64 个 0 / Each line is JSON; prev is the SHA-256 of the previous line's bytes, the first row has 64 zeros
- sig は JWS（RFC 7515）の detached。本文は sig を除いた JSON を RFC 8785（JCS）で正規化したもの。保護された見出しの x5c に署名用の証明書と個人のルート / sig 为 detached JWS（RFC 7515），正文为去掉 sig 后按 RFC 8785（JCS）规范化的 JSON；x5c 含签名用证书与个人根证书 / sig is a detached JWS (RFC 7515) over the JCS (RFC 8785) form of the JSON without sig; x5c holds the signing certificate and the personal root
- case.sig / <device>.sig は先端の記録（seq、last_bytes_sha256、sig） / 为末端记录 / are the head records (seq, last_bytes_sha256, sig)

## 4. 形（JSON Schema）/ 结构 / Schema
- schemas/ の JSON Schema（2020-12）で body を検証する。例: check-jsonschema --schemafile schemas/nrsd.case.1.json <body.json> / 用 schemas/ 中的 JSON Schema 验证 body / Validate body with the schemas in schemas/

## 5. ERS（RFC 4998）/ EvidenceRecord
- ers/*.ers は EvidenceRecord（DER）。葉は <stream>.sig の last_bytes_sha256 の文字列の SHA-256。openssl asn1parse -inform DER -in <file> で構造を見る / ers/*.ers 为 EvidenceRecord（DER）；叶为 .sig 中 last_bytes_sha256 字符串的 SHA-256 / ers/*.ers are EvidenceRecords (DER); the leaf is the SHA-256 of the last_bytes_sha256 string in the .sig file
"#;

impl Bundle<'_> {
    fn copy_into(&self, src: &Path, data: &Path, rel: &str) -> Result<(), Event> {
        let dest = data.join(rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        std::fs::copy(src, &dest).map_err(|_| sto(7))?;
        Ok(())
    }

    fn write_into(&self, data: &Path, rel: &str, bytes: &[u8]) -> Result<(), Event> {
        let dest = data.join(rel);
        if let Some(p) = dest.parent() {
            std::fs::create_dir_all(p).map_err(|_| sto(6))?;
        }
        std::fs::write(&dest, bytes).map_err(|_| sto(6))
    }

    fn report_sections(
        &self,
        v: &CaseView,
        works: &[WorkView],
        user_fields: &BTreeMap<String, String>,
        clues: Option<&Clues>,
        lang: Lang,
    ) -> Vec<Section> {
        let c = &v.case;
        let mut s = vec![Section::Heading {
            level: 1,
            text: t(
                lang,
                "証拠一式の報告書",
                "证据包报告",
                "Evidence package report",
            ),
        }];
        let ts = v
            .status
            .iter()
            .find(|s| s.row.kind == StatusKind::Timestamped && s.row.memo.is_none());
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "登録の概要", "登记概要", "Registration"),
        });
        s.push(Section::Table {
            header: vec![
                t(lang, "項目", "项目", "Item"),
                t(lang, "値", "值", "Value"),
            ],
            rows: vec![
                vec![
                    t(lang, "事件の番号", "案件编号", "Case number"),
                    c.case_id.clone(),
                ],
                vec![
                    t(lang, "URL（入力のまま）", "URL（原样）", "URL (as entered)"),
                    c.url.clone(),
                ],
                vec![
                    t(
                        lang,
                        "URL（正規の形）",
                        "URL（规范形式）",
                        "URL (canonical)",
                    ),
                    c.url_normalized.clone(),
                ],
                vec![
                    t(lang, "最終の URL", "最终 URL", "Final URL"),
                    c.final_url.clone().unwrap_or_default(),
                ],
                vec![
                    t(lang, "投稿先", "平台", "Platform"),
                    c.platform
                        .clone()
                        .unwrap_or_else(|| t(lang, "一般のサイト", "一般网站", "General site")),
                ],
                vec![
                    t(
                        lang,
                        "登録の日時（端末の時計）",
                        "登记日期（终端时钟）",
                        "Registered (device clock)",
                    ),
                    rfc3339(v.clock.wall),
                ],
                vec![
                    t(lang, "時刻証明", "可信时间戳", "Timestamp"),
                    ts.map(|s| {
                        s.row
                            .timestamps
                            .iter()
                            .map(|t| format!("{} {}", t.tsa_id, t.gen_time))
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_else(|| {
                        t(
                            lang,
                            "未取得（保留）",
                            "未取得（保留）",
                            "not yet (pending)",
                        )
                    }),
                ],
                vec![
                    t(lang, "ページの記録", "页面记录", "Page capture"),
                    format!("{:?}", c.fetch_outcome),
                ],
                vec![
                    t(
                        lang,
                        "署名者（告知コード）",
                        "签名者（告知码）",
                        "Signer (notice code)",
                    ),
                    c.signer.notice_code.clone(),
                ],
            ],
        });
        s.push(Section::Heading {
            level: 2,
            text: t(
                lang,
                "後日示すべき事項との対応",
                "与日后应证明事项的对应",
                "Items to show later",
            ),
        });
        let work_lines: Vec<String> = c
            .work_refs
            .iter()
            .map(|w| {
                format!(
                    "{} ({:?}{})",
                    w.work_id,
                    w.level,
                    w.pdq_distance
                        .map(|d| format!(", PDQ {d}"))
                        .unwrap_or_default()
                )
            })
            .collect();
        s.push(Section::Table {
            header: vec![
                t(lang, "番号", "编号", "No."),
                t(lang, "事項", "事项", "Item"),
                t(
                    lang,
                    "本一式で残すもの",
                    "本包中保留的内容",
                    "Kept in this package",
                ),
            ],
            rows: vec![
                vec![
                    "①".into(),
                    t(lang, "自らの作品であること", "是自己的作品", "Own work"),
                    if work_lines.is_empty() {
                        t(lang, "照合なし", "无匹配", "no match")
                    } else {
                        format!("works/: {}", work_lines.join(", "))
                    },
                ],
                vec![
                    "②".into(),
                    t(
                        lang,
                        "いつ、どこで公開されていたか",
                        "何时何地公开",
                        "When and where published",
                    ),
                    format!(
                        "evidence/ ({} {}), collection.json",
                        c.evidence.len(),
                        t(lang, "件", "项", "files")
                    ),
                ],
                vec![
                    "③".into(),
                    t(lang, "同一の画像であること", "为同一图像", "Same image"),
                    format!("{:?}", c.match_level),
                ],
                vec![
                    "④".into(),
                    t(
                        lang,
                        "誰が、どこで公開したか",
                        "谁在何处公开",
                        "Who published where",
                    ),
                    c.whois
                        .as_ref()
                        .map(|w| {
                            format!(
                                "{} / IP {} / {}",
                                w.host,
                                w.dns
                                    .a
                                    .iter()
                                    .chain(w.dns.aaaa.iter())
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(" "),
                                w.ip_rdap
                                    .iter()
                                    .map(|r| format!(
                                        "{} {} {}",
                                        r.ip,
                                        r.org.clone().unwrap_or_default(),
                                        r.abuse_email.join(",")
                                    ))
                                    .collect::<Vec<_>>()
                                    .join("; ")
                            )
                        })
                        .unwrap_or_default(),
                ],
                vec![
                    "⑤".into(),
                    t(
                        lang,
                        "許可範囲の外の利用であること",
                        "超出许可范围的使用",
                        "Use outside the permitted scope",
                    ),
                    format!(
                        "{} / {:?}",
                        c.rights_ref
                            .as_ref()
                            .map(|r| r.scope_id.clone())
                            .unwrap_or_default(),
                        c.violations
                    ),
                ],
            ],
        });
        if let Some(w) = c.whois.as_ref() {
            if let Some(d) = &w.domain_rdap {
                s.push(Section::Paragraph(format!(
                    "{}: {} / {} / {} / {}",
                    t(lang, "ドメインの登録", "域名登记", "Domain registration"),
                    d.ldh_name.clone().unwrap_or_default(),
                    d.registrar.clone().unwrap_or_default(),
                    d.abuse_email.join(","),
                    d.registered.clone().unwrap_or_default()
                )));
            }
            if let Some(icp) = &w.icp {
                s.push(Section::Paragraph(format!("ICP: {icp}")));
            }
        }
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "証拠のファイル", "证据文件", "Evidence files"),
        });
        s.push(Section::Table {
            header: vec![
                t(lang, "ファイル", "文件", "File"),
                t(lang, "種類", "类型", "Kind"),
                "SHA-256".into(),
                t(lang, "取得", "来源", "Provenance"),
            ],
            rows: c
                .evidence
                .iter()
                .map(|e| {
                    vec![
                        e.file_name(),
                        format!("{:?}", e.kind),
                        e.sha256.clone(),
                        format!("{:?}", e.provenance),
                    ]
                })
                .collect(),
        });
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "状況の履歴", "状况记录", "Status history"),
        });
        s.push(Section::Table {
            header: vec![
                t(lang, "日時", "日期", "At"),
                t(lang, "状況", "状况", "Status"),
                t(lang, "端末", "终端", "Device"),
            ],
            rows: v
                .status
                .iter()
                .map(|e| {
                    vec![
                        e.row.at.clone(),
                        format!("{:?}", e.row.kind),
                        e.device.clone(),
                    ]
                })
                .collect(),
        });
        s.push(Section::Heading {
            level: 2,
            text: t(
                lang,
                "利用者が書き足す欄",
                "由用户填写的栏",
                "Fields filled in by the user",
            ),
        });
        let keys = [
            ("name", t(lang, "氏名", "姓名", "Name")),
            (
                "collector_ip",
                t(
                    lang,
                    "収集の端末の IP アドレス",
                    "采集终端的 IP 地址",
                    "Collector's IP address",
                ),
            ),
            ("note", t(lang, "備考", "备注", "Note")),
        ];
        s.push(Section::Table {
            header: vec![t(lang, "欄", "栏", "Field"), t(lang, "値", "值", "Value")],
            rows: keys
                .iter()
                .map(|(k, label)| {
                    vec![
                        label.clone(),
                        user_fields
                            .get(*k)
                            .cloned()
                            .unwrap_or_else(|| "____________".into()),
                    ]
                })
                .collect(),
        });
        if let Some(cl) = clues {
            s.push(Section::Heading {
                level: 2,
                text: t(lang, "手がかりの比較", "线索比较", "Clues"),
            });
            s.push(Section::Table {
                header: vec![
                    t(lang, "手がかり", "线索", "Clue"),
                    t(lang, "値", "值", "Value"),
                ],
                rows: vec![
                    vec![
                        t(lang, "不可視透かし", "不可见水印", "Invisible watermark"),
                        format!(
                            "{} ({})",
                            cl.watermark_id.clone().unwrap_or_default(),
                            if cl.watermark_in_works {
                                t(lang, "作品データにあり", "作品数据中存在", "in work data")
                            } else {
                                t(
                                    lang,
                                    "作品データになし",
                                    "作品数据中不存在",
                                    "not in work data",
                                )
                            }
                        ),
                    ],
                    vec![
                        t(lang, "時刻証明", "可信时间戳", "Timestamps"),
                        format!(
                            "{} / {}",
                            cl.work_timestamp.clone().unwrap_or_default(),
                            cl.image_signature_time.clone().unwrap_or_default()
                        ),
                    ],
                    vec![
                        t(lang, "素材の履歴", "素材历史", "Ingredients"),
                        cl.ingredients_with_own_signature.to_string(),
                    ],
                    vec![
                        t(lang, "原本", "原图", "Original"),
                        format!(
                            "{} / PDQ {}",
                            cl.original_sha256.clone().unwrap_or_default(),
                            cl.pdq_distance.map(|d| d.to_string()).unwrap_or_default()
                        ),
                    ],
                    vec![
                        t(lang, "告知", "告知", "Notice"),
                        format!(
                            "{} / {} / {}",
                            cl.signer_accounts.join(" "),
                            cl.expected_notice_code.clone().unwrap_or_default(),
                            cl.own_notice_code.clone().unwrap_or_default()
                        ),
                    ],
                ],
            });
        }
        let _ = works;
        s
    }

    fn sections_to_text(sections: &[Section]) -> String {
        let mut out = String::new();
        for s in sections {
            match s {
                Section::Heading { level, text } => {
                    out.push_str(&format!("{} {}\n\n", "#".repeat(*level as usize), text));
                }
                Section::Paragraph(p) => {
                    out.push_str(p);
                    out.push_str("\n\n");
                }
                Section::Table { header, rows } => {
                    out.push_str(&format!("| {} |\n", header.join(" | ")));
                    out.push_str(&format!(
                        "|{}|\n",
                        header.iter().map(|_| "---").collect::<Vec<_>>().join("|")
                    ));
                    for r in rows {
                        out.push_str(&format!("| {} |\n", r.join(" | ")));
                    }
                    out.push('\n');
                }
                Section::Figure { alt, .. } => {
                    out.push_str(&format!("[{alt}]\n\n"));
                }
            }
        }
        out
    }

    /// B-188：`out_dir/evidence-<事件の番号>-<日時>.zip`。
    pub fn export_bundle(
        &self,
        id: &str,
        out_dir: &Path,
        user_fields: &BTreeMap<String, String>,
        works: &[WorkView],
        clues: Option<&Clues>,
    ) -> Result<PathBuf, Event> {
        let cases = Cases::new(self.env);
        let v = cases.case(id)?;
        let stamp = now();
        let stamp_text: String = rfc3339(stamp)
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        let bag_name = format!("evidence-{id}-{stamp_text}");
        let work = self.env.paths.cache_dir().join("bundles").join(&bag_name);
        let _ = std::fs::remove_dir_all(&work);
        let data = work.join("data");
        std::fs::create_dir_all(&data).map_err(|_| sto(6))?;
        let case_dir = self.env.case_dir(id);
        // 事件記録・状況・証拠・申立ての写し
        self.copy_into(&case_dir.join("case.jsonl"), &data, "case.jsonl")?;
        if case_dir.join("case.sig").exists() {
            self.copy_into(&case_dir.join("case.sig"), &data, "case.sig")?;
        }
        for sub in ["status", "evidence", "filings"] {
            if let Ok(rd) = std::fs::read_dir(case_dir.join(sub)) {
                for e in rd.flatten() {
                    if e.path().is_file() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            continue;
                        }
                        self.copy_into(&e.path(), &data, &format!("{sub}/{name}"))?;
                    }
                }
            }
        }
        // 照合した作品データと同封文書の写し
        for r in &v.case.work_refs {
            if let Some(w) = works.iter().find(|w| w.data.id.display == r.work_id) {
                let json = serde_json::to_vec_pretty(&Works::to_json(w)).map_err(|_| sto(6))?;
                self.write_into(&data, &format!("works/{}.json", r.work_id), &json)?;
                if let Some(enc) = &w.data.rights.enclosure_hashes {
                    for (name, sha) in enc {
                        for loc in &w.data.output.locations {
                            let p = Path::new(loc).join(name);
                            if p.exists() {
                                if let Ok(h) = core_hash::sha256::sha256_file(&p) {
                                    if hex(&h) == *sha {
                                        self.copy_into(&p, &data, &format!("enclosure/{name}"))?;
                                    }
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
        // 収集の記録、手順書、Schema、連鎖の先端、ERS
        self.write_into(
            &data,
            "collection.json",
            &serde_json::to_vec_pretty(&v.case.collection).map_err(|_| sto(6))?,
        )?;
        self.write_into(&data, "verify.txt", VERIFY_TEXT.as_bytes())?;
        for sid in ["nrsd.case/1", "nrsd.status/1", "nrsd.work/1"] {
            if let Some(json) = Schema::schema_json(sid) {
                self.write_into(
                    &data,
                    &format!("schemas/{}.json", sid.replace('/', ".")),
                    json.as_bytes(),
                )?;
            }
        }
        let heads = self.env.paths.data_dir().join("chain-heads.json");
        if heads.exists() {
            self.copy_into(&heads, &data, "chain-heads.json")?;
        }
        let mut ers_files: Vec<(String, Vec<u8>)> = Vec::new();
        let mut streams = vec![format!("cases/{id}/case")];
        if let Ok(rd) = std::fs::read_dir(case_dir.join("status")) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().into_owned();
                if let Some(d) = n.strip_suffix(".jsonl") {
                    streams.push(format!("cases/{id}/status/{d}"));
                }
            }
        }
        for s in &streams {
            if let Ok(h) = self.env.chain.head(s) {
                let leaf = core_hash::sha256::sha256_bytes(hex(&h).as_bytes());
                if let Ok(Some(der)) = self.env.timestamps.ers_for(&leaf) {
                    let name = format!("ers/{}.ers", hex(&leaf));
                    self.write_into(&data, &name, &der)?;
                    ers_files.push((name, der));
                }
            }
        }
        if let Some(cl) = clues {
            self.write_into(
                &data,
                "clues.json",
                &serde_json::to_vec_pretty(cl).map_err(|_| sto(6))?,
            )?;
        }
        // 報告書（TXT）
        let lang = self.env.lang;
        let mut sections = self.report_sections(&v, works, user_fields, clues, lang);
        if ers_files.is_empty() {
            sections.push(Section::Paragraph(t(
                lang,
                "束ねた時刻証明（ERS）は未取得。",
                "捆绑的可信时间戳（ERS）尚未取得。",
                "The bundled timestamp (ERS) has not been obtained yet.",
            )));
        }
        self.write_into(
            &data,
            "report.txt",
            Self::sections_to_text(&sections).as_bytes(),
        )?;
        // manifest-sha256.txt（data/ の全ファイル。報告書の PDF は埋め込むため後で足す）
        let mut files: Vec<(String, PathBuf)> = Vec::new();
        collect_files(&data, &data, &mut files)?;
        files.sort();
        let mut manifest = String::new();
        let mut oxum_bytes: u64 = 0;
        for (rel, p) in &files {
            let h = core_hash::sha256::sha256_file(p).map_err(|_| sto(7))?;
            oxum_bytes += std::fs::metadata(p).map_err(|_| sto(7))?.len();
            manifest.push_str(&format!("{}  data/{}\n", hex(&h), rel));
        }
        // 報告書（PDF/A-3u。manifest と ERS を埋め込む）
        let mut embedded = vec![Embedded {
            name: "manifest-sha256.txt".into(),
            mime: "text/plain".into(),
            description: "BagIt payload manifest (SHA-256)".into(),
            association: Association::Data,
            data: manifest.clone().into_bytes(),
        }];
        for (name, der) in &ers_files {
            embedded.push(Embedded {
                name: name.rsplit('/').next().unwrap_or(name).to_string(),
                mime: "application/octet-stream".into(),
                description: "RFC 4998 EvidenceRecord".into(),
                association: Association::Supplement,
                data: der.clone(),
            });
        }
        let date = stamp.date();
        let doc = PdfDocument {
            kind: DocKind::CaseReport,
            title: t(
                lang,
                "証拠一式の報告書",
                "证据包报告",
                "Evidence package report",
            ),
            lang,
            archival: Archival::A3u,
            sections,
            embedded,
            created: (date.year() as u16, date.month() as u8, date.day()),
        };
        let pdf = Krilla.pdf_a(self.fonts, &doc).map_err(|f| {
            tracing::error!(error = %f, "report.pdf");
            eprintln!("report.pdf: {f}");
            Event::new(core_common::error::Category::CAS, 1)
        })?;
        self.write_into(&data, "report.pdf", &pdf)?;
        let h = core_hash::sha256::sha256_bytes(&pdf);
        oxum_bytes += pdf.len() as u64;
        manifest.push_str(&format!("{}  data/report.pdf\n", hex(&h)));
        let count = files.len() + 1;
        // bag の印
        let bagit = "BagIt-Version: 1.0\nTag-File-Character-Encoding: UTF-8\n";
        let handle = v.case.collection.collector_handle.clone();
        let bag_info = format!(
            "Bagging-Date: {}\nBag-Software-Agent: {APP_NAME}/{}\nPayload-Oxum: {oxum_bytes}.{count}\nExternal-Identifier: {id}\nSource-Organization: {handle}\n",
            date, self.env.app_version
        );
        std::fs::write(work.join("bagit.txt"), bagit).map_err(|_| sto(6))?;
        std::fs::write(work.join("bag-info.txt"), &bag_info).map_err(|_| sto(6))?;
        std::fs::write(work.join("manifest-sha256.txt"), &manifest).map_err(|_| sto(6))?;
        let tag = format!(
            "{}  bagit.txt\n{}  bag-info.txt\n{}  manifest-sha256.txt\n",
            sha256_hex(bagit.as_bytes()),
            sha256_hex(bag_info.as_bytes()),
            sha256_hex(manifest.as_bytes())
        );
        std::fs::write(work.join("tagmanifest-sha256.txt"), &tag).map_err(|_| sto(6))?;
        // ZIP（中は bag のフォルダー1つ。RFC 8493 の 4）
        let mut sources: Vec<(String, PathBuf)> = Vec::new();
        let mut all: Vec<(String, PathBuf)> = Vec::new();
        collect_files(&work, &work, &mut all)?;
        all.sort();
        for (rel, p) in all {
            sources.push((format!("{bag_name}/{rel}"), p));
        }
        std::fs::create_dir_all(out_dir).map_err(|_| sto(6))?;
        let dest = out_dir.join(format!("{bag_name}.zip"));
        zip_write_paths(
            &dest,
            &sources,
            ZipLimits {
                max_entries: 10_000,
                max_total_bytes: EVIDENCE_LIMIT + 64 * 1024 * 1024,
            },
        )?;
        let _ = std::fs::remove_dir_all(&work);
        Ok(dest)
    }
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), Event> {
    for e in std::fs::read_dir(dir).map_err(|_| sto(7))?.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_files(root, &p, out)?;
        } else {
            let rel = p
                .strip_prefix(root)
                .map_err(|_| sto(7))?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, p));
        }
    }
    Ok(())
}
