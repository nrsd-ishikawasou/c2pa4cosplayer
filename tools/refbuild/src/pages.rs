// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 頁の組み立て（第8章 3.3 の頁の構成）。言語ごとに index・verify・rights/・terms/・accessibility・security・notices・extension-privacy。
//! 言語に依らない：`/`・`/rights/` の転送、`404.html`、`CNAME`、`.nojekyll`、`.well-known/security.txt`、`schema/`、`ns/odrl/`、`verify-sha256.txt`。

use std::collections::BTreeMap;

use serde_json::Value;

use crate::html::{esc, markdown, page, redirect, table, Page};
use crate::sources::Sources;
use crate::{openacr, sha256_hex, Output, Result, BASE_URL, DOMAIN, LANGS};

fn put(out: &mut Output, path: &str, text: String) {
    out.insert(path.to_string(), text.into_bytes());
}

pub fn render_all(src: &Sources, out: &mut Output) -> Result<()> {
    let a11y_errs = openacr::validate(src)?;
    if !a11y_errs.is_empty() {
        return Err(format!("OpenACR: {}", a11y_errs.join("; ")));
    }
    for lang in LANGS {
        put(out, &format!("{lang}/index.html"), index(src, lang)?);
        put(out, &format!("{lang}/verify.html"), verify(src, lang)?);
        put(
            out,
            &format!("{lang}/rights/index.html"),
            rights_index(src, lang)?,
        );
        for c in countries(src) {
            put(
                out,
                &format!("{lang}/rights/{c}.html"),
                rights_country(src, lang, &c)?,
            );
        }
        let v = &src.terms_meta.version;
        put(out, &format!("{lang}/terms/{v}.html"), terms(src, lang)?);
        put(
            out,
            &format!("{lang}/terms/index.html"),
            terms_index(src, lang)?,
        );
        put(
            out,
            &format!("{lang}/accessibility.html"),
            accessibility(src, lang)?,
        );
        put(out, &format!("{lang}/security.html"), security(src, lang)?);
        put(out, &format!("{lang}/notices.html"), notices(src, lang)?);
        put(
            out,
            &format!("{lang}/extension-privacy.html"),
            extension_privacy(src, lang)?,
        );
    }
    put(out, "index.html", redirect("/en/", "c2pa4cosplayer"));
    put(
        out,
        "rights/index.html",
        redirect("/en/rights/", "Rights information by country"),
    );
    put(out, "404.html", not_found(src));
    put(out, "CNAME", format!("{DOMAIN}\n"));
    put(out, ".nojekyll", String::new());
    put(out, ".well-known/security.txt", security_file(src));
    schemas(src, out);
    put(out, "ns/odrl/index.html", odrl_ns(src)?);
    put(out, "ns/odrl/context.jsonld", odrl_context());
    // 機械が読む profile（00_RIGHTS.json の odrl:profile が指す。core-rights の段1設計 決め22）
    put(out, "ns/odrl/profile.ttl", src.odrl_profile.clone());
    // 「確かめる」頁のハッシュ（第8章 3.3。README は tools/readme_dist.py、参照情報は minimum-version.yaml に写す）
    let mut sums = String::new();
    for lang in LANGS {
        let b = &out[&format!("{lang}/verify.html")];
        sums.push_str(&format!("{}  {lang}/verify.html\n", sha256_hex(b)));
    }
    put(out, "verify-sha256.txt", sums);
    Ok(())
}

