// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! M-01 の編集と確かめ（段1設計 3）。表は項目の欄で直し、Markdown は前書きを残して本文を置き換える。

use std::collections::{BTreeMap, BTreeSet};

use core_common::error::Event;
use core_ref::bundle::{parse_front_matter, schema_id_of};
use core_store::schema::Schema;
use serde_json::Value;

use crate::r#ref;
use crate::workspace::{classify, list_files, Kind, Workspace};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    pub file: String,
    pub what: String,
}

fn issue(file: &str, what: impl Into<String>) -> Issue {
    Issue {
        file: file.to_string(),
        what: what.into(),
    }
}

/// 字下げの無い `名:` の行の名（最上位の鍵）。注・並びの印・字下げの在る行は None。
fn top_key(line: &str) -> Option<String> {
    if line.starts_with(|c: char| c.is_whitespace() || c == '#' || c == '-') {
        return None;
    }
    let (k, _) = line.split_once(':')?;
    Some(k.trim_matches(['\'', '"']).to_string())
}

/// 元の YAML の注を、serde_yaml で書き直した中身に戻す（段1設計 決め34 の (4)。serde_yaml の値は注を持たない）：
/// 頭の塊（初めの中身の行までの `#` の行と空の行）を頭に置き、最上位の鍵の行の直前に続く字下げ無しの `#` の行の塊を、
/// 書き直した中身の同じ名の行の前に戻す。字下げの在る行の注は戻さない（今の原稿に無い。決め34 の AT3）。
pub fn keep_comments(original: &str, rewritten: &str) -> String {
    let lines: Vec<&str> = original.lines().collect();
    let head = lines
        .iter()
        .take_while(|l| l.trim_start().starts_with('#') || l.trim().is_empty())
        .count();
    let mut before: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    let mut pending: Vec<&str> = Vec::new();
    for l in &lines[head..] {
        if l.starts_with('#') {
            pending.push(l);
            continue;
        }
        if let Some(k) = top_key(l) {
            if !pending.is_empty() {
                before.entry(k).or_insert_with(|| pending.clone());
            }
        }
        pending.clear();
    }
    let mut out = String::new();
    for l in &lines[..head] {
        out.push_str(l);
        out.push('\n');
    }
    for l in rewritten.lines() {
        if let Some(block) = top_key(l).and_then(|k| before.get(&k)) {
            for c in block {
                out.push_str(c);
                out.push('\n');
            }
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

pub struct Editor;

impl Editor {
    /// 行は `id`（無い表は `L`・`url`）で引く。`lang` があれば 3言語の欄の1つを、無ければ欄そのものを置く。
    /// `rows` の無い表（minimum-version・terms・holidays）は `row_id` を空にして最上位の欄を直す。
    pub fn edit_table(
        ws: &Workspace,
        file: &str,
        row_id: &str,
        field: &str,
        lang: Option<&str>,
        value: &str,
    ) -> Result<(), Event> {
        let path = ws.src_file(file)?;
        let text = std::fs::read_to_string(&path).map_err(|_| r#ref(13))?;
        let mut doc: serde_yaml::Value = serde_yaml::from_str(&text).map_err(|_| r#ref(13))?;
        let target: &mut serde_yaml::Value = if row_id.is_empty() {
            &mut doc
        } else {
            let rows = doc
                .get_mut("rows")
                .and_then(|r| r.as_sequence_mut())
                .ok_or_else(|| r#ref(13))?;
            rows.iter_mut()
                .find(|r| {
                    ["id", "L", "url"]
                        .iter()
                        .any(|k| r.get(k).and_then(|v| v.as_str()) == Some(row_id))
                })
                .ok_or_else(|| r#ref(13))?
        };
        let map = target.as_mapping_mut().ok_or_else(|| r#ref(13))?;
        let key = serde_yaml::Value::String(field.to_string());
        let scalar: serde_yaml::Value =
            serde_yaml::from_str(value).unwrap_or(serde_yaml::Value::String(value.to_string()));
        match lang {
            Some(l) => {
                let cell = map
                    .get_mut(&key)
                    .and_then(|c| c.as_mapping_mut())
                    .ok_or_else(|| r#ref(13))?;
                cell.insert(
                    serde_yaml::Value::String(l.to_string()),
                    serde_yaml::Value::String(value.to_string()),
                );
            }
            None => {
                if !map.contains_key(&key) {
                    return Err(r#ref(13));
                }
                map.insert(key, scalar);
            }
        }
        let out = serde_yaml::to_string(&doc).map_err(|_| r#ref(13))?;
        core_common::atomic::replace_file(&path, keep_comments(&text, &out).as_bytes())
            .map_err(|_| r#ref(13))
    }

    /// 表の `rows` の終わりに1行を足す（段1設計 決め34 の (1)）。行は YAML の写像で、行を引く欄（`id`・`L`・`url` の
    /// 初めの物。`edit_table` と同じ）が要り、同じ値の行があれば REF-013。足した後の表を `validate` と同じ当て（形と
    /// 3言語の欄のそろい）に通し、外れれば書かない。注は `keep_comments` で残す。
    pub fn add_row(ws: &Workspace, file: &str, row_yaml: &str) -> Result<(), Event> {
        let Kind::Table(stem) = classify(file) else {
            return Err(r#ref(13));
        };
        let path = ws.src_file(file)?;
        let text = std::fs::read_to_string(&path).map_err(|_| r#ref(13))?;
        let mut doc: serde_yaml::Value = serde_yaml::from_str(&text).map_err(|_| r#ref(13))?;
        let row: serde_yaml::Value = serde_yaml::from_str(row_yaml).map_err(|_| r#ref(13))?;
        if !row.is_mapping() {
            return Err(r#ref(13));
        }
        let (key, id) = ["id", "L", "url"]
            .iter()
            .find_map(|k| {
                row.get(k)
                    .and_then(|v| v.as_str())
                    .map(|v| (*k, v.to_string()))
            })
            .ok_or_else(|| r#ref(13))?;
        let rows = doc
            .get_mut("rows")
            .and_then(|r| r.as_sequence_mut())
            .ok_or_else(|| r#ref(13))?;
        if rows
            .iter()
            .any(|r| r.get(key).and_then(|v| v.as_str()) == Some(id.as_str()))
        {
            tracing::warn!(file = %file, row = %id, "a row with the same key already exists; not added");
            return Err(r#ref(13));
        }
        rows.push(row);
        let out = serde_yaml::to_string(&doc).map_err(|_| r#ref(13))?;
        let json = crate::workspace::yaml_to_json(out.as_bytes(), &stem)?;
        let mut issues = text3_gaps(&json, "");
        if let Some(schema_id) = schema_id_of(&format!("{stem}.json")) {
            if Schema::new().validate(&schema_id, &json).is_err() {
                issues.push(schema_id);
            }
        }
        if !issues.is_empty() {
            tracing::warn!(file = %file, issues = ?issues, "the table with the added row does not validate; not written");
            return Err(r#ref(13));
        }
        core_common::atomic::replace_file(&path, keep_comments(&text, &out).as_bytes())
            .map_err(|_| r#ref(13))
    }

    /// 前書き（`---` の間）は残し、本文だけ置き換える。
    pub fn edit_text(ws: &Workspace, file: &str, body: &str) -> Result<(), Event> {
        if !matches!(classify(file), Kind::Markdown) {
            return Err(r#ref(13));
        }
        let path = ws.src_file(file)?;
        let text = std::fs::read_to_string(&path).map_err(|_| r#ref(13))?;
        let front_len = text.len() - parse_front_matter(&text).body.len();
        let mut out = text[..front_len].to_string();
        out.push_str(body);
        if !out.ends_with('\n') {
            out.push('\n');
        }
        core_common::atomic::replace_file(&path, out.as_bytes()).map_err(|_| r#ref(13))
    }

    /// 前書きを項目の並びのとおりに書き直し、本文は今のまま（第1章 19 の M-01「文言の版の編集」。段1設計 決め28）。項目は
    /// 1つ以上、鍵は英小文字と下線、値に改行が無く、同じ鍵は1つ。違えば REF-013。書く形は core-ref の
    /// `parse_front_matter` が読む形（`---`、「鍵: 値」の行、`---`）。
    pub fn edit_front(
        ws: &Workspace,
        file: &str,
        fields: &[(String, String)],
    ) -> Result<(), Event> {
        if !matches!(classify(file), Kind::Markdown) || fields.is_empty() {
            return Err(r#ref(13));
        }
        let mut seen = BTreeSet::new();
        for (k, v) in fields {
            let key_ok = !k.is_empty() && k.bytes().all(|b| b.is_ascii_lowercase() || b == b'_');
            if !key_ok || v.contains(['\n', '\r']) || !seen.insert(k.as_str()) {
                return Err(r#ref(13));
            }
        }
        let path = ws.src_file(file)?;
        let text = std::fs::read_to_string(&path).map_err(|_| r#ref(13))?;
        let body = parse_front_matter(&text).body;
        let mut out = String::from("---\n");
        for (k, v) in fields {
            out.push_str(&format!("{k}: {}\n", v.trim()));
        }
        out.push_str("---\n");
        out.push_str(&body);
        core_common::atomic::replace_file(&path, out.as_bytes()).map_err(|_| r#ref(13))
    }
}

/// 前書きの項目を行の順に（core-ref の `parse_front_matter` と同じ読み方：行ごとに最初の `:` で分け、前後の空白と
/// 引用符を除く）。前書きが無ければ空（段1設計 決め28）。
pub fn front_fields(text: &str) -> Vec<(String, String)> {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = t.strip_prefix("---\n") else {
        return Vec::new();
    };
    let Some(end) = rest.find("\n---\n") else {
        return Vec::new();
    };
    rest[..end]
        .lines()
        .filter_map(|line| {
            let (k, v) = line.split_once(':')?;
            let v = v.trim().trim_matches('"').trim_matches('\'');
            Some((k.trim().to_string(), v.to_string()))
        })
        .collect()
}

impl Editor {
    /// 原稿の確かめ。見つかった物を全部返す（空なら通る）。
    pub fn validate(ws: &Workspace, schema: &Schema) -> Result<Vec<Issue>, Event> {
        let src = ws.src();
        let mut issues = Vec::new();
        let mut terms_version: Option<String> = None;
        let mut terms_md: Vec<(String, Option<String>)> = Vec::new();
        // 文書の名前（言語を除いた物）→ 言語 → 差し込みの名前
        let mut placeholders: BTreeMap<String, BTreeMap<String, BTreeSet<String>>> =
            BTreeMap::new();
        for rel in list_files(&src) {
            let path = src.join(&rel);
            match classify(&rel) {
                Kind::Table(stem) => {
                    let bytes = match std::fs::read(&path) {
                        Ok(b) => b,
                        Err(_) => {
                            issues.push(issue(&rel, "読めない"));
                            continue;
                        }
                    };
                    let json = match crate::workspace::yaml_to_json(&bytes, &stem) {
                        Ok(j) => j,
                        Err(_) => {
                            issues.push(issue(&rel, "YAML として読めない"));
                            continue;
                        }
                    };
                    if let Some(id) = schema_id_of(&format!("{stem}.json")) {
                        if schema.validate(&id, &json).is_err() {
                            issues.push(issue(&rel, format!("{id} に合わない")));
                        }
                    }
                    for p in text3_gaps(&json, "") {
                        issues.push(issue(
                            &rel,
                            format!("{p}：ja・zh・en の3つがそろっていない"),
                        ));
                    }
                    if stem == "terms" {
                        terms_version = json
                            .get("version")
                            .and_then(|v| v.as_str())
                            .map(str::to_string);
                    }
                }
                Kind::Raw => {
                    let Some(json) = std::fs::read(&path)
                        .ok()
                        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
                    else {
                        issues.push(issue(&rel, "JSON として読めない"));
                        continue;
                    };
                    // そのままの JSON も形に通す（第1章 8.3「参照情報の各ファイル」。core-ref の取り込みが
                    // 拒む包みを作らない。rdap-bootstrap の `services` も形が求める。段1設計 決め26）
                    if let Some(id) = schema_id_of(&rel) {
                        if schema.validate(&id, &json).is_err() {
                            issues.push(issue(&rel, format!("{id} に合わない")));
                        }
                    }
                }
                Kind::Markdown => {
                    let text = match std::fs::read_to_string(&path) {
                        Ok(t) => t,
                        Err(_) => {
                            issues.push(issue(&rel, "読めない"));
                            continue;
                        }
                    };
                    let doc = parse_front_matter(&text);
                    if !doc.front.contains_key("version") {
                        issues.push(issue(&rel, "前書きに version が無い"));
                    }
                    if rel.starts_with("templates/") && !doc.front.contains_key("kind") {
                        issues.push(issue(&rel, "前書きに kind が無い"));
                    }
                    let (name, lang) = split_lang(&rel);
                    if rel.starts_with("terms/") {
                        terms_md.push((rel.clone(), doc.front.get("version").cloned()));
                    }
                    placeholders
                        .entry(name)
                        .or_default()
                        .insert(lang, placeholder_names(&doc.body));
                }
                Kind::Skip => {}
                Kind::Unknown => issues.push(issue(&rel, "置き場に合わないファイル")),
            }
        }
        for (name, langs) in &placeholders {
            let sets: Vec<&BTreeSet<String>> = langs.values().collect();
            if sets.windows(2).any(|w| w[0] != w[1]) {
                issues.push(issue(name, "差し込みの名前が言語で違う"));
            }
        }
        for (rel, v) in &terms_md {
            if terms_version.is_some() && v != &terms_version {
                issues.push(issue(rel, "terms.yaml の version と違う"));
            }
        }
        Ok(issues)
    }
}

/// `templates/dmca.en.md` → (`templates/dmca`, `en`)。言語の無い名前はそのまま（言語は空）。
fn split_lang(rel: &str) -> (String, String) {
    let stem = rel.strip_suffix(".md").unwrap_or(rel);
    if let Some(dir_end) = stem.rfind('/') {
        if stem.starts_with("terms/") && dir_end == 5 {
            return ("terms".to_string(), stem[6..].to_string());
        }
    }
    match stem.rsplit_once('.') {
        Some((n, l)) if ["ja", "zh", "en"].contains(&l) => (n.to_string(), l.to_string()),
        _ => (stem.to_string(), String::new()),
    }
}

/// `{名前}` の集合（core-guidance の `placeholders`）。
pub fn placeholder_names(body: &str) -> BTreeSet<String> {
    core_guidance::drafter::placeholders(body)
        .into_iter()
        .collect()
}

/// ja・zh・en のどれかを持つ物は3つとも空でない文字列でなければならない。欠けた場所を返す。
pub fn text3_gaps(v: &Value, path: &str) -> Vec<String> {
    let mut out = Vec::new();
    match v {
        Value::Object(m) => {
            let langs = ["ja", "zh", "en"];
            if langs.iter().any(|l| m.contains_key(*l)) {
                let ok = langs.iter().all(|l| {
                    m.get(*l)
                        .and_then(|x| x.as_str())
                        .map(|s| !s.trim().is_empty())
                        .unwrap_or(false)
                });
                if !ok {
                    out.push(if path.is_empty() {
                        "(root)".to_string()
                    } else {
                        path.to_string()
                    });
                }
            }
            for (k, x) in m {
                out.extend(text3_gaps(x, &format!("{path}/{k}")));
            }
        }
        Value::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                out.extend(text3_gaps(x, &format!("{path}[{i}]")));
            }
        }
        _ => {}
    }
    out
}
