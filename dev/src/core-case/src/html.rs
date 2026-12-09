// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! HTML から `og:image` と `img` を集める（第6章 2.2。html5ever。木は作らない）。

use std::borrow::Cow;
use std::cell::{Ref, RefCell};
use std::io::Cursor;

use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::tree_builder::{ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::{Attribute, LocalName, Namespace, ParseOpts, QualName};
use url::Url;

/// 集めた候補（現れた順）。
#[derive(Default)]
pub struct Picker {
    nodes: RefCell<Vec<QualName>>,
    pub og_images: RefCell<Vec<String>>,
    pub img_srcs: RefCell<Vec<String>>,
}

impl Picker {
    pub fn new() -> Picker {
        let p = Picker::default();
        // 0 は document
        p.nodes.borrow_mut().push(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from(""),
        ));
        p
    }
}

fn attr<'a>(attrs: &'a [Attribute], name: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|a| &*a.name.local == name)
        .map(|a| &*a.value)
}

/// `srcset` の記述子（`w`・`x`）が最大の候補。
pub(crate) fn largest_of_srcset(srcset: &str) -> Option<String> {
    let mut best: Option<(f64, String)> = None;
    for cand in srcset.split(',') {
        let cand = cand.trim();
        if cand.is_empty() {
            continue;
        }
        let mut it = cand.split_whitespace();
        let Some(u) = it.next() else { continue };
        let size = it
            .next()
            .and_then(|d| {
                let (num, unit) = d.split_at(d.len().saturating_sub(1));
                let n: f64 = num.parse().ok()?;
                match unit {
                    "w" => Some(n),
                    "x" => Some(n * 1000.0),
                    _ => None,
                }
            })
            .unwrap_or(1.0);
        if best.as_ref().is_none_or(|(s, _)| size > *s) {
            best = Some((size, u.to_string()));
        }
    }
    best.map(|(_, u)| u)
}

impl TreeSink for Picker {
    type Handle = usize;
    type Output = Picker;
    type ElemName<'a> = Ref<'a, QualName>;

    fn finish(self) -> Picker {
        self
    }
    fn parse_error(&self, _msg: Cow<'static, str>) {}
    fn get_document(&self) -> usize {
        0
    }
    fn elem_name<'a>(&'a self, target: &'a usize) -> Ref<'a, QualName> {
        Ref::map(self.nodes.borrow(), |v| &v[*target])
    }
    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _flags: ElementFlags) -> usize {
        match &*name.local {
            "meta" => {
                let key = attr(&attrs, "property").or_else(|| attr(&attrs, "name"));
                if matches!(
                    key,
                    Some("og:image") | Some("og:image:url") | Some("twitter:image")
                ) {
                    if let Some(c) = attr(&attrs, "content") {
                        self.og_images.borrow_mut().push(c.trim().to_string());
                    }
                }
            }
            "img" => {
                if let Some(s) = attr(&attrs, "srcset").and_then(largest_of_srcset) {
                    self.img_srcs.borrow_mut().push(s);
                } else if let Some(s) = attr(&attrs, "src") {
                    self.img_srcs.borrow_mut().push(s.trim().to_string());
                }
            }
            _ => {}
        }
        let mut v = self.nodes.borrow_mut();
        v.push(name);
        v.len() - 1
    }
    fn create_comment(&self, _text: StrTendril) -> usize {
        self.push_dummy()
    }
    fn create_pi(&self, _target: StrTendril, _data: StrTendril) -> usize {
        self.push_dummy()
    }
    fn append(&self, _parent: &usize, _child: NodeOrText<usize>) {}
    fn append_based_on_parent_node(
        &self,
        _element: &usize,
        _prev_element: &usize,
        _child: NodeOrText<usize>,
    ) {
    }
    fn append_doctype_to_document(
        &self,
        _name: StrTendril,
        _public_id: StrTendril,
        _system_id: StrTendril,
    ) {
    }
    fn get_template_contents(&self, _target: &usize) -> usize {
        self.push_dummy()
    }
    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }
    fn set_quirks_mode(&self, _mode: QuirksMode) {}
    fn append_before_sibling(&self, _sibling: &usize, _new_node: NodeOrText<usize>) {}
    fn add_attrs_if_missing(&self, _target: &usize, _attrs: Vec<Attribute>) {}
    fn remove_from_parent(&self, _target: &usize) {}
    fn reparent_children(&self, _node: &usize, _new_parent: &usize) {}
}

impl Picker {
    fn push_dummy(&self) -> usize {
        let mut v = self.nodes.borrow_mut();
        v.push(QualName::new(
            None,
            Namespace::from(""),
            LocalName::from(""),
        ));
        v.len() - 1
    }
}

/// `og:image` → `img` の順、重複を除き、相対は `base` で解決して最初の `limit` 件。
pub(crate) fn pick_images(html: &[u8], base: &Url, limit: usize) -> Vec<Url> {
    let picker = html5ever::parse_document(Picker::new(), ParseOpts::default())
        .from_utf8()
        .read_from(&mut Cursor::new(html))
        .unwrap_or_else(|_| Picker::new());
    let mut out: Vec<Url> = Vec::new();
    let cands: Vec<String> = picker
        .og_images
        .borrow()
        .iter()
        .chain(picker.img_srcs.borrow().iter())
        .cloned()
        .collect();
    for c in cands {
        if c.starts_with("data:") {
            continue;
        }
        let Ok(u) = base.join(&c) else { continue };
        if !matches!(u.scheme(), "http" | "https") {
            continue;
        }
        if out.iter().any(|o| o == &u) {
            continue;
        }
        out.push(u);
        if out.len() >= limit {
            break;
        }
    }
    out
}

/// 画像があるか（第6章 6.2 の「画像の有無」）。
pub(crate) fn has_images(html: &[u8]) -> bool {
    let picker = html5ever::parse_document(Picker::new(), ParseOpts::default())
        .from_utf8()
        .read_from(&mut Cursor::new(html))
        .unwrap_or_else(|_| Picker::new());
    let n = picker.og_images.borrow().len() + picker.img_srcs.borrow().len();
    n > 0
}
