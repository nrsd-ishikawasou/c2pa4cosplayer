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
use core_sign::works::{WorkSource, Works};
use core_store::archive::{zip_write_paths, ZipLimits};
use core_store::schema::Schema;

use crate::cases::{CaseView, Cases};
use crate::matcher::Clues;
use crate::model::*;
use crate::{now, rfc3339, sto, CaseEnv, APP_NAME, EVIDENCE_LIMIT};
use core_common::hash::{hex, sha256};

pub struct Bundle<'a> {
    pub env: &'a CaseEnv,
    pub fonts: &'a Fonts,
}

/// 報告書の文（第10章 5 の定型の文の鍵 `core.case.report.<名>`。段1設計 決め25）。
fn t(lang: Lang, name: &str) -> String {
    core_common::text::text(&format!("core.case.report.{name}"), &BTreeMap::new(), lang)
}

/// 手がかりの比較の表（第2章 4.4 の5つ）。事件の報告書と単独の報告（`clue_report`）が同じ表を使う（段1設計 決め47）。
pub fn clue_sections(cl: &Clues, lang: Lang) -> Vec<Section> {
    let mut notice = format!(
        "{} / {} / {}",
        cl.signer_accounts.join(" "),
        cl.expected_notice_code.clone().unwrap_or_default(),
        cl.own_notice_code.clone().unwrap_or_default()
    );
    // 似た名前の別の署名者の注意（第2章 4。決め46）
    if cl.similar_handle {
        notice.push_str(" / ");
        notice.push_str(&t(lang, "similar_handle"));
    }
    vec![
        Section::Heading {
            level: 2,
            text: t(lang, "clues"),
        },
        Section::Table {
            header: vec![t(lang, "col_clue"), t(lang, "col_value")],
            rows: vec![
                vec![
                    t(lang, "clue_watermark"),
                    format!(
                        "{} ({})",
                        cl.watermark_id.clone().unwrap_or_default(),
                        if cl.watermark_in_works {
                            t(lang, "in_work_data")
                        } else {
                            t(lang, "not_in_work_data")
                        }
                    ),
                ],
                vec![
                    t(lang, "clue_timestamps"),
                    format!(
                        "{} / {}",
                        cl.work_timestamp.clone().unwrap_or_default(),
                        cl.image_signature_time.clone().unwrap_or_default()
                    ),
                ],
                vec![
                    t(lang, "clue_ingredients"),
                    t(
                        lang,
                        if cl.ingredients_with_own_signature {
                            "own_ingredient_yes"
                        } else {
                            "own_ingredient_no"
                        },
                    ),
                ],
                vec![
                    t(lang, "clue_original"),
                    format!(
                        "{} / PDQ {}",
                        cl.original_sha256.clone().unwrap_or_default(),
                        if cl.pdq_unusable {
                            // 第3章 6 の画質の点（段1設計 決め37）
                            t(lang, "pdq_unusable")
                        } else {
                            cl.pdq_distance.map(|d| d.to_string()).unwrap_or_default()
                        }
                    ),
                ],
                vec![t(lang, "clue_notice"), notice],
            ],
        },
    ]
}

/// 手がかりの一覧を単独で取り出す時の報告（第2章 4.4「第6章 3.4 の報告書（TXT・PDF/A-3u）に合わせる」）：題、判定しない
/// 旨、手がかりの表。戻りは PDF の節と、同じ節の TXT（段1設計 決め47）。
pub fn clue_report(cl: &Clues, lang: Lang) -> (Vec<Section>, String) {
    let mut sections = vec![
        Section::Heading {
            level: 1,
            text: t(lang, "clues_title"),
        },
        Section::Paragraph(t(lang, "clues_no_judgement")),
    ];
    sections.extend(clue_sections(cl, lang));
    let text = Bundle::sections_to_text(&sections);
    (sections, text)
}

