// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-033：JCS（RFC 8785）。部品と自前の最小の実装の二重化（第1章 8.3）。CI で一致と試験ベクトル。

use core_common::error::{Category, Fault};
use serde_json::Value;

/// 部品（serde_json_canonicalizer）。
pub fn canonicalize(json: &Value) -> Result<Vec<u8>, Fault> {
    serde_json_canonicalizer::to_vec(json).map_err(|e| Fault {
        category: Category::STO,
        number: 0,
        detail: format!("jcs: {e}"),
        location: Some(concat!(file!(), ":", line!())),
    })
}

/// 自前の最小の実装（RFC 8785 3.2.2〜3.2.3）。
pub fn canonicalize_ref(json: &Value) -> Vec<u8> {
    let mut out = String::new();
    write_value(json, &mut out);
    out.into_bytes()
}

fn write_value(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => write_number(n, out),
        Value::String(s) => write_string(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_value(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            // 鍵は UTF-16 の符号単位の順（3.2.3）
            keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_string(k, out);
                out.push(':');
                write_value(&m[*k], out);
            }
            out.push('}');
        }
    }
}

/// 3.2.2.2：`\b \t \n \f \r \" \\`、他の制御文字は `\u00xx`。
fn write_string(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{8}' => out.push_str("\\b"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\u{c}' => out.push_str("\\f"),
            '\r' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// 3.2.2.3：ES6 の Number.prototype.toString と同じ表記。
fn write_number(n: &serde_json::Number, out: &mut String) {
    if let Some(i) = n.as_i64() {
        out.push_str(&i.to_string());
        return;
    }
    if let Some(u) = n.as_u64() {
        out.push_str(&u.to_string());
        return;
    }
    let f = n.as_f64().unwrap_or(0.0);
    out.push_str(&es6_number(f));
}

/// Rust の最短の往復表記を ES6（Number.prototype.toString）の形に直す：
/// 1e21 以上と 1e-6 未満は指数（`1e+21`、`1e-7`）、それ以外は固定。最短の桁が2つある時は偶数の方（RFC 8785 付録 B「round to even」）。
pub(crate) fn es6_number(f: f64) -> String {
    if f == 0.0 {
        return "0".to_string();
    }
    let abs = f.abs();
    if abs >= 1e21 || abs < 1e-6 {
        let s = shortest_even(f, true); // 例 "1e21", "1.5e-7", "-1e21"
        let (mant, exp) = s.split_once('e').unwrap();
        let exp: i32 = exp.parse().unwrap();
        let sign = if exp < 0 { "-" } else { "+" };
        format!("{mant}e{sign}{}", exp.abs())
    } else {
        shortest_even(f, false)
    }
}

/// Rust の `{}`／`{:e}` の最短表記（最短の候補のうち正確な値に最も近い物）。正確な値が、末尾の桁を ±1 した同じ長さの
/// 候補とのちょうど真ん中の時だけ、偶数の方を採る（ECMA-262 の Number::toString の注2：最も近い候補、同点の時だけ偶数。
/// RFC 8785 付録 B の「Round to even」。core-store の段1設計 決め71）。
fn shortest_even(f: f64, exp_form: bool) -> String {
    let s = if exp_form {
        format!("{:e}", f)
    } else {
        format!("{}", f)
    };
    let (mant, tail) = match s.split_once('e') {
        Some((m, e)) => (m.to_string(), format!("e{e}")),
        None => (s.clone(), String::new()),
    };
    let Some(last) = mant.chars().last().and_then(|c| c.to_digit(10)) else {
        return s;
    };
    if last % 2 == 0 {
        return s;
    }
    // 倍精度の正確な十進の値は高々767桁なので、800桁まで出せば末尾は0になる
    let exact = sci(&format!("{:.800e}", f));
    let mut head = mant.clone();
    head.pop();
    for alt in [last - 1, last + 1] {
        if alt > 9 {
            continue;
        }
        let cand = format!("{head}{alt}{tail}");
        // 2つの候補の真ん中（1桁足して5）。小数点が無ければ小数点を足す
        let point = if head.contains('.') { "" } else { "." };
        let mid = format!("{head}{}{point}5{tail}", last.min(alt));
        if cand.parse::<f64>().ok() == Some(f) && sci(&mid) == exact {
            return cand;
        }
    }
    s
}

/// 十進の字（符号・小数点・`e` の指数を含み得る）を、先頭と末尾の0を除いた有効の桁と、先頭の桁の十の冪に。
fn sci(s: &str) -> (String, i32) {
    let s = s.trim_start_matches('-');
    let (m, e) = match s.split_once('e') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (s, 0),
    };
    let (int, frac) = m.split_once('.').unwrap_or((m, ""));
    let all = format!("{int}{frac}");
    let lead = all.len() - all.trim_start_matches('0').len();
    let digits = all
        .trim_start_matches('0')
        .trim_end_matches('0')
        .to_string();
    (digits, int.len() as i32 - 1 - lead as i32 + e)
}
