// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! XMP（RDF/XML）の組み立てと読み戻し（第3章 3.6。項目は表の6つと残す撮影の項目だけ）。

use quick_xml::events::Event as XEvent;
use quick_xml::Reader;

use crate::exif::CaptureFields;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RightsFields {
    pub dc_creator: Vec<String>,
    pub photoshop_credit: String,
    pub dc_rights: String,
    pub xmp_rights_web_statement: String,
    /// （言語、文）。英語が先頭。
    pub xmp_rights_usage_terms: Vec<(String, String)>,
    pub plus_licensor: Vec<String>,
    pub dc_title: String,
    pub exif_artist: String,
    pub exif_copyright: String,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// `esc` の逆（XML の5つの実体と、数値の実体）。
fn unesc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let ent = &rest[1..end];
        let rep = match ent {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            e if e.starts_with("#x") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match rep {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// EXIF の `YYYY:MM:DD HH:MM:SS` を XMP の日付（`YYYY-MM-DDTHH:MM:SS`）に。
fn xmp_date(d: &str) -> String {
    if d.len() >= 19 && d.as_bytes()[4] == b':' && d.as_bytes()[7] == b':' {
        format!("{}-{}-{}T{}", &d[0..4], &d[5..7], &d[8..10], &d[11..19])
    } else {
        d.to_string()
    }
}

/// XMP のパケット（`<?xpacket begin=...?>` 付き。末尾の余白は無し）。
pub fn build(f: &RightsFields, keep: &CaptureFields) -> String {
    let mut s = String::new();
    s.push_str("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n");
    s.push_str("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"c2pa4cosplayer\">\n");
    s.push_str(" <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    s.push_str("  <rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\" xmlns:xmpRights=\"http://ns.adobe.com/xap/1.0/rights/\" xmlns:plus=\"http://ns.useplus.org/ldf/xmp/1.0/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:tiff=\"http://ns.adobe.com/tiff/1.0/\">\n");
    if !f.dc_creator.is_empty() {
        s.push_str("   <dc:creator><rdf:Seq>");
        for c in &f.dc_creator {
            s.push_str(&format!("<rdf:li>{}</rdf:li>", esc(c)));
        }
        s.push_str("</rdf:Seq></dc:creator>\n");
    }
    if !f.photoshop_credit.is_empty() {
        s.push_str(&format!(
            "   <photoshop:Credit>{}</photoshop:Credit>\n",
            esc(&f.photoshop_credit)
        ));
    }
    if !f.dc_rights.is_empty() {
        s.push_str(&format!("   <dc:rights><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:rights>\n", esc(&f.dc_rights)));
    }
    if !f.xmp_rights_web_statement.is_empty() {
        s.push_str(&format!(
            "   <xmpRights:WebStatement>{}</xmpRights:WebStatement>\n",
            esc(&f.xmp_rights_web_statement)
        ));
    }
    if !f.xmp_rights_usage_terms.is_empty() {
        s.push_str("   <xmpRights:UsageTerms><rdf:Alt>");
        for (i, (lang, text)) in f.xmp_rights_usage_terms.iter().enumerate() {
            if i == 0 {
                s.push_str(&format!(
                    "<rdf:li xml:lang=\"x-default\">{}</rdf:li>",
                    esc(text)
                ));
            }
            s.push_str(&format!(
                "<rdf:li xml:lang=\"{}\">{}</rdf:li>",
                esc(lang),
                esc(text)
            ));
        }
        s.push_str("</rdf:Alt></xmpRights:UsageTerms>\n");
    }
    if !f.plus_licensor.is_empty() {
        s.push_str("   <plus:Licensor><rdf:Seq>");
        for u in &f.plus_licensor {
            s.push_str(&format!("<rdf:li rdf:parseType=\"Resource\"><plus:LicensorURL>{}</plus:LicensorURL></rdf:li>", esc(u)));
        }
        s.push_str("</rdf:Seq></plus:Licensor>\n");
    }
    if !f.dc_title.is_empty() {
        s.push_str(&format!("   <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>\n", esc(&f.dc_title)));
    }
    if let Some(d) = &keep.date_time_original {
        s.push_str(&format!(
            "   <xmp:CreateDate>{}</xmp:CreateDate>\n",
            esc(&xmp_date(d))
        ));
    }
    if let Some(m) = &keep.make {
        s.push_str(&format!("   <tiff:Make>{}</tiff:Make>\n", esc(m)));
    }
    if let Some(m) = &keep.model {
        s.push_str(&format!("   <tiff:Model>{}</tiff:Model>\n", esc(m)));
    }
    s.push_str("  </rdf:Description>\n </rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>");
    s
}

/// 読み戻し。要素の名前（接頭辞つき）で拾う。
pub fn parse(xml: &str) -> (RightsFields, CaptureFields) {
    let mut f = RightsFields::default();
    let mut keep = CaptureFields::default();
    let mut reader = Reader::from_str(xml);
    // 要素ごとに（名前、xml:lang）を積み、文字と実体の参照は閉じるまで溜める（quick-xml は実体を別の事象で返す）
    let mut stack: Vec<(String, Option<String>)> = Vec::new();
    let mut cur = String::new();
    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf) {
            Ok(XEvent::Start(e)) => {
                let name = e.name().as_ref().to_string();
                let lang = e
                    .attributes()
                    .flatten()
                    .find(|a| a.key.as_ref() == "xml:lang")
                    .map(|a| a.value.into_owned());
                stack.push((name, lang));
                cur.clear();
            }
            Ok(XEvent::Text(t)) => cur.push_str(&unesc(t.into_inner().as_ref())),
            Ok(XEvent::GeneralRef(r)) => cur.push_str(&unesc(&format!("&{};", r.into_inner()))),
            Ok(XEvent::End(_)) => {
                let Some((name, lang)) = stack.pop() else {
                    break;
                };
                let text = cur.trim().to_string();
                cur.clear();
                if text.is_empty() {
                    buf.clear();
                    continue;
                }
                let in_li = name == "rdf:li";
                let parent = if name.starts_with("rdf:") {
                    stack
                        .iter()
                        .rev()
                        .find(|(n, _)| !n.starts_with("rdf:"))
                        .map(|(n, _)| n.clone())
                        .unwrap_or_default()
                } else {
                    name.clone()
                };
                match parent.as_str() {
                    "dc:creator" => f.dc_creator.push(text),
                    "photoshop:Credit" => f.photoshop_credit = text,
                    "dc:rights" => f.dc_rights = text,
                    "xmpRights:WebStatement" => f.xmp_rights_web_statement = text,
                    "xmpRights:UsageTerms" if in_li => {
                        if let Some(l) = lang {
                            if l != "x-default" {
                                f.xmp_rights_usage_terms.push((l, text));
                            }
                        }
                    }
                    "plus:LicensorURL" => f.plus_licensor.push(text),
                    "dc:title" => f.dc_title = text,
                    "xmp:CreateDate" => keep.date_time_original = Some(text),
                    "tiff:Make" => keep.make = Some(text),
                    "tiff:Model" => keep.model = Some(text),
                    _ => {}
                }
            }
            Ok(XEvent::Eof) | Err(_) => break,
            _ => {}
        }
        buf.clear();
    }
    (f, keep)
}

/// 場所の項目があるか（除去の報告）。
pub(crate) fn has_place_names(xml: &str) -> bool {
    [
        "photoshop:City",
        "photoshop:Country",
        "photoshop:State",
        "Iptc4xmpCore:Location",
        "Iptc4xmpExt:LocationShown",
        "Iptc4xmpExt:LocationCreated",
    ]
    .iter()
    .any(|k| xml.contains(k))
}
