// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! OpenACR（GSA。schema openacr-0.1.0、catalog 2.4-edition-wcag-2.1-508-en）の形の確かめと HTML（第10章 2.7、第8章 3.3）。
//! WCAG 2.2 で加わった達成基準は同じ形の追加の表（`openacr-wcag22.yaml`）。`wcag-catalog.yaml` に番号・名前・水準を持つ。

use std::collections::BTreeMap;

use serde_json::Value;

use crate::html::esc;
use crate::sources::Sources;
use crate::Result;

pub const LEVELS: [&str; 5] = [
    "supports",
    "partially-supports",
    "does-not-support",
    "not-applicable",
    "not-evaluated",
];
pub const CHAPTERS: [&str; 3] = [
    "success_criteria_level_a",
    "success_criteria_level_aa",
    "success_criteria_level_aaa",
];

#[derive(Clone, Debug)]
pub struct CatalogRow {
    pub num: String,
    pub handle: String,
    pub level: String,
    pub added_in: Option<String>,
    pub removed_in: Option<String>,
}

pub fn catalog(src: &Sources) -> Result<Vec<CatalogRow>> {
    let rows = src.catalog["criteria"]
        .as_sequence_like()
        .ok_or("wcag-catalog.yaml: criteria")?;
    let mut out = Vec::new();
    for r in rows {
        out.push(CatalogRow {
            num: r["num"]
                .as_str()
                .ok_or("wcag-catalog.yaml: num")?
                .to_string(),
            handle: r["handle"]
                .as_str()
                .ok_or("wcag-catalog.yaml: handle")?
                .to_string(),
            level: r["level"]
                .as_str()
                .ok_or("wcag-catalog.yaml: level")?
                .to_string(),
            added_in: r["added_in"].as_str().map(str::to_string),
            removed_in: r["removed_in"].as_str().map(str::to_string),
        });
    }
    Ok(out)
}

trait SeqLike {
    fn as_sequence_like(&self) -> Option<&Vec<Value>>;
}
impl SeqLike for Value {
    fn as_sequence_like(&self) -> Option<&Vec<Value>> {
        self.as_array()
    }
}

fn chapter_of_level(level: &str) -> &'static str {
    match level {
        "A" => CHAPTERS[0],
        "AA" => CHAPTERS[1],
        _ => CHAPTERS[2],
    }
}

/// 下書きか：2つの原稿のどちらかに未評価の印（not-evaluated）がある。原稿が名乗る目録（GSA の
/// `2.4-edition-wcag-2.1-508-en` の terms）は not-evaluated を WCAG 2.x の AAA にだけ許し、仕様（第10章 2.7 の1行目）の
/// 判定は3つなので、印は受け入れの試験（試験の設計書 第3章 6〜8）がまだ判定していない事を示す下書きの印（P-6 の段1設計 決め24）。
pub fn is_draft(src: &Sources) -> bool {
    [&src.openacr, &src.openacr22].iter().any(|doc| {
        doc["chapters"].as_object().is_some_and(|chapters| {
            chapters.values().any(|body| {
                body["criteria"].as_array().is_some_and(|crit| {
                    crit.iter().any(|c| {
                        c["components"].as_array().is_some_and(|comps| {
                            comps
                                .iter()
                                .any(|comp| comp["adherence"]["level"] == "not-evaluated")
                        })
                    })
                })
            })
        })
    })
}

/// GSA の OpenACR の公式の形（GSA/openacr の `schema/openacr-0.1.0.json` の写し。CC0-1.0。P-6 の段1設計 決め26）。
const SCHEMA: &str = include_str!("../openacr-0.1.0.json");

