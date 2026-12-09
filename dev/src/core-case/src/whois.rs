// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 誰が、どこで（第6章 5）。DNS、RDAP（IP とドメイン）、逆引き、ICP 備案号。すべて WARC に残す。

use std::net::IpAddr;

use core_common::error::Event;
use core_net::dns::Dns;
use core_net::headers::Headers;
use core_net::http::Http;
use core_net::limits::Target;
use serde_json::Value;
use url::Url;

use crate::model::{DomainRdap, IpRdap, RdapBootstrap, WhoisResult};
use crate::now_rfc3339;
use crate::warc::WarcFile;

pub struct Whois<'a> {
    pub http: Option<&'a Http>,
    pub dns: Option<&'a Dns>,
    pub app_version: String,
}

/// 逆引きする IP の数の上限。
const REVERSE_MAX: usize = 4;

fn parse_cidr(s: &str) -> Option<(u128, u8, bool)> {
    let (addr, len) = s.split_once('/')?;
    let len: u8 = len.parse().ok()?;
    match addr.parse::<IpAddr>().ok()? {
        IpAddr::V4(a) => Some((u32::from(a) as u128, len, true)),
        IpAddr::V6(a) => Some((u128::from(a), len, false)),
    }
}

fn in_prefix(ip: IpAddr, cidr: &str) -> Option<u8> {
    let (net, len, v4) = parse_cidr(cidr)?;
    let (addr, bits) = match ip {
        IpAddr::V4(a) if v4 => (u32::from(a) as u128, 32u32),
        IpAddr::V6(a) if !v4 => (u128::from(a), 128u32),
        _ => return None,
    };
    if len == 0 {
        return Some(0);
    }
    let shift = bits - len as u32;
    ((addr >> shift) == (net >> shift)).then_some(len)
}

/// IANA の `services`（[[接頭辞], [URL]]）から最長一致の窓口の URL。
pub(crate) fn rdap_base_for_ip(bootstrap: &Value, ip: IpAddr) -> Option<String> {
    let mut best: Option<(u8, String)> = None;
    for svc in bootstrap.get("services")?.as_array()? {
        let keys = svc.get(0)?.as_array()?;
        let urls = svc.get(1)?.as_array()?;
        for k in keys {
            if let Some(len) = k.as_str().and_then(|c| in_prefix(ip, c)) {
                if best.as_ref().is_none_or(|(l, _)| len > *l) {
                    if let Some(u) = urls.iter().find_map(|u| u.as_str()) {
                        best = Some((len, u.to_string()));
                    }
                }
            }
        }
    }
    best.map(|(_, u)| u)
}

/// TLD の窓口の URL。
pub(crate) fn rdap_base_for_domain(bootstrap: &Value, host: &str) -> Option<String> {
    let tld = host.rsplit('.').next()?.to_ascii_lowercase();
    for svc in bootstrap.get("services")?.as_array()? {
        let keys = svc.get(0)?.as_array()?;
        let urls = svc.get(1)?.as_array()?;
        if keys
            .iter()
            .any(|k| k.as_str().is_some_and(|t| t.eq_ignore_ascii_case(&tld)))
        {
            return urls.iter().find_map(|u| u.as_str()).map(|s| s.to_string());
        }
    }
    None
}

fn vcard_values(entity: &Value, prop: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(items) = entity
        .get("vcardArray")
        .and_then(|v| v.get(1))
        .and_then(|v| v.as_array())
    {
        for it in items {
            if it.get(0).and_then(|n| n.as_str()) == Some(prop) {
                if let Some(v) = it.get(3).and_then(|v| v.as_str()) {
                    out.push(v.to_string());
                }
            }
        }
    }
    out
}

fn has_role(entity: &Value, role: &str) -> bool {
    entity
        .get("roles")
        .and_then(|r| r.as_array())
        .is_some_and(|r| r.iter().any(|x| x.as_str() == Some(role)))
}

/// 入れ子の entities を全部辿る。
fn entities<'a>(v: &'a Value, out: &mut Vec<&'a Value>) {
    if let Some(es) = v.get("entities").and_then(|e| e.as_array()) {
        for e in es {
            out.push(e);
            entities(e, out);
        }
    }
}

fn abuse_contacts(v: &Value) -> (Vec<String>, Vec<String>) {
    let mut es = Vec::new();
    entities(v, &mut es);
    let mut email = Vec::new();
    let mut tel = Vec::new();
    for e in es.iter().filter(|e| has_role(e, "abuse")) {
        email.extend(vcard_values(e, "email"));
        tel.extend(vcard_values(e, "tel"));
    }
    email.dedup();
    tel.dedup();
    (email, tel)
}