/// 抵触の候補の文（第5章 2.3 の3つの候補。画面 G-16 と共通の鍵 `core.case.violation.<名>`。許可範囲外の公開で A1 を
/// 許している時は、範囲内かを確かめる案内つきの鍵。段1設計 決め56）。
pub fn violation_text(lang: Lang, v: &Violation) -> String {
    let name = match v {
        Violation::OutOfScopePublication { a1_check: false } => "out_of_scope_publication",
        Violation::OutOfScopePublication { a1_check: true } => "out_of_scope_publication_a1",
        Violation::CommercialUse => "commercial_use",
        Violation::RemovedProvenance => "removed_provenance",
    };
    core_common::text::text(
        &format!("core.case.violation.{name}"),
        &BTreeMap::new(),
        lang,
    )
}

/// 文の並べ（英は「, 」、日中は「、」）。
fn list(lang: Lang, items: &[String]) -> String {
    items.join(if lang == Lang::En { ", " } else { "、" })
}

/// 種類の値の文言（第10章 5。画面と共通の鍵 `<系統>.<serde の名>`。段1設計 決め45）。
fn word<T: serde::Serialize>(lang: Lang, family: &str, v: &T) -> String {
    let name = serde_json::to_value(v)
        .ok()
        .and_then(|x| x.as_str().map(str::to_string))
        .unwrap_or_default();
    core_common::text::text(&format!("{family}.{name}"), &BTreeMap::new(), lang)
}

