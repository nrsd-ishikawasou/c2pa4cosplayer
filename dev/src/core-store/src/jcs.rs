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

/// Rust の `{}`／`{:e}` の最短表記。末尾の桁が奇数で、その桁を ±1 した同じ長さの表記も同じ値に戻るなら偶数の方を採る。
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
    for alt in [last.wrapping_sub(1), last + 1] {
        if alt > 9 {
            continue;
        }
        let mut m = mant.clone();
        m.pop();
        m.push(char::from_digit(alt, 10).unwrap());
        let cand = format!("{m}{tail}");
        if cand.parse::<f64>().ok() == Some(f) {
            return cand;
        }
    }
    s
}
