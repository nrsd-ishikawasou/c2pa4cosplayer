// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-009：中心が組む定型の文（第10章 5 の `core.<ブロック>.<名前>`）と差し込みの規則（第4章 3.1。段1設計 5）。

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{OnceLock, RwLock};

use formatjs_icu_messageformat::{IcuMessageFormat, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    Ja,
    ZhHans,
    En,
}

impl Lang {
    pub fn tag(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::ZhHans => "zh-Hans",
            Lang::En => "en",
        }
    }
    /// 文言ファイルの名前（`i18n/<stem>.json`。画面と同じ `ja`・`zh`・`en`。P-10 で `tag()` と分けた：中国語の tag は `zh-Hans` だがファイルは `zh.json`）。
    pub fn file_stem(self) -> &'static str {
        match self {
            Lang::Ja => "ja",
            Lang::ZhHans => "zh",
            Lang::En => "en",
        }
    }
}

type Messages = HashMap<Lang, HashMap<String, String>>;

fn store() -> &'static RwLock<Messages> {
    static STORE: OnceLock<RwLock<Messages>> = OnceLock::new();
    STORE.get_or_init(|| RwLock::new(HashMap::new()))
}

/// 文言ファイル（P-4。`<dir>/<lang>.json`、鍵→文）の置き場。app-client が渡す（段1設計 13）。
pub fn init(messages_dir: &Path) {
    let mut all = HashMap::new();
    for lang in [Lang::Ja, Lang::ZhHans, Lang::En] {
        let p = messages_dir.join(format!("{}.json", lang.file_stem()));
        let map: HashMap<String, String> = match std::fs::read_to_string(&p) {
            Ok(s) => serde_json::from_str(&s).unwrap_or_else(|e| {
                tracing::warn!(file = %p.display(), error = %e, "message file");
                HashMap::new()
            }),
            Err(_) => HashMap::new(),
        };
        all.insert(lang, map);
    }
    *store().write().unwrap() = all;
}

/// 文言ファイルの ICU MessageFormat の文を当てる。鍵が無ければ鍵をそのまま返す。
pub fn text(key: &str, args: &BTreeMap<String, String>, lang: Lang) -> String {
    let msg = store()
        .read()
        .unwrap()
        .get(&lang)
        .and_then(|m| m.get(key).cloned());
    let Some(msg) = msg else {
        tracing::warn!(key, lang = lang.tag(), "message key missing");
        return key.to_string();
    };
    format_icu(key, msg, args, lang)
}

/// 置き場 `<dir>/<lang>.json` を読み、1つの鍵の文を当てる。工程全体の文言の置き場（`init`）を触らない（App の組み立ての
/// 前の窓が使う。段1設計 決め47）。ファイルか鍵が無ければ無し（呼び手が代わりの文を持つ）。
pub fn text_in(
    messages_dir: &Path,
    key: &str,
    args: &BTreeMap<String, String>,
    lang: Lang,
) -> Option<String> {
    let path = messages_dir.join(format!("{}.json", lang.file_stem()));
    let map: HashMap<String, serde_json::Value> =
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let msg = map.get(key)?.as_str()?.to_string();
    Some(format_icu(key, msg, args, lang))
}

/// ICU MessageFormat の文に値を当てる（`text` と `text_in` の1つの当て方）。解析・当てに失敗すれば文のまま。
fn format_icu(key: &str, msg: String, args: &BTreeMap<String, String>, lang: Lang) -> String {
    let fmt = match IcuMessageFormat::new(&msg) {
        Ok(f) => f,
        Err(e) => {
            tracing::warn!(key, error = %e, "message parse");
            return msg;
        }
    };
    let values: HashMap<String, Value<String>> = args
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    fmt.format_to_string(lang.tag(), &values).unwrap_or(msg)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub text: String,
    /// 値の無い差し込みを含んでいたため落とした行の番号（0から）。
    pub dropped_lines: Vec<usize>,
}

/// `{名前}` を埋める。`{{` `}}` は中括弧そのもの。値が `None` の差し込みを含む行は落とす。
/// 名前が無い差し込みはそのまま残す。
pub fn fill(template: &str, values: &BTreeMap<String, Option<String>>) -> Filled {
    let mut out_lines = Vec::new();
    let mut dropped = Vec::new();
    for (i, line) in template.lines().enumerate() {
        match fill_line(line, values) {
            Some(l) => out_lines.push(l),
            None => dropped.push(i),
        }
    }
    let mut text = out_lines.join("\n");
    if template.ends_with('\n') {
        text.push('\n');
    }
    Filled {
        text,
        dropped_lines: dropped,
    }
}

fn fill_line(line: &str, values: &BTreeMap<String, Option<String>>) -> Option<String> {
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' if chars.get(i + 1) == Some(&'{') => {
                out.push('{');
                i += 2;
            }
            '}' if chars.get(i + 1) == Some(&'}') => {
                out.push('}');
                i += 2;
            }
            '{' => {
                let end = chars[i + 1..]
                    .iter()
                    .position(|c| *c == '}')
                    .map(|p| i + 1 + p);
                match end {
                    Some(e) => {
                        let name: String = chars[i + 1..e].iter().collect();
                        match values.get(&name) {
                            Some(Some(v)) => out.push_str(v),
                            Some(None) => return None,
                            None => {
                                out.push('{');
                                out.push_str(&name);
                                out.push('}');
                            }
                        }
                        i = e + 1;
                    }
                    None => {
                        out.push('{');
                        i += 1;
                    }
                }
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    Some(out)
}
