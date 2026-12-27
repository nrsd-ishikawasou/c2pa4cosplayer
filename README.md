<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# c2pa4cosplayer

[日本語](#日本語) · [中文](#中文) · [English](#english)

## 日本語

### 1. 何ができるか

コスプレ写真を撮る人・写る人（権利者）が、売る写真・投稿する写真に自分の権利を示し、無断転載が見つかったときに対応するための PC 用アプリです。写真に C2PA 署名・見えない透かし・識別番号を入れ、許可の範囲を定めた権利文書を添え、転載を見つけたら記録と証拠を残して、相手の窓口・通知・弁護士のどれに進むかの案内と文例を出します。すべてはあなたの PC の中で完結します。アカウントもサーバーも送信もありません。

### 2. ダウンロード

<!-- dist:ja:begin -->
まだリリースはありません。初版が出たら、ここに OS ごとのリンク（Windows、macOS、Linux の AppImage と Flathub）、各配布物の SHA-256、「確かめる」頁の SHA-256 を載せます。
<!-- dist:ja:end -->

### 3. 入れ方

- 動く機械：Windows 10・Windows 11 と Linux は x86-64-v2 に対応する CPU（Intel は Nehalem（2008年）以降の Core 等と、Silvermont（2013年）以降の Atom・Pentium・Celeron。AMD は Bulldozer（2011年）以降と Jaguar（2013年）以降）。macOS は Apple の CPU。対応しない CPU では、起動の時にその旨を示して終わります。ARM の CPU の Windows（Snapdragon 等）は、Windows 11 なら x64 の変換で動きます。ARM の Windows 10 は x64 を変換しないので動きません。
- Windows 10・Windows 11：インストーラ（`.exe`）を開きます。コード署名の無い版では、Microsoft Defender SmartScreen が「Windows によって PC が保護されました」と出し、発行元は「不明な発行元」と示されます。配布物の SHA-256 が 2 の区画の値と同じ事を確かめてから（4 の方法）、［詳細情報］、次に［実行］を押します。コード署名がある版では、発行元が 4 の表の名と同じ事も確かめます。Windows 11 のスマート アプリ コントロールがオンの PC には、署名の無いアプリを入れられません（アプリごとに許す方法はありません）。管理者権限は要りません。
  ![Windows の手順 1](docs/jp/install/windows-1.png) ![Windows の手順 2](docs/jp/install/windows-2.png)
  Used with permission from Microsoft.
- macOS 13.4 以上（Apple の CPU）：DMG を開き、アプリを「アプリケーション」へ引いて入れます。DMG から直接起動すると更新ができないため、「アプリケーション」から起動してください。Apple の公証が無い版では、初めて開く時に開けない旨が出ます。その時は「システム設定」の「プライバシーとセキュリティ」を開き、［このまま開く］を押してログインのパスワードを入れます（開こうとしてから約1時間の間だけ押せます）。署名の形によっては、更新の後に初めて使う時にキーチェーンの確かめが出ます。その時はログインのパスワードを入れて［常に許可］を押します。
  ![macOS の手順 1](docs/jp/install/macos-1.png) ![macOS の手順 2](docs/jp/install/macos-2.png)
- Linux（Ubuntu 22.04 以降、Debian 12 以降）：AppImage に実行の権限を付けて起動します（`chmod +x c2pa4cosplayer*.AppImage`）。または Flathub から `jp.nrsd.c2pa4cosplayer` を入れます。
  ![Linux の手順 1](docs/jp/install/linux-1.png)

### 4. 公式版の見分け方

公式の入手先は、GitHub のリリース、ここに載せた NRSD のミラー、Flathub の3つです。他のサイトで配られているものは公式ではありません。

公式版かどうかは、配布物の SHA-256（2 の区画の値）と、下の出どころの証明・リリースの証明で確かめます。コード署名は、署名がある版だけの手がかりです。

| 見るところ | 公式版の値 |
|---|---|
| Windows のコード署名の発行元 | —（今の版はコード署名がありません。署名した版を出す時に証明書の名を書きます） |
| macOS の Developer ID のチーム名 | —（今の版は Developer ID の署名と公証がありません。署名した版を出す時にチーム名を書きます） |
| 各配布物の SHA-256 | 2 の区画（リリースごとに更新） |
| Flathub のアプリの識別子 | `jp.nrsd.c2pa4cosplayer` |

- 出どころの証明：配布物は GitHub の artifact attestations 付きで、どのソース・どの CI で作られたかを `gh attestation verify <配布物> --owner nrsd-ishikawasou` で確かめられます。
- リリースの証明：リリースは改変できない設定で出し、GitHub がリリースの証明を自動で付けます。`gh release verify v<版> -R nrsd-ishikawasou/c2pa4cosplayer` で証明と各配布物の SHA-256 を、`gh release verify-asset v<版> <配布物> -R nrsd-ishikawasou/c2pa4cosplayer` で手元のファイルがそのリリースの物かを確かめられます。
- 再現可能ビルド：配布物は `SOURCE_DATE_EPOCH` を版のコミットの日時に固定して作り、CI は2つの環境で作って署名を外した中身の SHA-256 が一致しなければリリースを止めます（道具（コンパイラ）の欠けとして宣言した関数の中の違いは除きます。下の4）。組んだ時の環境（commit、`SOURCE_DATE_EPOCH`、道具の版、OS。Linux は容器の包みの版の全部）は、各リリースの `build-env-<OS>.txt` にあります。第三者が同じ配布物を作って照らす手順：
  1. `git clone https://github.com/nrsd-ishikawasou/c2pa4cosplayer && cd c2pa4cosplayer && git checkout v<版>`
  2. `export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)`、`export RUSTFLAGS="--remap-path-prefix=$PWD=/src"`
  3. `cargo install tauri-cli@2.11.5 --locked && cargo install cargo-auditable@0.7.8 --locked`、`npm --prefix ui ci`、`tools/fetch_onnxruntime.sh`、同梱の許諾の一覧を作る：`cargo install cargo-about@0.9.2 --locked --features cli`、`( cd dev/src && cargo about generate --manifest-path app-tauri/Cargo.toml --config ../about.toml ../about.hbs -o /tmp/cargo-licenses.txt )`、`python3 tools/build_licenses.py --cargo /tmp/cargo-licenses.txt --ui ui --reuse REUSE.toml -o assets/licenses.txt`、同梱の参照情報の包みと TUF の root を置く：`python3 tools/bundle_assets.py --site site --assets assets`、`cd dev/src/app-tauri && cargo tauri build --runner ../../../tools/cargo_auditable_runner.sh`（Rust と Node の版、OS（Linux は Ubuntu 22.04 の容器）はリリースの CI の定義 `.github/workflows/release.yml` と同じにします。`RUSTFLAGS` の `--remap-path-prefix` はリポジトリの場所を `/src` に揃えます。参照情報の包みと TUF の root は版の札に入っている物を使います）
  4. 公式の配布物に署名があれば外し（Windows は `signtool remove /s`、macOS は `codesign --remove-signature`（アドホックの署名も）、Linux の AppImage は署名なし）、作った物と SHA-256 を照らします。違う時は、`tools/reproducible_compare.sh <公式の物> <作った物>` が、違いが全部 `tools/known_repro_diff.txt` に rustc の版ごとに宣言した関数（道具の欠けで、組み立てるたびに機械語が変わる）の中かを見ます（Linux の実行物。AppImage は `--appimage-extract` で中の実行物を出して比べます）。

### 5. 照合の手順（この写真の署名者は誰か）

1. 画像を公開ページの「確かめる」頁（`https://c2pa4cosplayer.nrsd.jp/ja/verify`）で開きます。頁は画像をブラウザの中だけで読み（どこへも送りません）、C2PA 署名の証明書の連なりから署名者のハンドルネーム・告知先アカウント・告知コードを示します。アプリの「確かめる」でも同じものが見えます。
2. 告知先アカウント（URL）を開き、プロフィールまたは固定の投稿に同じ告知コードがあるかを自分の目で見ます。
3. あれば「このアカウントの持ち主がこの署名鍵の持ち主である」ことの手がかりになります。なければ手がかりになりません。アプリも頁も一致・不一致を判定しません。

### 6. アプリの消し方と記録の扱い

| OS | アプリの消し方 | 消えずに残るもの |
|---|---|---|
| Windows | 「設定」の「アプリ」から、または導入の場所のアンインストーラ（アンインストーラには記録を消す欄があります。そこで消した場合も署名鍵は残ります） | `%LOCALAPPDATA%\jp.nrsd.c2pa4cosplayer` の記録と、資格情報マネージャーの署名鍵 |
| macOS | 「アプリケーション」から `.app` をゴミ箱へ | `~/Library/Application Support/jp.nrsd.c2pa4cosplayer` の記録と、キーチェーンの署名鍵 |
| Linux | AppImage のファイルを消す | `~/.local/share/jp.nrsd.c2pa4cosplayer` の記録と、Secret Service の署名鍵（または鍵のファイル） |

記録はこの PC にしかなく、入れ直せばそのまま使えます。更新の後にアプリが起動しない時は、公式の入手先から入れ直してください（記録はそのまま使えます）。記録も消したいときは、アプリを消す前に「設定」の「この端末の記録を消す」を使ってください。

記録と署名鍵はこの PC に置きます。PC の盗難や紛失に備えて、OS のディスクの暗号化を有効にしてください（Windows：設定 → プライバシーとセキュリティ → デバイスの暗号化（または BitLocker）。macOS：システム設定 → プライバシーとセキュリティ → FileVault。Linux：インストール時の LUKS）。

### 7. 関与しないこと・集めないこと

- コスプレの原作（作品・キャラクター）の権利には関与しません。守るのは、権利者が自分の写真に持つ権利だけです。
- 利用者の情報を集めません。署名鍵・写真・作品のデータ・事件の記録・証拠はあなたの PC にだけあり、NRSD は受け取りません。NRSD が受け取るのは、あなたが自分で送った指摘の電子メールだけです。
- 法的助言はしません。NRSD は法律事務所ではなく、法的な判断を保証しません。

指摘・問い合わせは電子メールでお送りください：nrsd.ishikawa@gmail.com

## 中文

### 1. 能做什么

这是一款供拍摄 cosplay 照片的人与被拍摄的人（权利人）使用的 PC 应用：在出售或发布的照片上表明自己的权利，并在发现未经许可的转载时作出应对。应用会在照片中写入 C2PA 签名、隐形水印与识别编号，附上写明许可范围的权利文书；发现转载后保存记录与证据，并给出该走对方的窗口、通知还是律师的指引与文例。一切都在您自己的电脑内完成，没有账号、没有服务器、不会上传。

### 2. 下载

<!-- dist:zh:begin -->
尚无发布。首个版本发布后，此处将列出各系统的链接（Windows、macOS、Linux 的 AppImage 与 Flathub）、各安装包的 SHA-256、「验证」页的 SHA-256，以及面向中国大陆用户的 NRSD 香港镜像直链。
<!-- dist:zh:end -->

### 3. 安装方法

- 可运行的机器：Windows 10、Windows 11 与 Linux 需要支持 x86-64-v2 的 CPU（Intel 为 Nehalem（2008年）以后的 Core 等，以及 Silvermont（2013年）以后的 Atom、Pentium、Celeron；AMD 为 Bulldozer（2011年）以后与 Jaguar（2013年）以后）。macOS 需要 Apple 芯片。在不支持的 CPU 上，启动时会显示提示并退出。ARM CPU 的 Windows（骁龙等）若为 Windows 11，可通过 x64 转译运行。ARM 的 Windows 10 不转译 x64，因此无法运行。
- Windows 10、Windows 11：打开安装程序（`.exe`）。没有代码签名的版本会让 Microsoft Defender SmartScreen 提示「Windows 已保护你的电脑」，发布者显示为「未知发布者」。请先按第 4 节的方法确认安装包的 SHA-256 与第 2 节区块中的值一致，然后点击［更多信息］、［仍要运行］。有代码签名的版本，还要确认发布者与第 4 节表中的名称一致。开启了 Windows 11「智能应用控制」的电脑无法安装没有签名的应用（无法对单个应用放行）。无需管理员权限。
  ![Windows 步骤 1](docs/cn/install/windows-1.png) ![Windows 步骤 2](docs/cn/install/windows-2.png)
  Used with permission from Microsoft.
- macOS 13.4 及以上（Apple 芯片）：打开 DMG，把应用拖入「应用程序」。直接从 DMG 启动将无法更新，请从「应用程序」启动。没有 Apple 公证的版本在首次打开时会提示无法打开。此时请打开「系统设置」中的「隐私与安全性」，点击［仍要打开］并输入登录密码（只能在尝试打开后约 1 小时内点击）。视签名方式而定，更新后首次使用时可能出现钥匙串的确认。此时请输入登录密码并点击［始终允许］。
  ![macOS 步骤 1](docs/cn/install/macos-1.png) ![macOS 步骤 2](docs/cn/install/macos-2.png)
- Linux（Ubuntu 22.04 及以上、Debian 12 及以上）：为 AppImage 添加执行权限后启动（`chmod +x c2pa4cosplayer*.AppImage`），或从 Flathub 安装 `jp.nrsd.c2pa4cosplayer`。
  ![Linux 步骤 1](docs/cn/install/linux-1.png)

### 4. 如何辨别官方版本

官方获取渠道只有三个：GitHub 的 Releases、本页列出的 NRSD 镜像、Flathub。在其他网站分发的均非官方版本。

是否为官方版本，请用安装包的 SHA-256（第 2 节区块中的值）以及下面的来源证明和发布证明来确认。代码签名只是有签名的版本才有的线索。

| 查看位置 | 官方版本的值 |
|---|---|
| Windows 代码签名的发布者 | —（当前版本没有代码签名。发布有签名的版本时写入证书名称） |
| macOS Developer ID 的团队名 | —（当前版本没有 Developer ID 签名和公证。发布有签名的版本时写入团队名） |
| 各安装包的 SHA-256 | 第 2 节的区块（每次发布更新） |
| Flathub 应用标识符 | `jp.nrsd.c2pa4cosplayer` |

- 来源证明：安装包附带 GitHub artifact attestations，可用 `gh attestation verify <安装包> --owner nrsd-ishikawasou` 确认它由哪份源代码、哪个 CI 构建。
- 发布证明：发布以不可更改的设置公开，GitHub 会自动附上发布证明。可用 `gh release verify v<版本> -R nrsd-ishikawasou/c2pa4cosplayer` 确认证明与各安装包的 SHA-256，用 `gh release verify-asset v<版本> <安装包> -R nrsd-ishikawasou/c2pa4cosplayer` 确认手头的文件是否属于该发布。
- 可复现构建：安装包以固定为版本提交时间的 `SOURCE_DATE_EPOCH` 构建；CI 在两个环境各构建一次，若去除签名后的内容 SHA-256 不一致则停止发布（作为工具（编译器）缺陷声明的函数内的差异除外，见下面第 4 步）。构建时的环境（commit、`SOURCE_DATE_EPOCH`、工具的版本、操作系统；Linux 为容器中全部软件包的版本）记录在各发布的 `build-env-<OS>.txt` 中。第三方自行构建并比对的步骤：
  1. `git clone https://github.com/nrsd-ishikawasou/c2pa4cosplayer && cd c2pa4cosplayer && git checkout v<版本>`
  2. `export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)`、`export RUSTFLAGS="--remap-path-prefix=$PWD=/src"`
  3. `cargo install tauri-cli@2.11.5 --locked && cargo install cargo-auditable@0.7.8 --locked`、`npm --prefix ui ci`、`tools/fetch_onnxruntime.sh`、生成同捆的许可证一览：`cargo install cargo-about@0.9.2 --locked --features cli`、`( cd dev/src && cargo about generate --manifest-path app-tauri/Cargo.toml --config ../about.toml ../about.hbs -o /tmp/cargo-licenses.txt )`、`python3 tools/build_licenses.py --cargo /tmp/cargo-licenses.txt --ui ui --reuse REUSE.toml -o assets/licenses.txt`、放置同捆的参考信息包与 TUF 的 root：`python3 tools/bundle_assets.py --site site --assets assets`、`cd dev/src/app-tauri && cargo tauri build --runner ../../../tools/cargo_auditable_runner.sh`（Rust 与 Node 的版本、操作系统（Linux 为 Ubuntu 22.04 容器）与发布 CI 的定义 `.github/workflows/release.yml` 保持一致。`RUSTFLAGS` 的 `--remap-path-prefix` 把仓库位置统一为 `/src`。参照信息的包与 TUF 的 root 使用版本标签中所含的文件）
  4. 若官方安装包有签名则去除（Windows 用 `signtool remove /s`，macOS 用 `codesign --remove-signature`（临时签名也去除），Linux 的 AppImage 无签名），与自行构建的结果比对 SHA-256。不一致时，`tools/reproducible_compare.sh <官方的> <自行构建的>` 会检查差异是否全部位于按 rustc 版本在 `tools/known_repro_diff.txt` 中声明的函数（因工具缺陷，每次构建机器码都会变化）内（Linux 可执行文件。AppImage 用 `--appimage-extract` 取出其中的可执行文件再比对）。

### 5. 比对步骤（这张照片的签名者是谁）

1. 在公开页面的「验证」页（`https://c2pa4cosplayer.nrsd.jp/zh/verify`）打开图片。该页只在浏览器内读取图片（不会上传），并从 C2PA 签名的证书链中显示签名者的昵称、公告账号与公告码。应用内的「验证」显示相同内容。
2. 打开公告账号（URL），亲眼确认其个人资料或置顶帖中是否有相同的公告码。
3. 有，则是「该账号的所有者即此签名密钥的所有者」的线索；没有，则不构成线索。应用与页面都不判定一致与否。

### 6. 卸载方法与记录的处理

| 系统 | 卸载方法 | 不会被删除的内容 |
|---|---|---|
| Windows | 「设置」的「应用」，或安装位置的卸载程序（卸载程序中有删除记录的选项；在那里删除时签名密钥仍会保留） | `%LOCALAPPDATA%\jp.nrsd.c2pa4cosplayer` 的记录，以及凭据管理器中的签名密钥 |
| macOS | 从「应用程序」把 `.app` 移到废纸篓 | `~/Library/Application Support/jp.nrsd.c2pa4cosplayer` 的记录，以及钥匙串中的签名密钥 |
| Linux | 删除 AppImage 文件 | `~/.local/share/jp.nrsd.c2pa4cosplayer` 的记录，以及 Secret Service 中的签名密钥（或密钥文件） |

记录只存在于这台电脑上，重新安装后可直接使用。若更新后应用无法启动，请从官方获取渠道重新安装（记录可直接使用）。若要连记录一起删除，请在卸载前使用「设置」中的「删除此设备的记录」。

记录与签名密钥保存在这台电脑上。为防电脑被盗或丢失，请开启操作系统的磁盘加密（Windows：设置 → 隐私和安全性 → 设备加密（或 BitLocker）。macOS：系统设置 → 隐私与安全性 → 文件保险箱。Linux：安装时的 LUKS）。

### 7. 不涉及的事与不收集的信息

- 不涉及 cosplay 原作（作品、角色）的权利。保护的只是权利人对自己照片所拥有的权利。
- 不收集用户信息。签名密钥、照片、作品数据、事件记录、证据只存在于您的电脑中，NRSD 不会收到。NRSD 收到的只有您自己发送的反馈邮件。
- 不提供法律意见。NRSD 不是律师事务所，不保证任何法律判断。

反馈与咨询请发送电子邮件：nrsd.ishikawa@gmail.com

## English

### 1. What it does

A desktop app for the people who take and appear in cosplay photos (the rights holders): it shows their rights on the photos they sell or post, and helps them respond when a photo is reposted without permission. The app embeds a C2PA signature, an invisible watermark and an identification number in each photo, attaches a rights document stating the permitted scope, and, when a repost is found, keeps the record and evidence and points to the platform counter, a notice or a lawyer with ready-to-use wording. Everything runs on your own computer: no account, no server, no upload.

### 2. Download

<!-- dist:en:begin -->
There is no release yet. Once the first version ships, this block will list the links per OS (Windows, macOS, Linux AppImage and Flathub), the SHA-256 of each package, and the SHA-256 of the "Verify" page.
<!-- dist:en:end -->

### 3. How to install

- Supported machines: Windows 10, Windows 11 and Linux need a CPU with x86-64-v2 (Intel Core and similar from Nehalem (2008), Intel Atom, Pentium and Celeron from Silvermont (2013), or AMD from Bulldozer (2011) and Jaguar (2013)). macOS needs Apple silicon. On an unsupported CPU, the app says so at start and exits. Windows on an ARM CPU (Snapdragon and others) runs the app through x64 emulation on Windows 11. ARM Windows 10 does not emulate x64, so the app does not run there.
- Windows 10 and Windows 11: open the installer (`.exe`). For a build without a code signature, Microsoft Defender SmartScreen says "Windows protected your PC" and shows the publisher as "Unknown publisher". Check that the SHA-256 of the package matches the value in section 2 (the method in section 4), then click "More info" and "Run anyway". For a signed build, also check that the publisher matches the name in the table in section 4. A Windows 11 PC with Smart App Control turned on cannot install an unsigned app (there is no way to allow a single app). No administrator rights are needed.
  ![Windows step 1](docs/en/install/windows-1.png) ![Windows step 2](docs/en/install/windows-2.png)
  Used with permission from Microsoft.
- macOS 13.4 or later (Apple silicon): open the DMG and drag the app into "Applications". Start it from "Applications"; an app started from the DMG cannot update itself. A build without Apple notarization cannot be opened the first time. Then open "Privacy & Security" in "System Settings", click "Open Anyway" and enter your login password (the button is there for about an hour after you try to open the app). Depending on how the build is signed, a Keychain prompt may appear the first time you use the app after an update. Then enter your login password and click "Always Allow".
  ![macOS step 1](docs/en/install/macos-1.png) ![macOS step 2](docs/en/install/macos-2.png)
- Linux (Ubuntu 22.04 or later, Debian 12 or later): make the AppImage executable and start it (`chmod +x c2pa4cosplayer*.AppImage`), or install `jp.nrsd.c2pa4cosplayer` from Flathub.
  ![Linux step 1](docs/en/install/linux-1.png)

### 4. How to tell the official build

The official sources are three: the GitHub Releases, the NRSD mirror listed here, and Flathub. Anything distributed on other sites is not official.

To tell whether a build is official, check the SHA-256 of the package (the value in the block in section 2) and the provenance and release attestations below. A code signature is only an extra clue, for builds that have one.

| Where to look | Value for the official build |
|---|---|
| Publisher of the Windows code signature | — (the current build has no code signature; the certificate name is written here when a signed build is released) |
| macOS Developer ID team name | — (the current build has no Developer ID signature or notarization; the team name is written here when a signed build is released) |
| SHA-256 of each package | the block in section 2 (updated for every release) |
| Flathub application ID | `jp.nrsd.c2pa4cosplayer` |

- Provenance: packages carry GitHub artifact attestations; `gh attestation verify <package> --owner nrsd-ishikawasou` tells you which source and which CI run produced them.
- Release attestation: releases are published as immutable, and GitHub attaches a release attestation automatically. `gh release verify v<version> -R nrsd-ishikawasou/c2pa4cosplayer` checks the attestation and lists the SHA-256 of each package; `gh release verify-asset v<version> <package> -R nrsd-ishikawasou/c2pa4cosplayer` checks that a file you have belongs to that release.
- Reproducible builds: packages are built with `SOURCE_DATE_EPOCH` fixed to the commit time of the version; CI builds twice in separate environments and stops the release if the SHA-256 of the unsigned contents differ (differences inside the functions declared as toolchain (compiler) defects are excluded; see step 4). The build environment (commit, `SOURCE_DATE_EPOCH`, tool versions, OS; on Linux, the versions of all packages in the container) is recorded in each release's `build-env-<OS>.txt`. To rebuild and compare yourself:
  1. `git clone https://github.com/nrsd-ishikawasou/c2pa4cosplayer && cd c2pa4cosplayer && git checkout v<version>`
  2. `export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)` and `export RUSTFLAGS="--remap-path-prefix=$PWD=/src"`
  3. `cargo install tauri-cli@2.11.5 --locked && cargo install cargo-auditable@0.7.8 --locked`, `npm --prefix ui ci`, `tools/fetch_onnxruntime.sh`, build the bundled license list: `cargo install cargo-about@0.9.2 --locked --features cli`, `( cd dev/src && cargo about generate --manifest-path app-tauri/Cargo.toml --config ../about.toml ../about.hbs -o /tmp/cargo-licenses.txt )`, `python3 tools/build_licenses.py --cargo /tmp/cargo-licenses.txt --ui ui --reuse REUSE.toml -o assets/licenses.txt`, place the bundled reference package and the TUF root: `python3 tools/bundle_assets.py --site site --assets assets`, `cd dev/src/app-tauri && cargo tauri build --runner ../../../tools/cargo_auditable_runner.sh` (use the same Rust and Node versions and OS as the release CI definition in `.github/workflows/release.yml`; Linux builds in an Ubuntu 22.04 container; `--remap-path-prefix` in `RUSTFLAGS` maps the repository path to `/src`; use the reference bundle and the TUF root included in the version tag)
  4. If the official package is signed, remove the signature (`signtool remove /s` on Windows, `codesign --remove-signature` on macOS, including an ad-hoc signature; the Linux AppImage is unsigned) and compare its SHA-256 with yours. If they differ, `tools/reproducible_compare.sh <official> <yours>` checks whether every difference lies inside the functions declared per rustc version in `tools/known_repro_diff.txt` (their machine code changes on every build because of a toolchain defect); this works for the Linux executable (for the AppImage, extract the executable with `--appimage-extract` first).

### 5. How to check who signed a photo

1. Open the image on the "Verify" page of the public site (`https://c2pa4cosplayer.nrsd.jp/en/verify`). The page reads the image inside your browser only (nothing is uploaded) and shows, from the certificate chain of the C2PA signature, the signer's handle, the Notice account and the Notice code. The app's "Verify" screen shows the same.
2. Open the Notice account (URL) and see for yourself whether the same Notice code appears in the profile or a pinned post.
3. If it does, that is a clue that the owner of the account owns the signing key. If not, it is no clue. Neither the app nor the page decides "match" or "mismatch".

### 6. Uninstalling and what happens to your records

| OS | How to remove the app | What stays |
|---|---|---|
| Windows | "Settings" > "Apps", or the uninstaller in the install folder (the uninstaller has an option to delete the records; the signing key stays even then) | the records in `%LOCALAPPDATA%\jp.nrsd.c2pa4cosplayer` and the signing key in Credential Manager |
| macOS | drag the `.app` from "Applications" to the Trash | the records in `~/Library/Application Support/jp.nrsd.c2pa4cosplayer` and the signing key in Keychain |
| Linux | delete the AppImage file | the records in `~/.local/share/jp.nrsd.c2pa4cosplayer` and the signing key in Secret Service (or the key file) |

Records exist only on this computer and are reused after a reinstall. If the app does not start after an update, reinstall it from an official source (the records are reused). To delete them too, use "Delete this device's records" in "Settings" before removing the app.

Records and the signing key are kept on this computer. In case it is stolen or lost, turn on the OS disk encryption (Windows: Settings → Privacy & security → Device encryption (or BitLocker). macOS: System Settings → Privacy & Security → FileVault. Linux: LUKS chosen at installation).

### 7. What it does not do and does not collect

- It does not concern itself with the rights in the original works (titles, characters) that cosplay is based on. It protects only the rights the rights holders have in their own photographs.
- It does not collect user information. Signing keys, photos, work data, case records and evidence exist only on your computer; NRSD never receives them. The only thing NRSD receives is the feedback email you send yourself.
- It does not give legal advice. NRSD is not a law firm and guarantees no legal judgment.

Feedback and enquiries by email: nrsd.ishikawa@gmail.com

---

## Documents

All documents live under `docs/`, one folder per language, in two formats with the same name: Markdown (readable in the browser) and Word. The Japanese original prevails where translations differ.

| | 日本語 | English | 中文 |
|---|---|---|---|
| Draft Project Proposal | [企画草案](docs/jp/コスプレ写真の無断転載対策ツール%20企画草案.md) ([Word](docs/jp/コスプレ写真の無断転載対策ツール%20企画草案.docx)) | [Draft Project Proposal](docs/en/Anti-Repost%20Tool%20for%20Cosplay%20Photos%20-%20Draft%20Project%20Proposal.md) ([Word](docs/en/Anti-Repost%20Tool%20for%20Cosplay%20Photos%20-%20Draft%20Project%20Proposal.docx)) | [企划草案](docs/cn/Cosplay照片防盗图工具%20企划草案.md) ([Word](docs/cn/Cosplay照片防盗图工具%20企划草案.docx)) |
| Design Plan (Edition 2) | [設計計画書](docs/jp/設計計画書.md) ([Word](docs/jp/設計計画書.docx)) | [Design Plan](docs/en/Anti-Repost%20Tool%20for%20Cosplay%20Photos%20-%20Design%20Plan.md) ([Word](docs/en/Anti-Repost%20Tool%20for%20Cosplay%20Photos%20-%20Design%20Plan.docx)) | [设计计划书](docs/cn/Cosplay照片防盗图工具%20设计计划书.md) ([Word](docs/cn/Cosplay照片防盗图工具%20设计计划书.docx)) |
| Outline Design | [00 概要設計書](docs/jp/design/00_概要設計書.md) ([Word](docs/jp/design/00_概要設計書.docx)) | [00 Outline Design](docs/en/design/00_Outline%20Design.md) ([Word](docs/en/design/00_Outline%20Design.docx)) | [00 概要设计书](docs/cn/design/00_概要设计书.md) ([Word](docs/cn/design/00_概要设计书.docx)) |
| Basic Design, Chapters 1 to 13 | [docs/jp/design](docs/jp/design) | [docs/en/design](docs/en/design) | [docs/cn/design](docs/cn/design) |
| Research Materials | [90 調査資料](docs/jp/design/90_調査資料.md) ([Word](docs/jp/design/90_調査資料.docx)) | [90 Research Materials](docs/en/design/90_Research%20Materials.md) ([Word](docs/en/design/90_Research%20Materials.docx)) | [90 调查资料](docs/cn/design/90_调查资料.md) ([Word](docs/cn/design/90_调查资料.docx)) |
| Legal Research | [法務調査](docs/jp/legal/法務調査.md) ([Word](docs/jp/legal/法務調査.docx)) | [Legal Research](docs/en/legal/Legal%20Research.md) ([Word](docs/en/legal/Legal%20Research.docx)) | [法务调查](docs/cn/legal/法务调查.md) ([Word](docs/cn/legal/法务调查.docx)) |
| Overall Implementation Design (blocks, sequences) | [dev/docs/jp](dev/docs/jp) | [dev/docs/en](dev/docs/en) | [dev/docs/cn](dev/docs/cn) |
| Test Design, Chapters 1 to 5 | [docs/jp/test](docs/jp/test) | [docs/en/test](docs/en/test) | [docs/cn/test](docs/cn/test) |

### Basic Design chapters

| Ch. | Title | Ch. | Title |
|---|---|---|---|
| 01 | Overall Architecture | 08 | Repository and Data Management |
| 02 | Signing Information and Matching | 09 | Distribution and Updates |
| 03 | Signing | 10 | Screens and Design |
| 04 | Image Editing and Batch Application | 11 | Development Base |
| 05 | Rights Documents | 12 | Interface with Legal |
| 06 | Registration and Evidence Preservation | 13 | Design Verification |
| 07 | Legal Action Guidance | | |

The documents are organized in order: Draft Project Proposal, then Design Plan, then Outline Design, then Basic Design, then the Overall Implementation Design. Each later document takes the earlier one as its premise. Chapter 13 lists the known limitations of the design openly rather than claiming there are none.

## Project status

| Stage | State |
|---|---|
| Draft Project Proposal | Done (2026-09-24) |
| Design Plan | Edition 2, draft (2026-09-29) |
| Outline Design | Done (150 requirements) |
| Basic Design, Chapters 1 to 13 | Done, audited, in three languages (2026-09-30) |
| Overall Implementation Design | Done (19 blocks, 13 sequences, three languages) |
| Implementation, loop 1 | The 19 blocks (`dev/src`: 16 core crates, the client, the operator tool, the UI in `ui/`) and the other parts (repository skeleton and CI, distributables, public site, reference drafts, browser extension, operator runbooks in `tools/runbooks/`) are implemented with their tests. CI builds and tests on Windows, macOS and Linux |
| Test documents | Done (five documents, three languages, 2026-10-11) |
| First release | Not yet: it waits for the items NRSD places (the list is in `tools/runbooks/10_試行と受け入れの記録.md`) |

The User community will be asked to try a working preview build rather than read the documents.

## About

Developed by **Nagareyama Software Development Co., Ltd. (NRSD, 株式会社流山ソフトウェア開発)**, lead developer Ishikawa Sou.
No fees, no sales, no donations. NRSD keeps the copyright but wants the software used freely.

## License

This repository is licensed under the **Apache License 2.0** (see [LICENSE](LICENSE) and [NOTICE](NOTICE)). Licensing information for every file follows the REUSE Specification 3.3 ([REUSE.toml](REUSE.toml), [LICENSES/](LICENSES)). Copyright in the design documents and the software belongs to NRSD; the rights in the third-party standards, algorithms, software, models and fonts referenced or bundled belong to their respective holders.
