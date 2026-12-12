// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! `00_RIGHTS.json`：ODRL 2.2 の Offer（第5章 3.6。段1設計 7）。

use core_common::ids::WorkId;
use serde_json::{json, Map, Value};
use uuid::Uuid;

use crate::enclosure::{Holder, Party};
use crate::scope::{Addon, Base, PermittedScope};
use crate::BASE_URL;

pub const ODRL_CONTEXT: &str = "http://www.w3.org/ns/odrl.jsonld";
pub const NRSD_NS: &str = "https://c2pa4cosplayer.nrsd.jp/ns/odrl/";

pub fn policy_uri(batch_id: &Uuid) -> String {
    format!("{BASE_URL}id/policy/{batch_id}")
}
pub fn notice_uri(code: &str) -> String {
    format!("{BASE_URL}id/notice/{code}")
}
pub fn work_uri(id: &WorkId) -> String {
    format!("{BASE_URL}id/work/{}", id.display())
}

fn party(p: &Party) -> Value {
    json!({"@type": "Party", "uid": notice_uri(&p.notice_code), "name": p.handle})
}

fn constraint(left: &str, op: &str, right: Value) -> Value {
    json!({"leftOperand": left, "operator": op, "rightOperand": right})
}

/// 第5章 3.6 の表の対応。
pub fn offer(
    scope: &PermittedScope,
    batch_id: &Uuid,
    holder: &Holder,
    work_ids: &[WorkId],
) -> Value {
    let mut permission = vec![
        json!({"action": "display"}),
        json!({"action": "reproduce",
               "constraint": [constraint("purpose", "eq", json!("nrsd:personalDeviceStorage"))]}),
    ];
    if scope.base == Base::P2 {
        permission.push(json!({"action": "print",
            "constraint": [constraint("purpose", "eq", json!("nrsd:personalUse"))]}));
    }
    if scope.has(Addon::A1) {
        permission.push(json!({"action": "distribute",
            "constraint": [constraint("nrsd:longEdgePixels", "lteq", json!(1080)),
                           constraint("payAmount", "eq", json!(0))],
            "duty": [{"action": "attribute"}]}));
    }
    if scope.has(Addon::A2) {
        permission.push(json!({"action": "modify",
            "constraint": [constraint("purpose", "eq", json!("nrsd:personalUse"))]}));
    }
    if scope.has(Addon::A3) {
        for a in ["nrsd:aiTraining", "nrsd:aiInference", "nrsd:dataMining"] {
            permission.push(json!({"action": a}));
        }
    }
    let mut prohibition = vec![
        json!({"action": "nrsd:commercialUse"}),
        json!({"action": "nrsd:removeProvenance"}),
    ];
    if !scope.has(Addon::A1) {
        prohibition.push(json!({"action": "distribute"}));
    }
    if !scope.has(Addon::A2) {
        prohibition.push(json!({"action": "modify"}));
    }
    if !scope.has(Addon::A3) {
        for a in ["nrsd:aiTraining", "nrsd:aiInference", "nrsd:dataMining"] {
            prohibition.push(json!({"action": a}));
        }
    }
    let mut obj = Map::new();
    obj.insert(
        "@context".into(),
        json!([ODRL_CONTEXT, {"nrsd": NRSD_NS, "name": "https://schema.org/name"}]),
    );
    obj.insert("@type".into(), json!("Offer"));
    // 拡張の語（`nrsd:`）は profile で宣言する（ODRL 2.2 の 3。公開ページの ns/odrl/profile.ttl。段1設計 決め22）
    obj.insert("profile".into(), json!(NRSD_NS));
    obj.insert("uid".into(), json!(policy_uri(batch_id)));
    obj.insert(
        "assigner".into(),
        json!({"@type": "Party", "uid": notice_uri(&holder.notice_code.display()), "name": holder.handle}),
    );
    if let Some(g) = &holder.grantor {
        obj.insert("nrsd:grantor".into(), party(g));
    }
    if let Some(c) = &holder.co_rights_holder {
        obj.insert("nrsd:coRightsHolder".into(), party(c));
    }
    // 対象はその一括処理の作品の集まり1つ（AssetCollection）。作品は partOf で属する（ODRL 2.2 の 2.2.2。方針の水準に
    // 対象を2つ以上置くと、入れ子の義務（A1 の attribute）が対象を2つ持つ。段1設計 決め22 の (d)）
    obj.insert(
        "target".into(),
        json!({
            "@type": "AssetCollection",
            "uid": format!("{}#works", policy_uri(batch_id)),
            "@reverse": {"partOf": work_ids
                .iter()
                .map(|w| json!({"@type": "Asset", "uid": work_uri(w)}))
                .collect::<Vec<_>>()},
        }),
    );
    obj.insert("nrsd:scope".into(), json!(scope.short()));
    obj.insert("permission".into(), Value::Array(permission));
    obj.insert("prohibition".into(), Value::Array(prohibition));
    Value::Object(obj)
}

/// 整形した JSON（LF）。
pub fn render(offer: &Value) -> String {
    let mut s = serde_json::to_string_pretty(offer).expect("json");
    s.push('\n');
    s
}
