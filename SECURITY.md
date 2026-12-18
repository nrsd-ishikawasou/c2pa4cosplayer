<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
SPDX-License-Identifier: Apache-2.0
-->

# Security policy / 脆弱性の報告 / 安全漏洞报告

[日本語](#日本語) · [中文](#中文) · [English](#english)

## 日本語

### 対象の版

直しは常に新しい版として配ります（基本設計 第11章 5.3）。古い版を個別に直すことはしません。利用者の記録を損なう誤りや脆弱性のある版は、参照情報の「最低限の版」で署名と登録を止めて更新を求めます（第9章 4.2）。報告の前に、アプリが最新の版であることを確かめてください。

### 報告の方法

脆弱性は公開の場（Issues、Discussions、SNS）に書かないでください。次のどちらかで、非公開で送ってください。

1. GitHub の「Security」タブの「Report a vulnerability」（private vulnerability reporting）。
2. 電子メール：nrsd.ishikawa@gmail.com

書いてほしいこと：影響を受けるアプリの版と OS、再現の手順、分かっていれば影響の範囲。写真・記録・あなたの個人情報は添えないでください。

### NRSD がすること

- 受け取ったことを 7 日以内に返します（第1章 18.1 の目安）。
- 直した版を出すまで、内容を公開しません（disclosure は修正の版の公開と同時）。
- 同梱する部品の脆弱性は、影響の有無を VEX（CSAF 2.0 または CycloneDX）として公開ページの `security` の頁に載せ、アプリの「お知らせ」でも知らせます。

### 関連する場所

- `https://c2pa4cosplayer.nrsd.jp/.well-known/security.txt`（RFC 9116）
- `https://c2pa4cosplayer.nrsd.jp/ja/security`（方針と VEX）

## 中文

### 支持的版本

修正始终以新版本发布（基本设计 第11章 5.3），不单独修补旧版本。对于会损坏用户记录的错误或存在漏洞的版本，会通过参考信息的「最低版本」停止其签名与登记并要求更新（第9章 4.2）。报告前请先确认应用已是最新版本。

### 报告方式

请不要在公开场所（Issues、Discussions、社交网络）披露漏洞。请通过以下任一方式私下发送：

1. GitHub「Security」标签页中的「Report a vulnerability」（private vulnerability reporting）。
2. 电子邮件：nrsd.ishikawa@gmail.com

请写明：受影响的应用版本与操作系统、复现步骤、已知的影响范围。请勿附上照片、记录或您的个人信息。

### NRSD 的处理

- 收到后 7 天内回复确认（第1章 18.1 的目标）。
- 在修正版本发布之前不公开内容（disclosure 与修正版本同时进行）。
- 所含第三方组件的漏洞，会以 VEX（CSAF 2.0 或 CycloneDX）说明是否受影响，发布在公开页面的 `security` 页，并通过应用内「通知」告知。

### 相关位置

- `https://c2pa4cosplayer.nrsd.jp/.well-known/security.txt`（RFC 9116）
- `https://c2pa4cosplayer.nrsd.jp/zh/security`（政策与 VEX）

## English

### Supported versions

Fixes are always shipped as a new release (Basic Design, Chapter 11, 5.3); older versions are not patched individually. A version with a bug that damages users' records, or with a vulnerability, is stopped from signing and registering through the "minimum version" in the reference information, which asks for an update (Chapter 9, 4.2). Please make sure the app is up to date before reporting.

### How to report

Do not disclose vulnerabilities in public places (Issues, Discussions, social media). Use one of the private channels:

1. "Report a vulnerability" on the repository's Security tab (GitHub private vulnerability reporting).
2. Email: nrsd.ishikawa@gmail.com

Please include the affected app version and OS, steps to reproduce, and the impact if known. Do not attach photos, your records or personal information.

### What NRSD does

- Acknowledges receipt within 7 days (target set in Chapter 1, 18.1 of the Basic Design).
- Keeps the report confidential until a fixed release is published (disclosure happens together with the fix).
- Publishes the exploitability of vulnerabilities in bundled components as VEX (CSAF 2.0 or CycloneDX) on the `security` page of the public site and in the app's "Notices".

### Related locations

- `https://c2pa4cosplayer.nrsd.jp/.well-known/security.txt` (RFC 9116)
- `https://c2pa4cosplayer.nrsd.jp/en/security` (policy and VEX)
