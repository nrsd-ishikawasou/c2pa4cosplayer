// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! RFC 6902 の差分（第4章 10.3）。自前の最小の実装（段2設計 jsonpatch）。

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "op", rename_all = "lowercase")]
pub enum Op {
    Add {
        path: String,
        #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
        value: Value,
    },
    Remove {
        path: String,
    },
    Replace {
        path: String,
        #[cfg_attr(feature = "specta", specta(type = core_common::specta::Unknown))]
        value: Value,
    },
}

fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}
fn unescape(key: &str) -> String {
    key.replace("~1", "/").replace("~0", "~")
}

/// `a` から `b` への差分。オブジェクトは再帰、配列は丸ごと置き換え。
pub fn diff(a: &Value, b: &Value) -> Vec<Op> {
    let mut out = Vec::new();
    diff_at("", a, b, &mut out);
    out
}

fn diff_at(path: &str, a: &Value, b: &Value, out: &mut Vec<Op>) {
    match (a, b) {
        (Value::Object(ma), Value::Object(mb)) => {
            for (k, va) in ma {
                let p = format!("{path}/{}", escape(k));
                match mb.get(k) {
                    Some(vb) => diff_at(&p, va, vb, out),
                    None => out.push(Op::Remove { path: p }),
                }
            }
            for (k, vb) in mb {
                if !ma.contains_key(k) {
                    out.push(Op::Add {
                        path: format!("{path}/{}", escape(k)),
                        value: vb.clone(),
                    });
                }
            }
        }
        _ if a != b => out.push(Op::Replace {
            path: path.to_string(),
            value: b.clone(),
        }),
        _ => {}
    }
}

fn parent_and_key(path: &str) -> Option<(Vec<String>, String)> {
    if path.is_empty() {
        return None;
    }
    let mut parts: Vec<String> = path.split('/').skip(1).map(unescape).collect();
    let key = parts.pop()?;
    Some((parts, key))
}

fn walk<'a>(root: &'a mut Value, parts: &[String]) -> Option<&'a mut Value> {
    let mut cur = root;
    for p in parts {
        cur = match cur {
            Value::Object(m) => m.get_mut(p)?,
            Value::Array(v) => v.get_mut(p.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

impl Op {
    fn path(&self) -> &str {
        match self {
            Op::Add { path, .. } | Op::Remove { path } | Op::Replace { path, .. } => path,
        }
    }
}

fn get<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    if path.is_empty() {
        return Some(root);
    }
    let mut cur = root;
    for p in path.split('/').skip(1).map(unescape) {
        cur = match cur {
            Value::Object(m) => m.get(&p)?,
            Value::Array(v) => v.get(p.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(cur)
}

/// 取り消し・やり直しの当て方（段2設計 Y10）：`ops` の各々を、今の値がその段の付けた値（逆向きの差分 `other` の
/// 同じ道の値。`remove` なら「無い」）と同じ所にだけ当てる。違う所（履歴の外で変わった・無くなった所）は今の値を残す。
pub fn apply_guarded(doc: &mut Value, ops: &[Op], other: &[Op]) {
    // まとめての手直しの段は写真の数だけの差分を持つので、道で引く表にする
    let set_by: std::collections::HashMap<&str, Option<&Value>> = other
        .iter()
        .map(|o| match o {
            Op::Add { path, value } | Op::Replace { path, value } => (path.as_str(), Some(value)),
            Op::Remove { path } => (path.as_str(), None),
        })
        .collect();
    for op in ops {
        let path = op.path();
        let same = match set_by.get(path).copied() {
            Some(e) => get(doc, path) == e,
            None => true,
        };
        if same {
            apply(doc, std::slice::from_ref(op));
        }
    }
}

/// 当てる。当たらなければ `false`（記録を壊さない）。
pub fn apply(doc: &mut Value, ops: &[Op]) -> bool {
    for op in ops {
        let ok = match op {
            Op::Replace { path, value } if path.is_empty() => {
                *doc = value.clone();
                true
            }
            Op::Add { path, value } | Op::Replace { path, value } => match parent_and_key(path) {
                Some((parts, key)) => match walk(doc, &parts) {
                    Some(Value::Object(m)) => {
                        m.insert(key, value.clone());
                        true
                    }
                    Some(Value::Array(v)) => match key.parse::<usize>() {
                        Ok(i) if i < v.len() => {
                            v[i] = value.clone();
                            true
                        }
                        Ok(i) if i == v.len() => {
                            v.push(value.clone());
                            true
                        }
                        _ => false,
                    },
                    _ => false,
                },
                None => false,
            },
            Op::Remove { path } => match parent_and_key(path) {
                Some((parts, key)) => match walk(doc, &parts) {
                    Some(Value::Object(m)) => m.remove(&key).is_some(),
                    Some(Value::Array(v)) => match key.parse::<usize>() {
                        Ok(i) if i < v.len() => {
                            v.remove(i);
                            true
                        }
                        _ => false,
                    },
                    _ => false,
                },
                None => false,
            },
        };
        if !ok {
            return false;
        }
    }
    true
}