fn simple(src: &Sources, lang: &str, name: &str, rel: &str, extra_body: String) -> Result<String> {
    let doc = src.page(name, lang)?;
    let title = doc
        .front
        .get("title")
        .cloned()
        .unwrap_or_else(|| name.to_string());
    let mut body = markdown(&doc.body);
    body.push_str(&extra_body);
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some(rel),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn index(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let mut extra = String::new();
    extra.push_str(&format!(
        "<h2>{}</h2>\n",
        esc(&s("index.reference_heading"))
    ));
    extra.push_str(&format!("<p>{}</p>\n", esc(&reference_line(src, lang))));
    let doc = src.page("index", lang)?;
    let title = doc.front.get("title").cloned().unwrap_or_default();
    let mut body = markdown(&doc.body);
    body.push_str(&extra);
    Ok(page(
        src,
        &Page {
            lang,
            rel: None,
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

/// 参照情報の版と更新日（`site/reference/latest.json`。無ければ「まだ無い」）。第8章 3.3。
fn reference_line(src: &Sources, lang: &str) -> String {
    match &src.latest {
        Some(v) => {
            let ver = v["version"]
                .as_u64()
                .map(|n| n.to_string())
                .unwrap_or_default();
            let date = v["issued_at"].as_str().unwrap_or("");
            src.string("index.reference_version", lang)
                .replace("{version}", &ver)
                .replace("{date}", date)
        }
        None => src.string("index.reference_none", lang),
    }
}

/// 「確かめる」頁：HTML と自前の JavaScript を1ファイルに。文言と許可範囲の文言を埋め込む（保存して手元で開いても動く）。
fn verify(src: &Sources, lang: &str) -> Result<String> {
    let doc = src.page("verify", lang)?;
    let title = doc.front.get("title").cloned().unwrap_or_default();
    let s = |k: &str| src.string(k, lang);
    let mut strings: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in &src.strings {
        if k.starts_with("verify.") || k.starts_with("deed.") {
            strings.insert(k.clone(), v.get(lang).to_string());
        }
    }
    let cfg = serde_json::json!({
        "lang": lang,
        "strings": strings,
        "scopeMd": src.scope_md[lang],
    });
    let cfg_json = serde_json::to_string(&cfg)
        .map_err(|e| e.to_string())?
        .replace("</", "<\\/");
    let body = format!(
        "{intro}\n<section id=\"tool\" aria-labelledby=\"tool-h\">\n<h2 id=\"tool-h\">{tool}</h2>\n<p class=\"note\">{stateless}</p>\n<div id=\"drop\" class=\"drop\" tabindex=\"0\" role=\"group\" aria-labelledby=\"drop-h\">\n<p id=\"drop-h\">{drop}</p>\n<p><label>{choose_image} <input id=\"image\" type=\"file\" accept=\"image/jpeg,image/png,image/webp,image/tiff,.jpg,.jpeg,.png,.webp,.tif,.tiff\"></label></p>\n<p><label>{choose_folder} <input id=\"folder\" type=\"file\" multiple webkitdirectory></label></p>\n</div>\n<div id=\"result\" aria-live=\"polite\"></div>\n<noscript><p>{noscript}</p></noscript>\n</section>\n{howto}\n",
        intro = markdown(&doc.body),
        tool = esc(&s("verify.tool")),
        stateless = esc(&s("verify.stateless")),
        drop = esc(&s("verify.drop_hint")),
        choose_image = esc(&s("verify.choose_image")),
        choose_folder = esc(&s("verify.choose_folder")),
        noscript = esc(&s("verify.noscript")),
        howto = markdown(&src.page("verify-howto", lang)?.body),
    );
    let tail = format!(
        "<script id=\"nrsd-config\" type=\"application/json\">{cfg}</script>\n<script>\n{js}\n</script>\n<script>\n{ui}\n</script>\n",
        cfg = cfg_json,
        js = src.verify_js,
        ui = src.verify_ui_js,
    );
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some("verify"),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: tail,
        },
    ))
}

pub fn countries(src: &Sources) -> Vec<String> {
    let mut v: Vec<String> = src.laws.iter().map(|l| l.country.clone()).collect();
    v.sort();
    v.dedup();
    v
}

fn rights_index(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let mut list = String::from("<ul>\n");
    for c in countries(src) {
        list.push_str(&format!(
            "<li><a href=\"/{lang}/rights/{c}\">{}</a></li>\n",
            esc(&s(&format!("country.{c}")))
        ));
    }
    list.push_str("</ul>\n");
    simple(src, lang, "rights", "rights/", list)
}

fn rights_country(src: &Sources, lang: &str, country: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let title = s("rights.country_title").replace("{country}", &s(&format!("country.{country}")));
    let head = vec![
        s("rights.col.area"),
        s("rights.col.summary"),
        s("rights.col.note"),
        s("rights.col.source"),
        s("rights.col.l"),
    ];
    let mut rows = Vec::new();
    for l in src.laws.iter().filter(|l| l.country == country) {
        let official = if l.official {
            s("rights.official")
        } else {
            s("rights.unofficial")
        };
        rows.push(vec![
            esc(&s(&format!("area.{}", l.area))),
            esc(l.summary.get(lang)),
            l.note
                .as_ref()
                .map(|n| esc(n.get(lang)))
                .unwrap_or_default(),
            format!(
                "<a href=\"{}\" rel=\"external noopener\">{}</a><br><small>{} · {}</small>",
                esc(&l.url),
                esc(&s("rights.open_source")),
                esc(&official),
                esc(&s("rights.checked_at").replace("{date}", &l.checked_at))
            ),
            format!("<span lang=\"en\">{}</span>", esc(&l.l)),
        ]);
    }
    let mut body = format!("<p>{}</p>\n", esc(&s("rights.intro")));
    body.push_str(&table(&head, &rows));
    body.push_str(&format!("<p>{}</p>\n", esc(&s("rights.legal_research"))));
    body.push_str(&format!(
        "<p><a href=\"/{lang}/rights/\">{}</a></p>\n",
        esc(&s("rights.back"))
    ));
    let rel = format!("rights/{country}");
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some(&rel),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn terms(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let doc = &src.terms[lang];
    let v = &src.terms_meta.version;
    let title = s("terms.title").replace("{version}", v);
    let mut body = format!(
        "<p>{}</p>\n",
        esc(&s("terms.effective")
            .replace("{version}", v)
            .replace("{date}", &src.terms_meta.effective_date))
    );
    let reviewed = doc.front.get("reviewed_by").map(|x| x.trim()).unwrap_or("");
    if reviewed.is_empty() {
        body.push_str(&format!(
            "<p class=\"warn\">{}</p>\n",
            esc(&s("terms.draft"))
        ));
    }
    body.push_str(&markdown(&doc.body));
    body.push_str(&format!(
        "<p><a href=\"/{lang}/terms/\">{}</a></p>\n",
        esc(&s("terms.all_versions"))
    ));
    let rel = format!("terms/{v}");
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some(&rel),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

/// 版の一覧：今の版と、`site/<言語>/terms/` に既にある過去の版（消さない。第12章 4.3）。
fn terms_index(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let mut versions: Vec<u64> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(src.root.join("site").join(lang).join("terms")) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if let Some(v) = n.strip_suffix(".html").and_then(|x| x.parse::<u64>().ok()) {
                versions.push(v);
            }
        }
    }
    if let Ok(v) = src.terms_meta.version.parse::<u64>() {
        versions.push(v);
    }
    versions.sort_unstable();
    versions.dedup();
    versions.reverse();
    let mut list = String::from("<ul>\n");
    for v in versions {
        let cur = if v.to_string() == src.terms_meta.version {
            format!(" ({})", esc(&s("terms.current")))
        } else {
            String::new()
        };
        list.push_str(&format!(
            "<li><a href=\"/{lang}/terms/{v}\">{}</a>{cur}</li>\n",
            esc(&s("terms.version").replace("{version}", &v.to_string()))
        ));
    }
    list.push_str("</ul>\n");
    let title = s("terms.index_title");
    let body = format!("<p>{}</p>\n{list}", esc(&s("terms.index_intro")));
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some("terms/"),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn accessibility(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let doc = src.page("accessibility", lang)?;
    let title = doc.front.get("title").cloned().unwrap_or_default();
    let mut body = markdown(&doc.body);
    // 未評価の印がある間は下書き：そう示し、報告の日と報告の版を出さず、YAML を写さない（P-6 の段1設計 決め24）
    let draft = openacr::is_draft(src);
    if draft {
        body.push_str(&format!(
            "<p class=\"draft\">{}</p>\n",
            esc(&s("a11y.draft"))
        ));
    }
    let meta = &src.openacr;
    body.push_str("<dl>\n");
    for (k, label) in [
        ("product", "a11y.product"),
        ("report_date", "a11y.report_date"),
        ("last_modified_date", "a11y.last_modified"),
        ("version", "a11y.version"),
        ("evaluation_methods_used", "a11y.methods"),
    ] {
        if draft && (k == "report_date" || k == "version") {
            continue;
        }
        let v = match &meta[k] {
            Value::Object(o) => format!(
                "{} {}",
                o["name"].as_str().unwrap_or(""),
                o["version"].as_str().unwrap_or("")
            ),
            Value::Number(n) => n.to_string(),
            Value::String(t) => t.clone(),
            _ => String::new(),
        };
        body.push_str(&format!(
            "<dt>{}</dt><dd lang=\"en\">{}</dd>\n",
            esc(&s(label)),
            esc(v.trim())
        ));
    }
    body.push_str("</dl>\n");
    body.push_str(&format!("<p>{}</p>\n", esc(&s("a11y.notes_lang"))));
    body.push_str(&openacr::render_tables(src, lang, &src.openacr, false)?);
    body.push_str(&format!("<h2>{}</h2>\n", esc(&s("a11y.wcag22_heading"))));
    body.push_str(&openacr::render_tables(src, lang, &src.openacr22, true)?);
    if !draft {
        body.push_str(
            "<p><a href=\"/accessibility/openacr.yaml\">openacr.yaml</a> · <a href=\"/accessibility/openacr-wcag22.yaml\">openacr-wcag22.yaml</a></p>\n",
        );
    }
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some("accessibility"),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn security(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let doc = src.page("security", lang)?;
    let title = doc.front.get("title").cloned().unwrap_or_default();
    let mut body = markdown(&doc.body);
    // VEX（CSAF 2.0）。勧告がある時だけ原稿にあり、無ければ「無い」だけを示して vex.json も出さない
    // （第11章 5.3。段1設計 決め17）
    body.push_str(&format!(
        "<h2 id=\"vex\">{}</h2>\n",
        esc(&s("security.vex_heading"))
    ));
    let vulns = src
        .vex
        .as_ref()
        .and_then(|v| v["vulnerabilities"].as_array().cloned())
        .unwrap_or_default();
    if let Some(vex) = src.vex.as_ref().filter(|_| !vulns.is_empty()) {
        let d = &vex["document"];
        body.push_str(&format!(
            "<p lang=\"en\">{} · {} {} · {}</p>\n",
            esc(d["title"].as_str().unwrap_or("")),
            esc(d["tracking"]["id"].as_str().unwrap_or("")),
            esc(d["tracking"]["version"].as_str().unwrap_or("")),
            esc(d["tracking"]["current_release_date"].as_str().unwrap_or(""))
        ));
        let head = vec![
            s("security.col.cve"),
            s("security.col.product"),
            s("security.col.status"),
            s("security.col.reason"),
        ];
        // 製品の番号 → 製品の名（製品の木の枝の `product` と `full_product_names`。OASIS CSAF 2.0 の 3.1.2・3.1.3）
        fn product_names(branches: &Value, names: &mut BTreeMap<String, String>) {
            for b in branches.as_array().into_iter().flatten() {
                if let Some(id) = b["product"]["product_id"].as_str() {
                    let name = b["product"]["name"].as_str().unwrap_or(id);
                    names.insert(id.to_string(), name.to_string());
                }
                product_names(&b["branches"], names);
            }
        }
        let mut names = BTreeMap::new();
        product_names(&vex["product_tree"]["branches"], &mut names);
        for p in vex["product_tree"]["full_product_names"]
            .as_array()
            .into_iter()
            .flatten()
        {
            if let Some(id) = p["product_id"].as_str() {
                names.insert(id.to_string(), p["name"].as_str().unwrap_or(id).to_string());
            }
        }
        let mut rows = Vec::new();
        for v in &vulns {
            let cve = v["cve"]
                .as_str()
                .or(v["ids"][0]["text"].as_str())
                .unwrap_or("");
            // 勧告と区分の組ごとに1行（第11章 5.3 の4区分の順。当たらないの文言の鍵は `not_affected`。段2設計 項2）
            for (status, key) in [
                ("known_affected", "known_affected"),
                ("known_not_affected", "not_affected"),
                ("fixed", "fixed"),
                ("under_investigation", "under_investigation"),
            ] {
                let ids: Vec<&str> = v["product_status"][status]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str())
                    .collect();
                if ids.is_empty() {
                    continue;
                }
                let products = ids
                    .iter()
                    .map(|id| names.get(*id).map(String::as_str).unwrap_or(id))
                    .collect::<Vec<_>>()
                    .join(", ");
                // 理由（第11章 5.3）：この行の製品を含む `flags` の `label`、または種類 `impact` の `threats` の
                // `details`。無ければ最初の `notes` の文
                let mentions = |x: &Value| {
                    x["product_ids"].as_array().is_some_and(|a| {
                        a.iter()
                            .any(|p| p.as_str().is_some_and(|p| ids.contains(&p)))
                    })
                };
                let reason = v["flags"]
                    .as_array()
                    .and_then(|f| f.iter().find(|x| mentions(x)))
                    .and_then(|x| x["label"].as_str())
                    .or_else(|| {
                        v["threats"]
                            .as_array()
                            .and_then(|t| {
                                t.iter().find(|x| x["category"] == "impact" && mentions(x))
                            })
                            .and_then(|x| x["details"].as_str())
                    })
                    .or_else(|| {
                        v["notes"]
                            .as_array()
                            .and_then(|a| a.first())
                            .and_then(|n| n["text"].as_str())
                    })
                    .unwrap_or("");
                rows.push(vec![
                    format!("<span lang=\"en\">{}</span>", esc(cve)),
                    format!("<span lang=\"en\">{}</span>", esc(&products)),
                    esc(&s(&format!("security.status.{key}"))),
                    format!("<span lang=\"en\">{}</span>", esc(reason)),
                ]);
            }
        }
        body.push_str(&table(&head, &rows));
        body.push_str(&format!(
            "<p><a href=\"/security/vex.json\">vex.json</a> ({})</p>\n",
            esc(&s("security.vex_format"))
        ));
    } else {
        body.push_str(&format!("<p>{}</p>\n", esc(&s("security.vex_none"))));
    }
    // Scorecard（CI が置いた結果。頁から外部へは読みに行かない）
    body.push_str(&format!(
        "<h2 id=\"scorecard\">{}</h2>\n",
        esc(&s("security.scorecard_heading"))
    ));
    match &src.scorecard {
        Some(sc) => {
            body.push_str(&format!(
                "<p>{}</p>\n",
                esc(&s("security.scorecard_score")
                    .replace("{score}", &sc["score"].to_string())
                    .replace("{date}", sc["date"].as_str().unwrap_or("")))
            ));
            let head = vec![
                s("security.col.check"),
                s("security.col.score"),
                s("security.col.reason"),
            ];
            let rows: Vec<Vec<String>> = sc["checks"]
                .as_array()
                .cloned()
                .unwrap_or_default()
                .iter()
                .map(|c| {
                    vec![
                        format!(
                            "<span lang=\"en\">{}</span>",
                            esc(c["name"].as_str().unwrap_or(""))
                        ),
                        esc(&c["score"].to_string()),
                        format!(
                            "<span lang=\"en\">{}</span>",
                            esc(c["reason"].as_str().unwrap_or(""))
                        ),
                    ]
                })
                .collect();
            body.push_str(&table(&head, &rows));
        }
        None => body.push_str(&format!("<p>{}</p>\n", esc(&s("security.scorecard_none")))),
    }
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some("security"),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn notices(src: &Sources, lang: &str) -> Result<String> {
    let s = |k: &str| src.string(k, lang);
    let doc = src.page("notices", lang)?;
    let title = doc.front.get("title").cloned().unwrap_or_default();
    let mut body = markdown(&doc.body);
    body.push_str(&format!("<p>{}</p>\n", esc(&reference_line(src, lang))));
    let mut rows: Vec<&crate::sources::Notice> = src.notices.iter().collect();
    rows.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    if rows.is_empty() {
        body.push_str(&format!("<p>{}</p>\n", esc(&s("notices.none"))));
    }
    for n in rows {
        body.push_str(&format!(
            "<article>\n<h2>{} <small>{} · {}</small></h2>\n<p>{}</p>\n{}</article>\n",
            esc(n.title.get(lang)),
            esc(&n.date),
            esc(&s(&format!("notices.kind.{}", n.kind))),
            esc(n.body.get(lang)),
            n.expires
                .as_ref()
                .map(|e| format!(
                    "<p><small>{}</small></p>\n",
                    esc(&s("notices.expires").replace("{date}", e))
                ))
                .unwrap_or_default()
        ));
    }
    Ok(page(
        src,
        &Page {
            lang,
            rel: Some("notices"),
            title: &title,
            body,
            head_extra: String::new(),
            tail_extra: String::new(),
        },
    ))
}

fn extension_privacy(src: &Sources, lang: &str) -> Result<String> {
    simple(
        src,
        lang,
        "extension-privacy",
        "extension-privacy",
        String::new(),
    )
}

fn not_found(src: &Sources) -> String {
    let mut body = String::new();
    for lang in LANGS {
        let doc = src
            .page("404", lang)
            .map(|d| d.body.clone())
            .unwrap_or_default();
        body.push_str(&format!(
            "<section lang=\"{lang}\">\n{}</section>\n",
            markdown(&doc)
        ));
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>404 · c2pa4cosplayer</title>\n<style>\n{}</style>\n</head>\n<body>\n<main id=\"main\">\n<h1>404</h1>\n{body}</main>\n</body>\n</html>\n",
        src.css
    )
}

/// 出す security.txt（第8章 3.3 の表、RFC 9116 の 2.3。P-6 の段1設計 決め31）：NRSD の電子署名（`site/src/security.txt.asc`）の
/// 署名した本文が今の欄から作った本文と同じ時だけ署名つき。違う・読めない・無い時は署名なしの本文（欄を変えた後に署名する本文を
/// 作れるよう build は止めない。出すのを止めるのは試験 `security_txt_signature_matches_the_sources`）。
pub(crate) fn security_file(src: &Sources) -> String {
    let body = security_txt(src);
    match &src.security_signed {
        Some(s) if cleartext_text(s).as_deref() == Some(body.as_str()) => s.clone(),
        _ => body,
    }
}

/// 平文の署名（RFC 4880 の 7）の署名した本文：頭の行、空の行までの armor の見出し（RFC 9580 の v6 は省ける）の後から、署名の
/// armor の頭の行の前までを、行頭の「- 」を外して（7.1）行ごとに LF を付けて返す（署名の armor の前の改行は署名した本文に
/// 入らないが、security.txt の本文と比べるため）。形が違えば None。暗号は見ない（鍵での確かめは tools/openpgp_key_check.py）。
pub(crate) fn cleartext_text(s: &str) -> Option<String> {
    let s = s.replace("\r\n", "\n");
    let mut lines = s.split('\n');
    if lines.next()? != "-----BEGIN PGP SIGNED MESSAGE-----" {
        return None;
    }
    loop {
        let l = lines.next()?;
        if l.is_empty() {
            break;
        }
        if !l.contains(": ") {
            return None;
        }
    }
    let mut text = String::new();
    for l in lines {
        if l == "-----BEGIN PGP SIGNATURE-----" {
            return Some(text);
        }
        text.push_str(l.strip_prefix("- ").unwrap_or(l));
        text.push('\n');
    }
    None
}

/// RFC 9116。`Contact`・`Expires` は必須。
pub(crate) fn security_txt(src: &Sources) -> String {
    let c = &src.security;
    format!(
        "Contact: mailto:{contact}\nExpires: {expires}\nEncryption: {enc}\nPreferred-Languages: {langs}\nCanonical: {base}.well-known/security.txt\nPolicy: {base}en/security\nPolicy: {base}ja/security\nPolicy: {base}zh/security\n",
        contact = c.contact_email,
        expires = c.expires,
        enc = c.encryption_url,
        langs = c.preferred_languages,
        base = BASE_URL,
    )
}

/// `dev/schemas/<名前>.<版>.json` → `schema/<名前>/<版>`（`$id` と同じ経路）と `schema/<名前>/<版>.json`、一覧の頁。
fn schemas(src: &Sources, out: &mut Output) {
    let mut list = String::from("<ul>\n");
    for (file, text) in &src.schemas {
        let stem = file.trim_end_matches(".json");
        let Some((name, ver)) = stem.rsplit_once('.') else {
            continue;
        };
        out.insert(format!("schema/{name}/{ver}"), text.clone().into_bytes());
        out.insert(
            format!("schema/{name}/{ver}.json"),
            text.clone().into_bytes(),
        );
        list.push_str(&format!(
            "<li><a href=\"/schema/{name}/{ver}.json\"><code>{name}/{ver}</code></a></li>\n"
        ));
    }
    list.push_str("</ul>\n");
    let mut body = String::new();
    for lang in LANGS {
        let doc = src
            .page("schema", lang)
            .map(|d| d.body.clone())
            .unwrap_or_default();
        body.push_str(&format!(
            "<section lang=\"{lang}\">\n{}</section>\n",
            markdown(&doc)
        ));
    }
    body.push_str(&list);
    body.push_str("<p><a href=\"/vectors/notice-code.json\">vectors/notice-code.json</a> · <a href=\"/vectors/certs.json\">vectors/certs.json</a> · <a href=\"/vectors/deed.json\">vectors/deed.json</a></p>\n");
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>JSON Schema and test vectors · c2pa4cosplayer</title>\n<link rel=\"canonical\" href=\"{BASE_URL}schema/\">\n<style>\n{}</style>\n</head>\n<body>\n<main id=\"main\">\n<h1>JSON Schema / 試験ベクトル / 测试向量</h1>\n{body}</main>\n</body>\n</html>\n",
        src.css
    );
    out.insert("schema/index.html".into(), html.into_bytes());
    // 機械が読む物の写し（VEX・OpenACR の YAML）。VEX は勧告がある時だけ（段1設計 決め17）
    if let Some(vex) = src.vex.as_ref().filter(|v| {
        v["vulnerabilities"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    }) {
        out.insert(
            "security/vex.json".into(),
            format!(
                "{}\n",
                serde_json::to_string_pretty(vex).unwrap_or_default()
            )
            .into_bytes(),
        );
    }
    // 適合報告の YAML は未評価の印の無い時だけ（下書きを機械に適合報告として読ませない。決め24）
    if !openacr::is_draft(src) {
        for name in ["openacr.yaml", "openacr-wcag22.yaml"] {
            if let Ok(b) = std::fs::read(src.root.join("site/src").join(name)) {
                out.insert(format!("accessibility/{name}"), b);
            }
        }
    }
}

/// ODRL の拡張の語の定義（第5章 3.6「公開ページに操作の定義を載せる」）。3言語を1頁に。
fn odrl_ns(src: &Sources) -> Result<String> {
    let mut body = String::new();
    for lang in LANGS {
        let doc = src.page("odrl", lang)?;
        body.push_str(&format!(
            "<section lang=\"{lang}\">\n{}</section>\n",
            markdown(&doc.body)
        ));
    }
    Ok(format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>nrsd ODRL vocabulary · c2pa4cosplayer</title>\n<link rel=\"canonical\" href=\"{BASE_URL}ns/odrl/\">\n<link rel=\"alternate\" type=\"text/turtle\" href=\"profile.ttl\">\n<style>\n{}</style>\n</head>\n<body>\n<main id=\"main\">\n<h1><code>https://c2pa4cosplayer.nrsd.jp/ns/odrl/</code></h1>\n{body}<p><a href=\"/ns/odrl/context.jsonld\">context.jsonld</a></p>\n</main>\n</body>\n</html>\n",
        src.css
    ))
}

fn odrl_context() -> String {
    "{\n  \"@context\": {\n    \"nrsd\": \"https://c2pa4cosplayer.nrsd.jp/ns/odrl/\",\n    \"name\": \"https://schema.org/name\"\n  }\n}\n".to_string()
}
