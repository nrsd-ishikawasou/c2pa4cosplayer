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

use crate::destinations::Dest;
use crate::{bak, now};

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

fn t(lang: Lang, ja: &str, zh: &str, en: &str) -> String {
    match lang {
        Lang::Ja => ja,
        Lang::ZhHans => zh,
        Lang::En => en,
    }
    .to_string()
}

fn sections_for(lang: Lang, secret: &str, dests: &[Dest], app_version: &str) -> Vec<Section> {
    let mut s = vec![
        Section::Heading {
            level: 1,
            text: t(lang, "緊急キット", "紧急套件", "Emergency Kit"),
        },
        Section::Paragraph(t(
            lang,
            "印刷して安全な場所に保管してください。この1枚と控えのファイルがあれば、合言葉を忘れても記録を戻せます。アプリの提供者は写しを持ちません。",
            "请打印并保存在安全的地方。有这一页与备份文件，即使忘记口令也能恢复记录。应用的提供者不持有副本。",
            "Print this page and keep it in a safe place. With this page and a backup file you can restore your records even if you forget the passphrase. The provider keeps no copy.",
        )),
        Section::Heading {
            level: 2,
            text: t(lang, "回復の鍵", "恢复密钥", "Recovery key"),
        },
        Section::Paragraph(secret.to_string()),
        Section::Heading {
            level: 2,
            text: t(lang, "控えの置き場", "备份的存放处", "Where the backups are"),
        },
    ];
    if dests.is_empty() {
        s.push(Section::Paragraph(t(
            lang,
            "（未設定）",
            "（未设置）",
            "(not set)",
        )));
    } else {
        s.push(Section::Table {
            header: vec![
                t(lang, "種類", "种类", "BackupKind"),
                t(lang, "場所", "位置", "Location"),
            ],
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
        text: t(lang, "戻し方", "恢复方法", "How to restore"),
    });
    s.push(Section::Paragraph(t(
        lang,
        "1. 新しい PC にアプリを入れる。 2. 設定 > バックアップ > 戻す を開き、控えのファイル（backup-….nrsdbak）を選ぶ。 3. 合言葉、または上の回復の鍵の QR を読む。 4. 取り込んだ件数を確かめる。",
        "1. 在新电脑安装应用。 2. 打开 设置 > 备份 > 恢复，选择备份文件（backup-….nrsdbak）。 3. 输入口令，或扫描上方恢复密钥的二维码。 4. 确认导入的件数。",
        "1. Install the app on the new PC. 2. Open Settings > Backup > Restore and choose a backup file (backup-….nrsdbak). 3. Enter the passphrase, or scan the recovery key QR above. 4. Check the number of records imported.",
    )));
    s.push(Section::Heading {
        level: 2,
        text: t(
            lang,
            "引き継ぐ人へ",
            "致接手的人",
            "For the person taking over",
        ),
    });
    s.push(Section::Paragraph(t(
        lang,
        "本人が操作できなくなった時は、戻し方の 1〜3 のあと「引き継ぎとして開く」を選んでください。閲覧・証拠一式の書き出し・同封文書の再生成だけができます（新しい署名や登録はできません）。権利の帰属は判定しません。",
        "本人无法操作时，按恢复方法的 1〜3 之后选择“作为交接打开”。只能浏览、导出证据包、再生成随附文档（不能进行新的签名或登记）。不判定权利归属。",
        "If the owner can no longer operate the app, follow steps 1 to 3 and choose “Open as handover”. You can only view, export evidence packages and regenerate enclosed documents (no new signatures or registrations). Ownership of rights is not judged.",
    )));
    s.push(Section::Paragraph(format!(
        "c2pa4cosplayer {app_version} / {}",
        crate::rfc3339(now())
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
        let d = now().date();
        let doc = PdfDocument {
            kind: DocKind::EmergencyKit,
            title: "Emergency Kit / 緊急キット / 紧急套件".into(),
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
