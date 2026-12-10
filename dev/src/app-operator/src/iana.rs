// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! IANA の RDAP のブートストラップ（段1設計 5。第8章 3.4）。取得は core-net、差分は core-ref の `Writer::iana_bootstrap_diff`。

use core_common::error::Event;
use core_net::headers::Headers;
use core_net::http::Http;
use core_net::limits::Target;
use core_ref::writer::Diff;
use core_ref::Writer;
use serde_json::Value;
use url::Url;

use crate::r#ref;
use crate::workspace::Workspace;

/// RFC 7484 の登録簿。
pub const BOOTSTRAP: [(&str, &str); 3] = [
    ("ipv4", "https://data.iana.org/rdap/ipv4.json"),
    ("ipv6", "https://data.iana.org/rdap/ipv6.json"),
    ("dns", "https://data.iana.org/rdap/dns.json"),
];

/// 原稿の rdap-bootstrap の形（dev/schemas の `nrsd.ref.rdap-bootstrap.1.json`）。
pub const RDAP_SCHEMA: &str = "nrsd.ref.rdap-bootstrap/1";

pub struct IanaBootstrap;

impl IanaBootstrap {
    /// 3つとも取る。2xx でない・JSON でない物があれば NET-006。
    pub fn fetch(http: &Http, app_version: &str) -> Result<Vec<(String, Value)>, Event> {
        let mut out = Vec::new();
        for (name, url) in BOOTSTRAP {
            let u = Url::parse(url).map_err(|_| r#ref(13))?;
            let r = http.fetch(Target::Reference, &u, &Headers::for_app(app_version))?;
            if r.status != 200 {
                return Err(Event::new(core_common::error::Category::NET, 6));
            }
            let v: Value = serde_json::from_slice(&r.body)
                .map_err(|_| Event::new(core_common::error::Category::NET, 6))?;
            if v.get("services").is_none() {
                return Err(Event::new(core_common::error::Category::NET, 6));
            }
            out.push((name.to_string(), v));
        }
        Ok(out)
    }

    /// 原稿の `rdap-bootstrap/<名前>.json` との差分（無ければ全部が added）。
    pub fn diff(ws: &Workspace, fetched: &[(String, Value)]) -> Vec<(String, Diff)> {
        fetched
            .iter()
            .map(|(name, v)| {
                let current: Value =
                    std::fs::read(ws.src().join("rdap-bootstrap").join(format!("{name}.json")))
                        .ok()
                        .and_then(|b| serde_json::from_slice(&b).ok())
                        .unwrap_or_else(|| serde_json::json!({ "services": [] }));
                (name.clone(), Writer::iana_bootstrap_diff(v, &current))
            })
            .collect()
    }

    /// 採る：原稿に置く。書いたファイルの相対パスを返す。形は記録の書き口で確かめて書く（`schema` の欄の無い形なので
    /// 名前を渡す。core-store の段1設計 決め17、本ブロックの段1設計 決め20）。
    pub fn accept(ws: &Workspace, fetched: &[(String, Value)]) -> Result<Vec<String>, Event> {
        let dir = ws.src().join("rdap-bootstrap");
        std::fs::create_dir_all(&dir).map_err(|_| r#ref(14))?;
        let schema = core_store::schema::Schema::new();
        let mut written = Vec::new();
        for (name, v) in fetched {
            schema.write_record(&dir.join(format!("{name}.json")), RDAP_SCHEMA, v)?;
            written.push(format!("rdap-bootstrap/{name}.json"));
        }
        Ok(written)
    }
}
