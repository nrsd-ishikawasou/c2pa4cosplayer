// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! B-293：OS の既定のブラウザ・ファイルの選択（第1章 6.2、第10章 8）。

use std::path::PathBuf;

use core_common::error::Event;

use crate::guard::Guard;
use crate::App;

/// 外部の URL は利用者が押した時に OS の既定のブラウザで開く（第1章 6.2）。`http`・`https` だけ。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn open_url(app: &App, url: &str) -> Result<(), Event> {
    let u = url::Url::parse(url).map_err(|_| crate::inp(7))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(crate::inp(7));
    }
    app.os.open_url(url)
}

/// QR の画像を読む（G-18 の相手を追加、G-20 の端末をつなぐ。第2章 5.5。段1設計 決め66、段2設計 項13）：PNG・JPEG
/// の画像の QR を読み、アプリの URL の字句を返す。種類（相手・端末）の確かめは受ける命令が行う（2か所で確かめない）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn decode_qr_image(app: &App, image: &std::path::Path) -> Result<String, Event> {
    Guard::scope(app, image)?;
    let img = core_image::Decoder::decode(image)?;
    Ok(core_common::qr::decode(&img.to_pixels8())?.to_url())
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn pick_files(app: &App, filter: &[&str]) -> Vec<PathBuf> {
    let v = app.os.pick_files(filter);
    Guard::allow(app, &v);
    v
}

#[cfg_attr(feature = "bindings", specta::specta)]
pub fn pick_folder(app: &App) -> Option<PathBuf> {
    let p = app.os.pick_folder()?;
    Guard::allow(app, std::slice::from_ref(&p));
    Some(p)
}

/// 始めの場所を決めてフォルダーを選ぶ（訂正版の置き場所。第5章 2.4。段1設計 決め51）。始めの場所は窓の開く所だけで、
/// 範囲に足すのは利用者が選んだフォルダー。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn pick_folder_from(app: &App, start: &std::path::Path) -> Option<PathBuf> {
    let p = app.os.pick_folder_from(start)?;
    Guard::allow(app, std::slice::from_ref(&p));
    Some(p)
}

/// B-293：落とされたファイル（殻の `dropped` の本体。`OsBridgeOps::drop`）。
#[cfg_attr(feature = "bindings", specta::specta)]
pub fn dropped(app: &App, paths: Vec<PathBuf>, screen: Option<String>) {
    crate::osbridge::OsBridgeOps::drop(app, &paths, screen.as_deref());
}
