// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! HTML の組み立て（頁の型、Markdown、逃がし）。外部の資源は読まない（第8章 3.3）。

use pulldown_cmark::{html, Options, Parser};

use crate::sources::Sources;
use crate::{BASE_URL, LANGS};

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// Markdown → HTML（pulldown-cmark。表と脚注を有効に）。
pub fn markdown(md: &str) -> String {
    let mut opt = Options::empty();
    opt.insert(Options::ENABLE_TABLES);
    opt.insert(Options::ENABLE_FOOTNOTES);
    opt.insert(Options::ENABLE_STRIKETHROUGH);
    let mut out = String::new();
    html::push_html(&mut out, Parser::new_ext(md, opt));
    out
}

/// 1頁の入力。
pub struct Page<'a> {
    pub lang: &'a str,
    /// `/<言語>/` からの相対（`verify`、`rights/JP`、`terms/1`）。言語に依らない頁は `None`。
    pub rel: Option<&'a str>,
    pub title: &'a str,
    pub body: String,
    /// `<head>` に足す物（script 等）。
    pub head_extra: String,
    /// `</main>` の後に足す物（script）。
    pub tail_extra: String,
}

/// 頁の型：`lang`、`hreflang`（3言語と x-default＝en）、`canonical`、ナビ、立場の脚注。
pub fn page(src: &Sources, p: &Page<'_>) -> String {
    let s = |k: &str| src.string(k, p.lang);
    let url_of = |lang: &str| match p.rel {
        Some(r) => format!("{BASE_URL}{lang}/{r}"),
        None => format!("{BASE_URL}{lang}/"),
    };
    let canonical = url_of(p.lang);
    let mut alt = String::new();
    for l in LANGS {
        alt.push_str(&format!(
            "<link rel=\"alternate\" hreflang=\"{l}\" href=\"{}\">\n",
            esc(&url_of(l))
        ));
    }
    alt.push_str(&format!(
        "<link rel=\"alternate\" hreflang=\"x-default\" href=\"{}\">\n",
        esc(&url_of("en"))
    ));
    let nav_items: [(&str, &str); 9] = [
        ("", "nav.home"),
        ("verify", "nav.verify"),
        ("rights/", "nav.rights"),
        ("terms/", "nav.terms"),
        ("accessibility", "nav.accessibility"),
        ("security", "nav.security"),
        ("notices", "nav.notices"),
        ("extension-privacy", "nav.extension"),
        ("../schema/", "nav.schema"),
    ];
    let mut nav = String::new();
    for (href, key) in nav_items {
        nav.push_str(&format!(
            "<li><a href=\"/{}/{}\">{}</a></li>",
            p.lang,
            esc(href),
            esc(&s(key))
        ));
    }
    let mut langs = String::new();
    for l in LANGS {
        let name = match l {
            "ja" => "日本語",
            "zh" => "中文",
            _ => "English",
        };
        if l == p.lang {
            langs.push_str(&format!(
                "<li><span aria-current=\"page\" lang=\"{l}\">{name}</span></li>"
            ));
        } else {
            langs.push_str(&format!(
                "<li><a hreflang=\"{l}\" lang=\"{l}\" href=\"{}\">{name}</a></li>",
                esc(&url_of(l))
            ));
        }
    }
    format!(
        "<!DOCTYPE html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<meta name=\"referrer\" content=\"no-referrer\">\n<title>{title} · c2pa4cosplayer</title>\n<link rel=\"canonical\" href=\"{canonical}\">\n{alt}<style>\n{css}</style>\n{head_extra}</head>\n<body>\n<a class=\"skip\" href=\"#main\">{skip}</a>\n<header>\n<p class=\"brand\"><a href=\"/{lang}/\">c2pa4cosplayer</a></p>\n<nav aria-label=\"{nav_label}\"><ul>{nav}</ul></nav>\n<nav aria-label=\"{lang_label}\" class=\"langs\"><ul>{langs}</ul></nav>\n</header>\n<main id=\"main\">\n<h1>{title}</h1>\n{body}</main>\n{tail_extra}<footer>\n<p>{stance1}</p>\n<p>{stance2}</p>\n<p>{stance3}</p>\n<p><a href=\"{repo}\">{repo_label}</a> · <a href=\"/{lang}/security\">{sec_label}</a> · <a href=\"/.well-known/security.txt\">security.txt</a></p>\n<p>{copyright}</p>\n</footer>\n</body>\n</html>\n",
        lang = p.lang,
        title = esc(p.title),
        canonical = esc(&canonical),
        alt = alt,
        css = src.css,
        head_extra = p.head_extra,
        skip = esc(&s("nav.skip")),
        nav_label = esc(&s("nav.label")),
        nav = nav,
        lang_label = esc(&s("nav.languages")),
        langs = langs,
        body = p.body,
        tail_extra = p.tail_extra,
        stance1 = esc(&s("stance.original")),
        stance2 = esc(&s("stance.not_advice")),
        stance3 = esc(&s("stance.no_collection")),
        repo = esc(&src.repo_url),
        repo_label = esc(&s("nav.repository")),
        sec_label = esc(&s("nav.security")),
        copyright = esc(&s("footer.copyright")),
    )
}

/// 言語に依らない転送の頁（`/` → `/en/` 等）。`Accept-Language` は見ない（第8章 3.3）。
pub fn redirect(to: &str, title: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta http-equiv=\"refresh\" content=\"0; url={to}\">\n<link rel=\"canonical\" href=\"{base}{to_rel}\">\n<title>{title}</title>\n</head>\n<body>\n<p><a href=\"{to}\">{title}</a></p>\n</body>\n</html>\n",
        to = esc(to),
        base = BASE_URL,
        to_rel = esc(to.trim_start_matches('/')),
        title = esc(title),
    )
}

/// 表（見出しの列と行）。
pub fn table(head: &[String], rows: &[Vec<String>]) -> String {
    let mut t = String::from("<table>\n<thead><tr>");
    for h in head {
        t.push_str(&format!("<th scope=\"col\">{}</th>", esc(h)));
    }
    t.push_str("</tr></thead>\n<tbody>\n");
    for r in rows {
        t.push_str("<tr>");
        for c in r {
            t.push_str(&format!("<td>{c}</td>"));
        }
        t.push_str("</tr>\n");
    }
    t.push_str("</tbody>\n</table>\n");
    t
}
