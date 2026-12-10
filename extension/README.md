<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 証拠を残す / Keep evidence / 保存证据

[日本語](#日本語) · [English](#english) · [中文](#中文)

## 日本語

ブラウザの拡張（Chrome の系統と Firefox。Manifest V3）。押し釦1つで、表示中のページの URL・日時・ページ全体の画面の画像・HTML と画像を、各ファイルのハッシュ付きの WACZ（`.wacz`）に保存し、c2pa4cosplayer のアプリに渡します（基本設計 第6章 2.2.2）。

- 権限は `activeTab`・`scripting`・`downloads` だけ。サイトには何も送りません（画像はページ自身と同じ要求で取ります）。保存の場所はダウンロードの場所の `c2pa4cosplayer/` の下。
- 保存の後、`c2pa4cosplayer://import?path=…` でアプリに場所を渡します（アプリが起動していなければ OS が起動します）。渡らない時は、アプリの「転載を登録」で `.wacz` を選ぶか、監視のフォルダーに置きます。
- Chrome の系統では 64MB を超える WACZ は保存できません（data URL の上限）。アプリの「転載を登録」でページの記録を取ってください。
- 形式：WACZ 1.1.1（`archive/data.warc.gz`、`indexes/index.cdx`、`pages/pages.jsonl`、`screenshots/`、`datapackage.json`、`datapackage-digest.json`）。`datapackage.json` の `software` は `nrsd-capture/<版> (<ブラウザ>/<版>)`。拡張は鍵を持たないので `signedData` は空で、署名と時刻証明はアプリが取り込みの時に付けます。
- アプリとの互換は `dev/compat.yaml`。

### 店への提出に要る物

- 名前・説明：`_locales/`（日・英・中）。権限の理由：上のとおり（`activeTab`：押した時のページだけ、`scripting`：ページの HTML と画像を読む、`downloads`：保存と、保存が終わった時にこの拡張の名前の決まりに合うファイルだけをブラウザに絞らせて確かめること。他のダウンロードの記録は受け取らない）。
- プライバシーポリシーの頁：公開ページの `/<言語>/extension-privacy`（基本設計 第8章 3.3）。
- アイコン：`icons/`（16・32・48・128。今は仮の図形）。店の掲示の画面の画像は NRSD が撮る。
- Firefox の識別子：`capture@c2pa4cosplayer.nrsd.jp`。

### 開発

`npm install` → `npm test`（vitest）、`npm run lint`。ブラウザでは `about:debugging`（Firefox）または `chrome://extensions` の「パッケージ化されていない拡張機能を読み込む」でこのフォルダーを読みます。

## English

A browser extension (Chromium family and Firefox, Manifest V3). With one button it saves the current page's URL, time, full-page screenshot, HTML and images into a WACZ file (`.wacz`) with per-file hashes, and hands it to the c2pa4cosplayer app (Basic Design, Chapter 6, 2.2.2).

- Permissions are only `activeTab`, `scripting` and `downloads`. Nothing is sent to the site (images are fetched with the same requests the page itself makes). Files go under `c2pa4cosplayer/` in the downloads folder. When a download finishes, the extension asks the browser only for files that match its own naming pattern, so it never receives the records of other downloads.
- After saving, the location is passed to the app via `c2pa4cosplayer://import?path=…` (the OS starts the app if needed). If that fails, choose the `.wacz` in the app's "Register a repost" or put it in the watched folder.
- On Chromium browsers a WACZ larger than 64 MB cannot be saved (data URL limit). Record the page from the app instead.
- Format: WACZ 1.1.1 (`archive/data.warc.gz`, `indexes/index.cdx`, `pages/pages.jsonl`, `screenshots/`, `datapackage.json`, `datapackage-digest.json`). `software` in `datapackage.json` is `nrsd-capture/<version> (<Browser>/<version>)`. The extension holds no key, so `signedData` is empty; the app adds the signature and timestamp on import.
- Compatibility with the app: `dev/compat.yaml`.

### For store submission

- Name and description: `_locales/` (ja, en, zh_CN). Permission justification as above. Privacy policy page: `/<lang>/extension-privacy` on the public site. Icons: `icons/` (placeholder shapes for now). Firefox ID: `capture@c2pa4cosplayer.nrsd.jp`.

### Development

`npm install`, then `npm test` (vitest) and `npm run lint`. Load this folder as an unpacked extension (`about:debugging` in Firefox, `chrome://extensions` in Chromium).

## 中文

浏览器扩展（Chromium 系与 Firefox，Manifest V3）。一键将当前页面的 URL、时间、整页截图、HTML 与图片保存为带每个文件哈希的 WACZ 文件（`.wacz`），并交给 c2pa4cosplayer 应用（基本设计 第6章 2.2.2）。

- 权限仅 `activeTab`、`scripting`、`downloads`。不向网站发送任何内容（图片以页面自身相同的请求获取）。文件保存在下载文件夹的 `c2pa4cosplayer/` 下。下载完成时，只让浏览器筛出符合本扩展命名规则的文件，不接收其他下载的记录。
- 保存后通过 `c2pa4cosplayer://import?path=…` 把位置交给应用（未启动时由操作系统启动）。若未能交付，请在应用的“登记转载”中选择该 `.wacz`，或放入监视文件夹。
- Chromium 系浏览器无法保存超过 64 MB 的 WACZ（data URL 的上限）。请改用应用记录页面。
- 格式：WACZ 1.1.1。`datapackage.json` 的 `software` 为 `nrsd-capture/<版本> (<浏览器>/<版本>)`。扩展不持有密钥，`signedData` 为空，签名与时间戳由应用在导入时添加。
- 与应用的兼容：`dev/compat.yaml`。

### 提交应用商店所需

- 名称与说明：`_locales/`。权限理由同上。隐私政策页：公开页面的 `/<语言>/extension-privacy`。图标：`icons/`（目前为临时图形）。Firefox 标识：`capture@c2pa4cosplayer.nrsd.jp`。

### 开发

`npm install`，然后 `npm test`（vitest）与 `npm run lint`。以“加载未打包的扩展”读取此文件夹。