/// 形の確かめ：公式の形（schema）、必須の欄、章の名前、level の語、番号が目録にあり章が水準に合うこと、目録の全件が1回ずつ現れること（2.1 の表は 2.2 で足した物を含まず、追加の表は足した物だけ）。
pub fn validate(src: &Sources) -> Result<Vec<String>> {
    let mut errs = Vec::new();
    let cat = catalog(src)?;
    let by_num: BTreeMap<&str, &CatalogRow> = cat.iter().map(|r| (r.num.as_str(), r)).collect();
    let schema: Value =
        serde_json::from_str(SCHEMA).map_err(|e| format!("openacr-0.1.0.json: {e}"))?;
    let schema = jsonschema::options()
        .build(&schema)
        .map_err(|e| format!("openacr-0.1.0.json: {e}"))?;
    for (name, doc, added) in [
        ("openacr.yaml", &src.openacr, false),
        ("openacr-wcag22.yaml", &src.openacr22, true),
    ] {
        for e in schema.iter_errors(doc) {
            errs.push(format!("{name}: schema: {} {e}", e.instance_path()));
        }
        for k in ["title", "product", "author"] {
            if doc.get(k).is_none() {
                errs.push(format!("{name}: missing {k}"));
            }
        }
        if doc["product"]["name"].as_str().is_none() {
            errs.push(format!("{name}: product.name"));
        }
        if doc["author"]["email"].as_str().is_none() {
            errs.push(format!(
                "{name}: author.email (required by the schema's contact)"
            ));
        }
        if !added && doc["catalog"].as_str() != Some("2.4-edition-wcag-2.1-508-en") {
            errs.push(format!(
                "{name}: catalog must be 2.4-edition-wcag-2.1-508-en"
            ));
        }
        if doc["version"].as_u64().is_none() {
            errs.push(format!("{name}: version must be an integer"));
        }
        let Some(chapters) = doc["chapters"].as_object() else {
            errs.push(format!("{name}: chapters"));
            continue;
        };
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        for (ch, body) in chapters {
            if !CHAPTERS.contains(&ch.as_str()) {
                errs.push(format!("{name}: unknown chapter {ch}"));
                continue;
            }
            let Some(crit) = body["criteria"].as_array() else {
                errs.push(format!("{name}: {ch}.criteria"));
                continue;
            };
            for c in crit {
                let Some(num) = c["num"].as_str() else {
                    errs.push(format!("{name}: {ch}: a criterion without num"));
                    continue;
                };
                *seen.entry(num.to_string()).or_default() += 1;
                match by_num.get(num) {
                    None => errs.push(format!("{name}: {num} is not in wcag-catalog.yaml")),
                    Some(row) => {
                        if chapter_of_level(&row.level) != ch {
                            errs.push(format!(
                                "{name}: {num} is level {} but listed under {ch}",
                                row.level
                            ));
                        }
                        if row.added_in.is_some() != added {
                            errs.push(format!(
                                "{name}: {num} belongs to the other table (added_in)"
                            ));
                        }
                    }
                }
                let Some(comps) = c["components"].as_array() else {
                    errs.push(format!("{name}: {num}: components"));
                    continue;
                };
                if comps.is_empty() {
                    errs.push(format!("{name}: {num}: no component"));
                }
                for comp in comps {
                    if comp["name"].as_str() != Some("software") {
                        errs.push(format!("{name}: {num}: component name must be software"));
                    }
                    match comp["adherence"]["level"].as_str() {
                        Some(l) if LEVELS.contains(&l) => {}
                        Some(l) => errs.push(format!("{name}: {num}: unknown level {l}")),
                        None => errs.push(format!("{name}: {num}: adherence.level")),
                    }
                    if comp["adherence"]["notes"]
                        .as_str()
                        .map(str::trim)
                        .unwrap_or("")
                        .is_empty()
                    {
                        errs.push(format!(
                            "{name}: {num}: notes must say how it was measured or why not"
                        ));
                    }
                }
            }
        }
        for row in &cat {
            if row.added_in.is_some() != added {
                continue;
            }
            match seen.get(&row.num) {
                Some(1) => {}
                Some(n) => errs.push(format!("{name}: {} appears {n} times", row.num)),
                None => errs.push(format!("{name}: {} ({}) is missing", row.num, row.handle)),
            }
        }
    }
    Ok(errs)
}

/// 1つの表（章ごとに h2 と表）。
pub fn render_tables(src: &Sources, lang: &str, doc: &Value, added: bool) -> Result<String> {
    let cat = catalog(src)?;
    let by_num: BTreeMap<&str, &CatalogRow> = cat.iter().map(|r| (r.num.as_str(), r)).collect();
    let s = |k: &str| src.string(k, lang);
    let mut out = String::new();
    for ch in CHAPTERS {
        let Some(body) = doc["chapters"].get(ch) else {
            continue;
        };
        let Some(crit) = body["criteria"].as_array() else {
            continue;
        };
        if crit.is_empty() {
            continue;
        }
        out.push_str(&format!("<h2>{}</h2>\n", esc(&s(&format!("a11y.{ch}")))));
        if let Some(n) = body["notes"].as_str() {
            out.push_str(&format!("<p>{}</p>\n", esc(n)));
        }
        let head = vec![
            s("a11y.col.num"),
            s("a11y.col.name"),
            s("a11y.col.level"),
            s("a11y.col.notes"),
        ];
        let mut rows = Vec::new();
        for c in crit {
            let num = c["num"].as_str().unwrap_or("");
            let row = by_num.get(num);
            let handle = row.map(|r| r.handle.as_str()).unwrap_or("");
            let comp = &c["components"][0]["adherence"];
            let level = comp["level"].as_str().unwrap_or("");
            let mut note = esc(comp["notes"].as_str().unwrap_or(""));
            if let Some(r) = row {
                if let Some(v) = &r.removed_in {
                    note = format!("{} {}", esc(&s("a11y.removed").replace("{v}", v)), note);
                }
            }
            rows.push(vec![
                format!("<span lang=\"en\">{}</span>", esc(num)),
                format!("<span lang=\"en\">{}</span>", esc(handle)),
                format!(
                    "<span class=\"level level-{}\">{}</span>",
                    esc(level),
                    esc(&s(&format!("a11y.level.{level}")))
                ),
                format!("<span lang=\"en\">{note}</span>"),
            ]);
        }
        out.push_str(&crate::html::table(&head, &rows));
    }
    if added {
        out.push_str(&format!("<p>{}</p>\n", esc(&s("a11y.wcag22_note"))));
    }
    Ok(out)
}
