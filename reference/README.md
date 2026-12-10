<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 参照情報の原稿（`reference/src/`）

運営者ツール（`nrsd-operator`。基本設計 第1章 19）が、ここの原稿から参照情報の包み（第8章 3.4）を作って `site/` に書く。包みの形は `dev/schemas/nrsd.ref.*.json`。

| 置き場 | 中身 | 受ける節 |
|---|---|---|
| `platforms.yaml` | 投稿先・事業者の窓口（著作権、第22条の方法による窓口、肖像・プライバシー）、判定のホスト名と経路、プロフィールの上限、C2PA の残存、判定の試験の URL | 第7章 2.1、第8章 3.4、第2章 2.2、第3章 10.3 |
| `laws.yaml` | 各国法の参照先（要旨、法務調査の番号、出典） | 第7章 4、第12章 3.2 |
| `deadlines.yaml`、`holidays.yaml` | 手続の期限と、営業日の数えに使う祝日 | 第7章 6.3 |
| `tsa.yaml` | 時刻証明の事業者と信頼の起点 | 第3章 4 |
| `relays.yaml` | 直接の接続の中継 | 第8章 3.4、第1章 12 |
| `notices.yaml`、`minimum-version.yaml`、`terms.yaml` | お知らせ、最低限の版、規約の版 | 第10章 G-21、第9章 4.2、第12章 4.3 |
| `clearurls.json` | 追跡の引数の規則（NRSD の原稿） | 第1章 10.10 |
| `vex.json` | 部品の脆弱性の勧告（OASIS CSAF 2.0 の VEX。形 `nrsd.ref.vex/1`）。勧告がある時だけ置き、無い間は置かない。置く時は第11章 5.3 の製品の木を持つ | 第11章 5.3 |
| `rdap-bootstrap/` | IANA の RDAP の一覧の写し（`nrsd-operator iana` で差分を見て更新） | 第8章 3.4、第7章 2.2 |
| `templates/<種類>.<言語>.md` | 申立てのひな形（`dmca`・`cn_notice`・`jp_form_a`・`hosting`・`portrait`） | 第7章 3.3 |
| `texts/` | 同封文書の文言（`common`・`country.<国>`・`scope`）と告知の文例（`notice`） | 第5章 3.7・4・6.1・6.3、2.1 |
| `terms/<言語>.md` | 利用規約とプライバシーポリシー | 第12章 4・5 |

- 文言・ひな形・規約は、前書きの `reviewed_by`・`reviewed_at` が空の間は下書き（第5章 4、第7章 3.3、第12章 4）。
- 日本語が正で、英語・中国語は NRSD が確認した訳（第5章 4）。
