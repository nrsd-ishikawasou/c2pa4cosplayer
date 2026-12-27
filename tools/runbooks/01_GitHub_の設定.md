<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 01 GitHub の設定（第8章 3.5 の表）

画面で行う物と、`tools/github_settings.sh`（`gh api`）で当てる物に分ける。先に `tools/github_settings.sh --dry-run` で呼び出しを見る。

## 画面で行う（組織とアカウント）
1. 組織：NRSD の組織のアカウントを作り、所有者を2人にする（置けるまでは1人。本人の2つ目のアカウントは使わない）。組織の設定で全員に二段階の認証を求める。リポジトリを組織へ移したら、持ち主の名（`github.com/<名>/c2pa4cosplayer`、`<名>.github.io/c2pa4cosplayer`、`--owner <名>` 等）を組織の名に替える。替える所は、repo-check の試験 `owner_name_is_the_same_everywhere` が挙げる全部のファイル（README、`site/src`、CHANGELOG、REUSE.toml、Flatpak の定めと metainfo、殻の取得先）。`cargo run -p refbuild -- build` で公開ページを作り直し、この試験で食い違いが無いことを見る（P-11 段1設計 決め17・21）。移すのは最初の正式版の前にする。GitHub は移したリポジトリの Pages を転送しないので、前に出した版は、更新するまで2つ目の取得先が働かない。
2. 二段階の認証：パスキーまたはセキュリティキーを2本以上（1本は別の場所）と、時刻の一回きりの番号のアプリ。SMS は使わない。回復の番号（16個）は紙に写して金庫へ。認証用の SSH 鍵と登録済みの端末も回復の要素として持つ。
3. 他の事業者（Apple Developer・Azure（どちらもコード署名の資格を使うと決めた時だけ。第9章 3.1）、阿里云、Chrome Web Store、AMO、DNS の登録事業者）も同じ守り。所有者は GitHub と同じ2人。
4. 組織を失った時の備え：公開リポジトリの写し（`git clone --mirror`）を運営者の PC に保つ（半年ごとに更新）。
5. リリースの CI の環境（`release`）と `tuf-online` の環境を作り、秘密を置く（第11章 8.3）：`release` にはコード署名の資格（Windows・macOS）と公証の資格（どれも使うと決めた時だけ置く。置かなければ Windows は署名なし、macOS はアドホックの署名で組む。組の一部だけを置くと release は「署名の形」の段で止まる。第9章 3.1）、`tuf-online` には TUF の snapshot・timestamp の鍵のファイルとその合言葉（04）と、ミラーの `tuf/` だけに書ける AccessKey。`release` の deployment branches and tags は、タグ `v*` と枝 `main` に限る（正式版はタグで、プレビュー版は main から手で起こす。第11章 8.3）。GitHub の画面では Settings → Environments → New environment で作り、Deployment branches and tags を「Selected branches and tags」にして2つを足し、Environment secrets に秘密を置く。`tuf-online` の deployment branches and tags は枝 `main` だけ（pages.yml は main で動く）。
   - macOS の自己署名の証明書（任意・無料。同じ証明書で署名した版どうしは、更新の後に鍵束の確かめが出ない。第9章 3.1）：運営者の PC で `tools/macos_self_signed_cert.sh <置き場> "NRSD c2pa4cosplayer self-signed"` を流し、印字のとおり `release` に `NRSD_MACOS_SELF_SIGNED_P12`（`cert.p12` の base64）・`NRSD_MACOS_SELF_SIGNED_PASSWORD`・`NRSD_MACOS_SELF_SIGNED_IDENTITY` を置く。Developer ID の資格の組が全部在る時はそちらが先に使われる。`cert.p12` と `password.txt` は運営者の PC の外に出さず、漏れたら作り直して3つを置き直す（第11章 8.3）。期限（10年）の前に作り直す。

## gh api で当てる（`tools/github_settings.sh [--dry-run] <owner/repo>`）
- Issues・Discussions・Wiki・Projects を無効にする（指摘は電子メールだけ。第10章 9）。
- 改変できないリリース（immutable releases）を有効にする。
- private vulnerability reporting を有効にする（SECURITY.md と対）。
- workflow の GITHUB_TOKEN の既定を読むだけにし、workflow が PR を作る許しを入れる（scorecard.yml が Scorecard の結果の PR を作る。個人のアカウントのリポジトリでは既定で切れている）。
- 主の枝 `main` の規則：削除と強制の書き換えの禁止、引き込みの要求を経る、CI の確かめ `check` が通ること（名前は P-10 の CI の定義に合わせる）。
- `v*` のタグの規則：作成・削除・更新を所有者（admin）に限る。

## 確かめ
- `gh api /repos/<owner/repo>/rulesets` で2つの規則が `active`。
- `gh api /repos/<owner/repo>/private-vulnerability-reporting` と `/immutable-releases` が有効。
- `gh api /repos/<owner/repo>/actions/permissions/workflow` が `default_workflow_permissions: read` と `can_approve_pull_request_reviews: true`。
- Security タブに「Report a vulnerability」が出る（実機で見る。P-11 の未確認）。

## CI の環境（P-10。第11章 8.3）

- environment `release`（`v*` のタグの正式版の CI と、主の枝から手で起こすプレビュー版の CI が使う）：secret は3つの組で、どれも任意（組ごとに全部を置くか、1つも置かない。段5）。Windows の署名の組：`AZURE_CLIENT_ID`・`AZURE_TENANT_ID`・`AZURE_SUBSCRIPTION_ID`（Artifact Signing の OIDC。Azure 側で GitHub の federated credential を `repo:<owner/repo>:environment:release` に限る）、`NRSD_ARTIFACT_SIGNING_ACCOUNT`・`NRSD_CERTIFICATE_PROFILE`。macOS の Developer ID の組：`APPLE_CERTIFICATE_P12`（base64）・`APPLE_CERTIFICATE_PASSWORD`・`APPLE_SIGNING_IDENTITY`・`APPLE_TEAM_ID`・`APPLE_API_ISSUER`・`APPLE_API_KEY`・`APPLE_API_KEY_BASE64`。macOS の自己署名の組：`NRSD_MACOS_SELF_SIGNED_P12`（base64）・`NRSD_MACOS_SELF_SIGNED_PASSWORD`・`NRSD_MACOS_SELF_SIGNED_IDENTITY`。deployment branches and tags は、タグ `v*` と枝 `main`（段5）。
- environment `tuf-online`（pages.yml の `tuf` job）：`NRSD_ONLINE_KEY_B64`（online の鍵のファイルの base64。04）・`NRSD_ONLINE_KEY_PASSWORD`、`OSS_BUCKET`・`OSS_ENDPOINT`・`OSS_TUF_ACCESS_KEY_ID`・`OSS_TUF_ACCESS_KEY_SECRET`（`tuf/` の接頭辞にだけ書ける鍵。03）。
- environment `github-pages`：Pages の source を「GitHub Actions」にし、custom domain `c2pa4cosplayer.nrsd.jp`（DNS の CNAME。第8章 3.1）。
- 更新の電子署名の鍵・参照情報の電子署名の鍵・TUF の root・targets の鍵・ミラーの配布物の鍵は CI に置かない（DD-11-13）。