/// 検証の手順書の行の部品：言語に依らない字句（コマンド等）か、日・中・英を「 / 」で並べる文言の鍵
/// （`core.case.verify.<名>`。段1設計 決め25）。
enum V {
    Lit(&'static str),
    Key(&'static str),
}

/// 検証の手順書（第6章 3.4。日・中・英を1つのファイルに並べる）。
const VERIFY_LINES: &[&[V]] = &[
    &[V::Lit("# "), V::Key("title")],
    &[],
    &[V::Lit("## 1. "), V::Key("hashes")],
    &[V::Lit("- Linux: sha256sum -c manifest-sha256.txt")],
    &[V::Lit("- macOS: shasum -a 256 -c manifest-sha256.txt")],
    &[
        V::Lit("- Windows: certutil -hashfile <file> SHA256 （"),
        V::Key("windows_compare"),
        V::Lit("）"),
    ],
    &[],
    &[V::Lit("## 2. "), V::Key("timestamps")],
    &[V::Lit("- "), V::Key("ts_decode")],
    &[V::Lit("- "), V::Key("ts_data")],
    &[
        V::Lit("- openssl ts -verify -data data.txt -in response.tsr -token_in -CAfile <TSA root PEM> （"),
        V::Key("ts_token_in"),
        V::Lit("）"),
    ],
    &[
        V::Lit("- openssl ts -reply -in response.tsr -text （"),
        V::Key("ts_gentime"),
        V::Lit("）"),
    ],
    &[],
    &[V::Lit("## 3. "), V::Key("chain")],
    &[V::Lit("- "), V::Key("chain_rows")],
    &[V::Lit("- "), V::Key("chain_sig")],
    &[V::Lit("- case.sig / <device>.sig "), V::Key("chain_heads")],
    &[],
    &[V::Lit("## 4. "), V::Key("schema")],
    &[
        V::Lit("- "),
        V::Key("schema_validate"),
        V::Lit(" — check-jsonschema --schemafile schemas/nrsd.case.1.json <body.json>"),
    ],
    &[],
    &[V::Lit("## 5. ERS (RFC 4998) / EvidenceRecord")],
    &[
        V::Lit("- "),
        V::Key("ers_desc"),
        V::Lit(" — openssl asn1parse -inform DER -in <file>"),
    ],
    // 段1設計 決め53：根を求めて時刻証明を確かめる段（core-sign の決め61 で刻印は根そのもの）
    &[V::Lit("- "), V::Key("ers_root")],
    &[
        V::Lit("- dd if=<file> of=tst.der bs=1 skip=<offset> count=<hl+l> （"),
        V::Key("ers_tst"),
        V::Lit("）"),
    ],
    &[V::Lit(
        "- openssl ts -verify -token_in -in tst.der -digest <root hex> -CAfile <TSA root PEM>",
    )],
    &[V::Lit("- "), V::Key("ers_renewal")],
    &[],
    // 段1設計 決め52：WACZ の2つの署名（signedData は Webrecorder の道具、identitySignature は 2・3 と同じ一般の道具）
    &[V::Lit("## 6. WACZ (evidence/*.wacz)")],
    &[
        V::Lit("- "),
        V::Key("wacz_replay"),
        V::Lit(" — https://replayweb.page/"),
    ],
    &[V::Lit("- "), V::Key("wacz_identity")],
    &[V::Lit("- "), V::Key("wacz_time")],
    &[
        V::Lit("- "),
        V::Key("wacz_hashes"),
        V::Lit(" — wacz validate -f <file.wacz>"),
    ],
];

/// 手順書の本文（行ごとに部品をつなぎ、文言の鍵は日・中・英を「 / 」で並べる）。
pub(crate) fn verify_text() -> String {
    let none = BTreeMap::new();
    let mut out = String::new();
    for line in VERIFY_LINES {
        for part in *line {
            match part {
                V::Lit(s) => out.push_str(s),
                V::Key(k) => {
                    let key = format!("core.case.verify.{k}");
                    let texts: Vec<String> = [Lang::Ja, Lang::ZhHans, Lang::En]
                        .into_iter()
                        .map(|l| core_common::text::text(&key, &none, l))
                        .collect();
                    out.push_str(&texts.join(" / "));
                }
            }
        }
        out.push('\n');
    }
    out
}

/// 行の時計の記録のずれ（第1章 10.7。段1設計 決め34）をミリ秒で。
fn skew_ms(c: &core_common::clock::ClockStamp) -> Option<i64> {
    c.skew.map(|d| d.whole_milliseconds() as i64)
}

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
        user_fields: &BTreeMap<String, String>,
        clues: Option<&Clues>,
        lang: Lang,
    ) -> Vec<Section> {
        let c = &v.case;
        let mut s = vec![Section::Heading {
            level: 1,
            text: t(lang, "title"),
        }];
        let ts = v
            .status
            .iter()
            .find(|s| s.row.kind == StatusKind::Timestamped && s.row.memo.is_none());
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "registration"),
        });
        // 時計のずれ（第6章 2.5、第1章 10.7）：事件記録の行と、時刻証明の行の時計の記録から（段1設計 決め34）
        let skew_text = |ms: Option<i64>| {
            ms.map(|m| format!("{m:+} ms"))
                .unwrap_or_else(|| t(lang, "unknown"))
        };
        s.push(Section::Table {
            header: vec![t(lang, "col_item"), t(lang, "col_value")],
            rows: vec![
                vec![t(lang, "case_number"), c.case_id.clone()],
                vec![t(lang, "url_as_entered"), c.url.clone()],
                vec![t(lang, "url_canonical"), c.url_normalized.clone()],
                vec![
                    t(lang, "final_url"),
                    c.final_url.clone().unwrap_or_default(),
                ],
                vec![
                    t(lang, "platform"),
                    c.platform
                        .clone()
                        .unwrap_or_else(|| t(lang, "general_site")),
                ],
                vec![t(lang, "registered_at"), rfc3339(v.clock.wall)],
                vec![
                    t(lang, "clock_skew"),
                    format!(
                        "{} / {}",
                        skew_text(skew_ms(&v.clock)),
                        skew_text(ts.and_then(|s| skew_ms(&s.clock)))
                    ),
                ],
                vec![
                    t(lang, "timestamp"),
                    ts.map(|s| {
                        s.row
                            .timestamps
                            .iter()
                            .map(|t| format!("{} {}", t.tsa_id, t.gen_time))
                            .collect::<Vec<_>>()
                            .join("; ")
                    })
                    .unwrap_or_else(|| t(lang, "timestamp_pending")),
                ],
                vec![
                    t(lang, "page_capture"),
                    word(lang, "fetch_outcome", &c.fetch_outcome),
                ],
                vec![t(lang, "signer"), c.signer.notice_code.clone()],
            ],
        });
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "items_to_show"),
        });
        let work_lines: Vec<String> = c
            .work_refs
            .iter()
            .map(|w| {
                format!(
                    "{} ({}{})",
                    w.work_id,
                    word(lang, "match_level", &w.level),
                    w.pdq_distance
                        .map(|d| format!(", PDQ {d}"))
                        .unwrap_or_default()
                )
            })
            .collect();
        s.push(Section::Table {
            header: vec![
                t(lang, "col_no"),
                t(lang, "col_matter"),
                t(lang, "col_kept"),
            ],
            rows: vec![
                vec![
                    "①".into(),
                    t(lang, "item_own_work"),
                    if work_lines.is_empty() {
                        t(lang, "no_match")
                    } else {
                        format!("works/: {}", work_lines.join(", "))
                    },
                ],
                vec![
                    "②".into(),
                    t(lang, "item_when_where"),
                    format!(
                        "evidence/ ({} {}), collection.json",
                        c.evidence.len(),
                        t(lang, "files_unit")
                    ),
                ],
                vec![
                    "③".into(),
                    t(lang, "item_same_image"),
                    word(lang, "match_level", &c.match_level),
                ],
                vec![
                    "④".into(),
                    t(lang, "item_who_where"),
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
                    t(lang, "item_out_of_scope"),
                    format!(
                        "{} / {}",
                        c.rights_ref
                            .as_ref()
                            .map(|r| r.scope_id.clone())
                            .unwrap_or_default(),
                        list(
                            lang,
                            &c.violations
                                .iter()
                                .map(|v| violation_text(lang, v))
                                .collect::<Vec<_>>()
                        )
                    ),
                ],
            ],
        });
        if let Some(w) = c.whois.as_ref() {
            if let Some(d) = &w.domain_rdap {
                s.push(Section::Paragraph(format!(
                    "{}: {} / {} / {} / {}",
                    t(lang, "domain_registration"),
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
            text: t(lang, "evidence_files"),
        });
        s.push(Section::Table {
            header: vec![
                t(lang, "col_file"),
                t(lang, "col_kind"),
                "SHA-256".into(),
                t(lang, "col_provenance"),
            ],
            rows: c
                .evidence
                .iter()
                .map(|e| {
                    vec![
                        e.file_name(),
                        word(lang, "evidence", &e.kind),
                        e.sha256.clone(),
                        word(lang, "evidence_provenance", &e.provenance),
                    ]
                })
                .collect(),
        });
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "status_history"),
        });
        s.push(Section::Table {
            header: vec![
                t(lang, "col_at"),
                t(lang, "col_status"),
                t(lang, "col_device"),
            ],
            rows: v
                .status
                .iter()
                .map(|e| {
                    vec![
                        e.row.at.clone(),
                        word(lang, "status", &e.row.kind),
                        e.device.clone(),
                    ]
                })
                .collect(),
        });
        s.push(Section::Heading {
            level: 2,
            text: t(lang, "user_fields"),
        });
        let keys = [
            ("name", t(lang, "field_name")),
            ("collector_ip", t(lang, "field_collector_ip")),
            ("note", t(lang, "field_note")),
        ];
        s.push(Section::Table {
            header: vec![t(lang, "col_field"), t(lang, "col_value")],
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
            s.extend(clue_sections(cl, lang));
        }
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
    pub fn export_bundle<W: WorkSource + ?Sized>(
        &self,
        id: &str,
        out_dir: &Path,
        user_fields: &BTreeMap<String, String>,
        works: &W,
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
        // 事件記録・状況・証拠・申立ての写し。流れ（`.jsonl` と `.sig` の組）は流れの錠の下で最後の改行まで写し、写した
        // 物の先端を持つ（段1設計 決め42。流れは末尾に足す形なので、錠の外で写すと書いている途中の行が入る）
        let mut tips: BTreeMap<String, core_common::Hash> = BTreeMap::new();
        let case_stream = format!("cases/{id}/case");
        let tip = self
            .env
            .chain
            .copy_stream(&case_stream, &data, "case")?
            .ok_or_else(|| sto(7))?;
        tips.insert(case_stream.clone(), tip);
        for sub in ["status", "evidence", "filings"] {
            if let Ok(rd) = std::fs::read_dir(case_dir.join(sub)) {
                for e in rd.flatten() {
                    if e.path().is_file() {
                        let name = e.file_name().to_string_lossy().into_owned();
                        if name.starts_with('.') {
                            continue;
                        }
                        if let Some(stem) = name.strip_suffix(".jsonl") {
                            let s = format!("cases/{id}/{sub}/{stem}");
                            let rel = format!("{sub}/{stem}");
                            if let Some(h) = self.env.chain.copy_stream(&s, &data, &rel)? {
                                tips.insert(s, h);
                            }
                            continue;
                        }
                        // 流れの `.sig` は流れと組で写した
                        if let Some(stem) = name.strip_suffix(".sig") {
                            if e.path().with_file_name(format!("{stem}.jsonl")).is_file() {
                                continue;
                            }
                        }
                        self.copy_into(&e.path(), &data, &format!("{sub}/{name}"))?;
                    }
                }
            }
        }
        // 照合した作品データと同封文書の写し
        for r in &v.case.work_refs {
            // 事件の作品を1件ずつ引く（段1設計 決め43 (d)）
            if let Some(w) = works.work(&r.work_id) {
                let json = serde_json::to_vec_pretty(&Works::to_json(&w)).map_err(|_| sto(6))?;
                self.write_into(&data, &format!("works/{}.json", r.work_id), &json)?;
                if let Some(enc) = &w.data.rights.enclosure_hashes {
                    // 出力の場所は訂正の後（訂正版を作った場所も。第3章 7.2。段1設計 決め44）
                    let locations = core_sign::works::output_locations(&w);
                    for (name, sha) in enc {
                        for loc in &locations {
                            let p = Path::new(loc).join(name);
                            if p.exists() {
                                if let Ok(h) = core_common::hash::sha256_file(&p) {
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
        // 収集の記録、手順書、Schema、連鎖の先端、ERS。収集の記録には行の時計のずれを添える（第6章 2.5。段1設計 決め34）
        let mut collection = serde_json::to_value(&v.case.collection).map_err(|_| sto(6))?;
        let ts_row = v
            .status
            .iter()
            .find(|s| s.row.kind == StatusKind::Timestamped && s.row.memo.is_none());
        collection["clock_skew"] = serde_json::json!({
            "case_row_ms": skew_ms(&v.clock),
            "timestamped_row_ms": ts_row.and_then(|s| skew_ms(&s.clock)),
        });
        self.write_into(
            &data,
            "collection.json",
            &serde_json::to_vec_pretty(&collection).map_err(|_| sto(6))?,
        )?;
        self.write_into(&data, "verify.txt", verify_text().as_bytes())?;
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
        // 読めない・確かめに通らない ERS（台帳 TSA-003）は「未取得」と分けて報告書に書く（段1設計 決め49 (b)）
        let mut ers_failed = false;
        // ERS は事件の記録と状況の流れの、写した物の先端で探す（段1設計 決め42。`chain.head` を別に読むと、間に足された
        // 行の先端になり、束の `.jsonl` の末尾と合わない）
        let status_prefix = format!("cases/{id}/status/");
        for (s, h) in &tips {
            if *s != case_stream && !s.starts_with(&status_prefix) {
                continue;
            }
            let leaf = core_common::hash::sha256(hex(h).as_bytes());
            match self.env.timestamps.ers_for(&leaf) {
                Ok(Some(der)) => {
                    let name = format!("ers/{}.ers", hex(&leaf));
                    self.write_into(&data, &name, &der)?;
                    ers_files.push((name, der));
                }
                Ok(None) => {}
                Err(_) => ers_failed = true,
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
        let mut sections = self.report_sections(&v, user_fields, clues, lang);
        if ers_failed {
            sections.push(Section::Paragraph(t(lang, "ers_failed")));
        } else if ers_files.is_empty() {
            sections.push(Section::Paragraph(t(lang, "ers_missing")));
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
            let h = core_common::hash::sha256_file(p).map_err(|_| sto(7))?;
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
            title: t(lang, "title"),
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
        let h = core_common::hash::sha256(&pdf);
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
            hex(&sha256(bagit.as_bytes())),
            hex(&sha256(bag_info.as_bytes())),
            hex(&sha256(manifest.as_bytes()))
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
