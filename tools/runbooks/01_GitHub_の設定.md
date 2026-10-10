<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 01 GitHub の設定（第8章 3.5 の表）

画面で行う物と、`tools/github_settings.sh`（`gh api`）で当てる物に分ける。先に `tools/github_settings.sh --dry-run` で呼び出しを見る。

## 画面で行う（組織とアカウント）
1. 組織：NRSD の組織のアカウントを作り、所有者を2人にする（置けるまでは1人。本人の2つ目のアカウントは使わない）。組織の設定で全員に二段階の認証を求める。
2. 二段階の認証：パスキーまたはセキュリティキーを2本以上（1本は別の場所）と、時刻の一回きりの番号のアプリ。SMS は使わない。回復の番号（16個）は紙に写して金庫へ。認証用の SSH 鍵と登録済みの端末も回復の要素として持つ。
3. 他の事業者（Apple Developer、Azure、阿里云、Chrome Web Store、AMO、DNS の登録事業者）も同じ守り。所有者は GitHub と同じ2人。
4. 組織を失った時の備え：公開リポジトリの写し（`git clone --mirror`）を運営者の PC に保つ（半年ごとに更新）。
5. リリースの CI の環境（`release`）と `tuf-online` の環境を作り、秘密を置く（第11章 8.3）：`release` にはコード署名の資格（Windows・macOS）と公証の資格、`tuf-online` には TUF の snapshot・timestamp の鍵の合言葉と、ミラーの `tuf/` だけに書ける AccessKey。環境は `v*` のタグの時だけ使えるようにする。

## gh api で当てる（`tools/github_settings.sh [--dry-run] <owner/repo>`）
- Issues・Discussions・Wiki・Projects を無効にする（指摘は電子メールだけ。第10章 9）。
- 改変できないリリース（immutable releases）を有効にする。
- private vulnerability reporting を有効にする（SECURITY.md と対）。
- 主の枝 `main` の規則：削除と強制の書き換えの禁止、引き込みの要求を経る、CI の確かめ `check` が通ること（名前は P-10 の CI の定義に合わせる）。
- `v*` のタグの規則：作成・削除・更新を所有者（admin）に限る。

## 確かめ
- `gh api /repos/<owner/repo>/rulesets` で2つの規則が `active`。
- `gh api /repos/<owner/repo>/private-vulnerability-reporting` と `/immutable-releases` が有効。
- Security タブに「Report a vulnerability」が出る（実機で見る。P-11 の未確認）。