fn registrant_name(v: &Value) -> Option<String> {
    let mut es = Vec::new();
    entities(v, &mut es);
    es.iter()
        .find(|e| has_role(e, "registrant"))
        .and_then(|e| vcard_values(e, "fn").into_iter().next())
}

fn event_date(v: &Value, action: &str) -> Option<String> {
    v.get("events")?
        .as_array()?
        .iter()
        .find(|e| e.get("eventAction").and_then(|a| a.as_str()) == Some(action))
        .and_then(|e| e.get("eventDate").and_then(|d| d.as_str()))
        .map(|s| s.to_string())
}

impl Whois<'_> {
    fn rdap_get(&self, url: &str, sink: &mut WarcFile) -> Result<(u16, Value), Event> {
        let http = self
            .http
            .ok_or_else(|| Event::new(core_common::error::Category::NET, 9))?;
        let u = Url::parse(url).map_err(|_| Event::new(core_common::error::Category::NET, 6))?;
        let h = Headers::for_app(&self.app_version).with_accept("application/rdap+json");
        let at = now_rfc3339();
        let r = http.fetch_recorded(Target::Rdap, &u, &h)?;
        sink.response(&r.response, &at, r.truncated)?;
        let v: Value = serde_json::from_slice(&r.response.body).unwrap_or(Value::Null);
        Ok((r.response.status, v))
    }

    /// ④の調査。`html_tail` は ICP 備案号を探す本文の末尾。
    pub fn lookup(
        &self,
        url: &Url,
        bootstrap: &RdapBootstrap,
        html: Option<&[u8]>,
        sink: &mut WarcFile,
    ) -> WhoisResult {
        let host = url.host_str().unwrap_or("").to_ascii_lowercase();
        let mut out = WhoisResult {
            host: host.clone(),
            ..Default::default()
        };
        let mut ips: Vec<IpAddr> = Vec::new();
        match host.parse::<IpAddr>() {
            Ok(ip) => ips.push(ip),
            Err(_) => {
                if let Some(dns) = self.dns {
                    let at = now_rfc3339();
                    match dns.resolve(&host) {
                        Ok(ans) => {
                            out.dns.a = ans.a.iter().map(|a| a.to_string()).collect();
                            out.dns.aaaa = ans.aaaa.iter().map(|a| a.to_string()).collect();
                            for (i, raw) in ans.raw.iter().enumerate() {
                                let ty = if i == 0 { "A" } else { "AAAA" };
                                let _ = sink.resource(
                                    &format!("dns:{host}?type={ty}"),
                                    "application/dns-message",
                                    raw.clone(),
                                    &at,
                                );
                            }
                            ips.extend(ans.a.iter().copied());
                            ips.extend(ans.aaaa.iter().copied());
                        }
                        Err(e) => out.failures.push(format!("dns {}", e.number_text())),
                    }
                    for ip in ips.iter().take(REVERSE_MAX) {
                        let at = now_rfc3339();
                        match dns.reverse(*ip) {
                            Ok(ans) => {
                                out.dns.ptr.push((ip.to_string(), ans.ptr.clone()));
                                for raw in &ans.raw {
                                    let _ = sink.resource(
                                        &format!("dns:{ip}?type=PTR"),
                                        "application/dns-message",
                                        raw.clone(),
                                        &at,
                                    );
                                }
                            }
                            Err(e) => out.failures.push(format!("ptr {ip} {}", e.number_text())),
                        }
                    }
                } else {
                    out.failures.push("dns NET-009".to_string());
                }
            }
        }
        // IP の RDAP（IPv4 と IPv6 の最初の1つずつ）
        let mut targets: Vec<IpAddr> = Vec::new();
        if let Some(v4) = ips.iter().find(|i| i.is_ipv4()) {
            targets.push(*v4);
        }
        if let Some(v6) = ips.iter().find(|i| i.is_ipv6()) {
            targets.push(*v6);
        }
        for ip in targets {
            let boot = if ip.is_ipv4() {
                &bootstrap.ipv4
            } else {
                &bootstrap.ipv6
            };
            let Some(base) = rdap_base_for_ip(boot, ip) else {
                out.failures.push(format!("rdap {ip} no-bootstrap"));
                continue;
            };
            let url = format!("{}ip/{ip}", base.trim_end_matches('/').to_string() + "/");
            match self.rdap_get(&url, sink) {
                Ok((status, v)) => {
                    let (abuse_email, abuse_tel) = abuse_contacts(&v);
                    let asn = v
                        .get("arin_originas0_originautnums")
                        .and_then(|a| a.as_array())
                        .map(|a| a.iter().filter_map(|x| x.as_u64()).collect())
                        .unwrap_or_default();
                    out.ip_rdap.push(IpRdap {
                        ip: ip.to_string(),
                        rdap_url: url,
                        http_status: status,
                        name: v.get("name").and_then(|s| s.as_str()).map(String::from),
                        handle: v.get("handle").and_then(|s| s.as_str()).map(String::from),
                        country: v.get("country").and_then(|s| s.as_str()).map(String::from),
                        range: match (
                            v.get("startAddress").and_then(|s| s.as_str()),
                            v.get("endAddress").and_then(|s| s.as_str()),
                        ) {
                            (Some(a), Some(b)) => Some(format!("{a}-{b}")),
                            _ => None,
                        },
                        org: registrant_name(&v),
                        abuse_email,
                        abuse_tel,
                        asn,
                    });
                }
                Err(e) => out.failures.push(format!("rdap {ip} {}", e.number_text())),
            }
        }
        // ドメインの RDAP
        if host.parse::<IpAddr>().is_err() {
            if let Some(base) = rdap_base_for_domain(&bootstrap.dns, &host) {
                let url = format!(
                    "{}domain/{host}",
                    base.trim_end_matches('/').to_string() + "/"
                );
                match self.rdap_get(&url, sink) {
                    Ok((status, v)) => {
                        let mut d = DomainRdap {
                            rdap_url: url,
                            http_status: status,
                            ldh_name: v.get("ldhName").and_then(|s| s.as_str()).map(String::from),
                            registered: event_date(&v, "registration"),
                            expires: event_date(&v, "expiration"),
                            status: v
                                .get("status")
                                .and_then(|s| s.as_array())
                                .map(|a| {
                                    a.iter()
                                        .filter_map(|x| x.as_str().map(String::from))
                                        .collect()
                                })
                                .unwrap_or_default(),
                            ..Default::default()
                        };
                        let mut es = Vec::new();
                        entities(&v, &mut es);
                        if let Some(reg) = es.iter().find(|e| has_role(e, "registrar")) {
                            d.registrar = vcard_values(reg, "fn").into_iter().next();
                            // 登録事業者の RDAP（related）を1回だけ辿る
                            if let Some(link) = reg
                                .get("links")
                                .and_then(|l| l.as_array())
                                .and_then(|ls| {
                                    ls.iter().find(|l| {
                                        l.get("rel").and_then(|r| r.as_str()) == Some("related")
                                    })
                                })
                                .and_then(|l| l.get("href").and_then(|h| h.as_str()))
                            {
                                d.registrar_rdap_url = Some(link.to_string());
                                if let Ok((_, rv)) = self.rdap_get(link, sink) {
                                    let (e, t) = abuse_contacts(&rv);
                                    d.abuse_email = e;
                                    d.abuse_tel = t;
                                    if d.registrar.is_none() {
                                        let mut res = Vec::new();
                                        entities(&rv, &mut res);
                                        d.registrar = res
                                            .iter()
                                            .find(|e| has_role(e, "registrar"))
                                            .and_then(|e| vcard_values(e, "fn").into_iter().next());
                                    }
                                }
                            }
                        }
                        if d.abuse_email.is_empty() {
                            let (e, t) = abuse_contacts(&v);
                            d.abuse_email = e;
                            d.abuse_tel = t;
                        }
                        out.domain_rdap = Some(d);
                    }
                    Err(e) => out
                        .failures
                        .push(format!("rdap domain {}", e.number_text())),
                }
            } else {
                out.failures.push("rdap domain no-bootstrap".to_string());
            }
        }
        out.icp = html.and_then(find_icp);
        out
    }
}

/// ページの末尾（後ろ 64KB）から ICP 備案号（第6章 5）。
pub(crate) fn find_icp(html: &[u8]) -> Option<String> {
    let start = html.len().saturating_sub(64 * 1024);
    let tail = String::from_utf8_lossy(&html[start..]);
    let re = regex::Regex::new(
        r"([京津沪渝冀晋蒙辽吉黑苏浙皖闽赣鲁豫鄂湘粤桂琼川贵云藏陕甘青宁新])ICP[备證证]?\s*(\d{6,9})号(-\d+)?",
    )
    .ok()?;
    re.captures(&tail)
        .map(|c| c.get(0).map(|m| m.as_str().to_string()).unwrap_or_default())
}
