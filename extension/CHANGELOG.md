<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# Changelog

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The extension is versioned independently of the app (Semantic Versioning). Compatibility with the app is in `dev/compat.yaml`.

## [Unreleased]

## [1.0.0] - 2026-10-10

### Added

- 日本語：押し釦1つで、表示中のページの URL・日時・ページ全体の画面の画像・HTML と画像を WACZ 1.1.1（ハッシュ付き）に保存し、`c2pa4cosplayer://import` でアプリに渡す。権限は `activeTab`・`scripting`・`downloads` だけ。
- English: One button saves the current page's URL, time, full-page screenshot, HTML and images as a WACZ 1.1.1 file with hashes and hands it to the app via `c2pa4cosplayer://import`. Permissions: `activeTab`, `scripting`, `downloads` only.
- 中文：一键将当前页面的 URL、时间、整页截图、HTML 与图片保存为带哈希的 WACZ 1.1.1，并通过 `c2pa4cosplayer://import` 交给应用。权限仅 `activeTab`、`scripting`、`downloads`。
