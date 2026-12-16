<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# Changelog

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The extension is versioned independently of the app (Semantic Versioning). Compatibility with the app is in `dev/compat.yaml`.

## [Unreleased]

### Fixed

- 日本語：Chrome の最低の版を 116 から 121 に上げた。Chrome 121 より前は、MV3 で `background.scripts` を持つ拡張を読み込まない（Firefox のために書く鍵）。
- English: Raised the minimum Chrome version from 116 to 121. Before Chrome 121, Chrome refuses to load a Manifest V3 extension that has `background.scripts` (the key written for Firefox).
- 中文：将 Chrome 的最低版本由 116 提高到 121。Chrome 121 之前不加载带有 `background.scripts`（为 Firefox 写的键）的 MV3 扩展。
- 日本語：Firefox のデータの宣言（`data_collection_permissions`。必須：`websiteContent`・`browsingActivity`）を足し、Firefox の最低の版を 140 にした。利用者が押した時に表示中のページの中身と URL を読み、端末に保存して端末のアプリへ渡すため（AMO の方針は端末のアプリへ渡すデータも送りとする）。NRSD や第三者には何も送らない。
- English: Added the Firefox data declaration (`data_collection_permissions`; required: `websiteContent`, `browsingActivity`) and raised the minimum Firefox version to 140. When the user presses the button, the extension reads the current page's content and URL, saves them on the device and hands them to the app on the same device (AMO's policy counts data passed to a native application as transmission). Nothing is sent to NRSD or third parties.
- 中文：添加了 Firefox 的数据声明（`data_collection_permissions`。必需：`websiteContent`、`browsingActivity`），并将 Firefox 的最低版本提高到 140。用户按下按钮时，扩展读取当前页面的内容与 URL，保存在设备上并交给同一设备上的应用（AMO 的政策把交给本机应用的数据也视为传输）。不向 NRSD 或第三方发送任何内容。

## [1.0.0] - 2026-10-10

### Added

- 日本語：押し釦1つで、表示中のページの URL・日時・ページ全体の画面の画像・HTML と画像を WACZ 1.1.1（ハッシュ付き）に保存し、`c2pa4cosplayer://import` でアプリに渡す。権限は `activeTab`・`scripting`・`downloads` だけ。
- English: One button saves the current page's URL, time, full-page screenshot, HTML and images as a WACZ 1.1.1 file with hashes and hands it to the app via `c2pa4cosplayer://import`. Permissions: `activeTab`, `scripting`, `downloads` only.
- 中文：一键将当前页面的 URL、时间、整页截图、HTML 与图片保存为带哈希的 WACZ 1.1.1，并通过 `c2pa4cosplayer://import` 交给应用。权限仅 `activeTab`、`scripting`、`downloads`。
