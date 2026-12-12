// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-291：G-21〜G-23（第10章 3.7・6.3・9、第12章 6）。

use core_common::crash::CrashReport;
use core_common::error::Event;
use serde::{Deserialize, Serialize};

use crate::notices::{NoticeItem, Notices};
use crate::osbridge::OsBridgeOps;
use crate::App;

/// 指摘の宛先（第10章 9。NRSD の受け口）。
pub const FEEDBACK_TO: &str = "c2pa4cosplayer@nrsd.jp";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct Feedback {
    pub to: String,
    pub subject: String,
    pub body: String,
    /// 2,000 文字を超えれば無し（「写す」だけ）。
    pub mailto: Option<String>,
    /// 送る前に示す一文の鍵（第10章 9）。
    pub privacy_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct CrashReportView {
    pub id: String,
    pub dir: String,
    pub app_version: String,
    pub os: String,
    pub error_number: Option<String>,
    pub last_operation: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "bindings", derive(specta::Type))]
pub struct About {
    pub app_version: String,
    pub identifier: String,
    /// 自身のコード署名の発行元（B-341。未検証なら無し）。
    pub code_signer: Option<String>,
    pub reference_version: u32,
    pub notice_code: Option<String>,
    pub keys: Vec<String>,
    /// 採用した c2pa の版（DD-3-7「C2PA の仕様の版は c2pa-rs の版が出力する版に従う」。第10章 4 の R-3-2-2。段1設計 決め94）。
    pub c2pa_version: String,
    /// マニフェストのクレームの版（core-sign の `CLAIM_VERSION`）。
    pub claim_version: u8,
    /// 同期・ファイルから受けた参照情報の確かめの日付（第8章 3.4「確かめの日付が古い」の印。網から取れたら無し。段1設計 決め105）。
    #[serde(default)]
    pub reference_stale_check: Option<String>,
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn notices(app: &App) -> Vec<NoticeItem> {
    Notices::all(&app.arc())
}

/// 手元の参照情報の包みの VEX を動いている版の行で（G-23。第11章 5.3。段2設計 項7）。包みに無ければ空。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn vex_report(app: &App) -> Vec<crate::notices::VexRow> {
    app.ref_store
        .current()
        .and_then(|b| b.vex())
        .map(|doc| crate::notices::vex_rows(&doc, &app.app_version))
        .unwrap_or_default()
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn mark_read(app: &App, id: &str) -> Result<(), Event> {
    Notices::mark_read(app, id)
}

/// 画面ごとのヘルプの鍵（文言ファイルの `help.<画面>.*`。第10章 6.3）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn help(screen: &str) -> String {
    format!("help.{}", screen.to_ascii_lowercase().replace('-', "_"))
}

/// 指摘の文面（第10章 9）：種類、本文、添える情報（版・OS・直近のエラーの番号。写真・記録は添えない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn compose_feedback(app: &App, kind: &str, body: &str, attach_info: bool) -> Feedback {
    let subject = format!("[c2pa4cosplayer] {kind}");
    let mut text = body.to_string();
    if attach_info {
        text.push_str("\n\n---\n");
        text.push_str(&format!("app: {}\n", app.app_version));
        text.push_str(&format!(
            "os: {} {}\n",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        // 新しい方から10件（第1章 10.4 の初期値。段1設計 決め109）
        let errors = core_common::logging::recent_errors(core_common::logging::RECENT_ERRORS);
        if !errors.is_empty() {
            text.push_str(&format!("errors: {}\n", errors.join(", ")));
        }
    }
    Feedback {
        to: FEEDBACK_TO.into(),
        subject: subject.clone(),
        mailto: OsBridgeOps::mailto_url(FEEDBACK_TO, &subject, &text),
        body: text,
        // 第10章 9 の一文（第10章 5 の中心が選んで画面へ返す文の鍵の形。段1設計 決め95）
        privacy_key: "core.client.feedback.privacy".into(),
    }
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_mailto(app: &App, to: &str, subject: &str, body: &str) -> Result<(), Event> {
    if OsBridgeOps::mailto_url(to, subject, body).is_none() {
        return Err(crate::inp(24));
    }
    app.os.open_mailto(to, subject, body)
}

/// 落ちた時の報告（第1章 10.3）：次の起動で尋ねる。自動では送らない。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn crash_reports() -> Vec<CrashReportView> {
    let Some(cr) = CrashReport::try_global() else {
        return Vec::new();
    };
    cr.pending()
        .into_iter()
        .map(|r| CrashReportView {
            id: r.id.to_string(),
            dir: r.dir.to_string_lossy().into_owned(),
            app_version: r.extra.app_version,
            os: r.extra.os,
            error_number: r.extra.error_number,
            last_operation: r.extra.last_operation_kind,
        })
        .collect()
}

/// 「送る（電子メールに添える）」は文面を作って `keep`、「送らない」は `discard`。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn send_crash_report(app: &App, id: &str, send: bool) -> Result<Option<Feedback>, Event> {
    let cr = CrashReport::try_global().ok_or_else(|| crate::inp(24))?;
    let uuid = uuid::Uuid::parse_str(id).map_err(|_| crate::inp(24))?;
    if !send {
        cr.discard(uuid);
        return Ok(None);
    }
    cr.keep(uuid);
    let body = format!("crash report: {id}\n（minidump と extra.json を添えてください / 请附上 minidump 与 extra.json / attach minidump and extra.json）");
    Ok(Some(compose_feedback(app, "crash", &body, true)))
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn about(app: &App) -> About {
    let id = app.identity.current();
    About {
        app_version: app.app_version.clone(),
        identifier: crate::APP_IDENTIFIER.into(),
        // 自身のコード署名の発行元（B-341。G-23。段1設計 決め124）
        code_signer: crate::codesign::self_signature_info(),
        reference_version: app.ref_store.current_version(),
        notice_code: id.as_ref().map(|i| i.notice_code.display()),
        keys: id
            .map(|i| vec![format!("signing:{}", i.signing_serial)])
            .unwrap_or_default(),
        c2pa_version: core_sign::C2PA_VERSION.into(),
        claim_version: core_sign::CLAIM_VERSION,
        reference_stale_check: app.ref_store.stale_check(),
    }
}

/// リポジトリ最上位の `NOTICE`（第11章 9。アプリにも同じものを含めるため、ビルドの時に埋める）。
pub const NOTICE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../NOTICE"));

/// NOTICE と、ライセンスの一覧（同梱の `assets/licenses.txt`。無ければ NOTICE だけ）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn licenses(app: &App) -> String {
    let list = std::fs::read_to_string(app.assets_dir.join("licenses.txt")).unwrap_or_default();
    format!("{NOTICE}\n{list}")
}

/// 規約とポリシーの全文（民法第548条の3。第12章 6）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn terms_full(app: &App) -> Option<String> {
    app.ref_store
        .current()
        .and_then(|b| b.terms_text(app.lang_code()))
        .map(|d| d.body)
}
