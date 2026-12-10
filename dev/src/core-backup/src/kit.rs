// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 緊急キット（第8章 5.1。B-243）：PDF/A-2u＋PDF/UA-1、1枚、3言語。回復の鍵の QR と文字、置き場、戻し方、引き継ぐ人への手順。

use core_common::error::Event;
use core_common::text::Lang;
use core_common::url::AppUrl;
use core_image::encode::{EncodeSettings, Encoder};
use core_image::{Format, Image};
use core_render::pdf::{Archival, DocKind, Krilla, PdfDocument, PdfWriter, Section};
use core_render::Fonts;

use crate::bak;
use crate::destinations::Dest;

/// QR を PNG に（1モジュール4画素、静かな領域4モジュール）。
pub fn qr_png(secret: &str) -> Result<Vec<u8>, Event> {
    let code = core_common::qr::encode(&AppUrl::Recovery {
        age_secret_key: zeroize::Zeroizing::new(secret.to_string()),
    })?;
    let scale = 4u32;
    let quiet = 4u32;
    let size = (code.width + quiet * 2) * scale;
    let mut rgb = vec![255u8; (size * size * 3) as usize];
    for y in 0..code.width {
        for x in 0..code.width {
            if code.modules[(y * code.width + x) as usize] {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let px = (x + quiet) * scale + dx;
                        let py = (y + quiet) * scale + dy;
                        let i = ((py * size + px) * 3) as usize;
                        rgb[i] = 0;
                        rgb[i + 1] = 0;
                        rgb[i + 2] = 0;
                    }
                }
            }
        }
    }
    Encoder::encode(
        &Image::new_rgb8(size, size, rgb),
        Format::Png,
        &EncodeSettings::for_social(),
        None,
    )
}

/// 緊急キットの文の鍵（文言のファイル。第10章 5「中心が組む定型の文」。段1設計 決め26）。
pub const KIT_KEYS: [&str; 11] = [
    "title",
    "intro",
    "recovery_key",
    "destinations",
    "not_set",
    "col_kind",
    "col_location",
    "how_to_restore",
    "restore_steps",
    "successor_title",
    "successor_steps",
];

fn t(lang: Lang, key: &str) -> String {
    core_common::text::text(
        &format!("core.backup.kit.{key}"),
        &std::collections::BTreeMap::new(),
        lang,
    )
}

fn sections_for(lang: Lang, secret: &str, dests: &[Dest], app_version: &str) -> Vec<Section> {
    let mut s = vec![
        Section::Heading {
            level: 1,
            text: t(lang, "title"),
        },
        Section::Paragraph(t(lang, "intro")),
        Section::Heading {
            level: 2,
            text: t(lang, "recovery_key"),
        },
        Section::Paragraph(secret.to_string()),
        Section::Heading {
            level: 2,
            text: t(lang, "destinations"),
        },
    ];
    if dests.is_empty() {
        s.push(Section::Paragraph(t(lang, "not_set")));
    } else {
        s.push(Section::Table {
            header: vec![t(lang, "col_kind"), t(lang, "col_location")],
            rows: dests
                .iter()
                .map(|d| {
                    vec![
                        match &d.kind {
                            crate::destinations::DestKind::Removable { label } => {
                                format!("USB/{label}")
                            }
                            crate::destinations::DestKind::CloudFolder { provider } => {
                                format!("Cloud/{provider}")
                            }
                            crate::destinations::DestKind::Device { device_id } => {
                                format!("Device/{device_id}")
                            }
                        },
                        d.path.to_string_lossy().into_owned(),
                    ]
                })
                .collect(),
        });
    }
    s.push(Section::Heading {
        level: 2,
        text: t(lang, "how_to_restore"),
    });
    s.push(Section::Paragraph(t(lang, "restore_steps")));
    s.push(Section::Heading {
        level: 2,
        text: t(lang, "successor_title"),
    });
    s.push(Section::Paragraph(t(lang, "successor_steps")));
    s.push(Section::Paragraph(format!(
        "c2pa4cosplayer {app_version} / {}",
        core_common::clock::local_today()
    )));
    s
}

pub struct EmergencyKit;

impl EmergencyKit {
    /// B-243：秘密鍵は印刷にだけ。`fonts` は同梱のフォント。
    pub fn emergency_kit(
        secret: &str,
        dests: &[Dest],
        fonts: &Fonts,
        app_version: &str,
    ) -> Result<Vec<u8>, Event> {
        let png = qr_png(secret)?;
        let mut sections = Vec::new();
        for (i, lang) in [Lang::Ja, Lang::ZhHans, Lang::En].into_iter().enumerate() {
            let mut s = sections_for(lang, secret, dests, app_version);
            if i == 0 {
                s.insert(
                    4,
                    Section::Figure {
                        png: png.clone(),
                        alt: "QR: c2pa4cosplayer://recovery".into(),
                        width_pt: 150.0,
                    },
                );
            }
            sections.extend(s);
        }
        let d = core_common::clock::local_today();
        let doc = PdfDocument {
            kind: DocKind::EmergencyKit,
            title: format!(
                "{} / {} / {}",
                t(Lang::En, "title"),
                t(Lang::Ja, "title"),
                t(Lang::ZhHans, "title")
            ),
            lang: Lang::Ja,
            archival: Archival::A2u,
            sections,
            embedded: vec![],
            created: (d.year() as u16, u8::from(d.month()), d.day()),
        };
        Krilla.pdf_a(fonts, &doc).map_err(|f| {
            tracing::error!(error = %f, "emergency kit pdf");
            bak(1)
        })
    }
}
