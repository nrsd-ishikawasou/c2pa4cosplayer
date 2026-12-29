<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 運営の道具と手順（P-12）

NRSD の運営者が使う。アプリの利用者向けではない。手順書は `runbooks/`、道具はこのフォルダー。運営者ツール本体は `nrsd-operator`（`dev/src/app-operator`。`cargo install --path dev/src/app-operator`）。

| 手順書 | 受ける節 | 使う道具 |
|---|---|---|
| [00_体制と頻度](runbooks/00_体制と頻度.md) | 第1章 18.1・12、第8章 7 | — |
| [01_GitHub_の設定](runbooks/01_GitHub_の設定.md) | 第8章 3.5、第9章 3.1 | `github_settings.sh`、`macos_self_signed_cert.sh` |
| [02_リリース](runbooks/02_リリース.md) | 第9章 6.1・6.3・6.4、第11章 8.2 | `nrsd-operator`、`crypto_components.py`、`readme_dist.py`、`mirror_sync.sh`、`bundle_assets.py`、`install_shots_linux.sh`、`install_shots_macos.sh`、`flathub_shots.sh` |
| [03_ミラー](runbooks/03_ミラー.md) | 第8章 3.6・6.2 | `mirror_sync.sh`、`mirror_ram_policy_*.json`、`fetch_ossutil.sh` |
| [04_tuf-online](runbooks/04_tuf-online.md) | 第9章 4.3、第11章 8.3 | `tuf_online.sh`、`tuf_expiry.py` |
| [05_鍵の事故](runbooks/05_鍵の事故.md) | 第1章 18.3 | `nrsd-operator`、`openpgp_key_check.py` |
| [06_誤りのある版](runbooks/06_誤りのある版.md) | 第9章 6.5 | `nrsd-operator` |
| [07_四半期の追従](runbooks/07_四半期の追従.md) | 第7章 2.2、第12章 8、第11章 5.4 | `quarterly.sh`、`check_windows.py`、`openpgp_key_check.py` |
| [08_規約の変更](runbooks/08_規約の変更.md) | 第12章 4.3 | `nrsd-operator` |
| [09_拡張の店](runbooks/09_拡張の店.md) | 第9章 6.1 の8、第6章 2.2.2 | — |
| [10_試行と受け入れの記録](runbooks/10_試行と受け入れの記録.md) | 第10章 2.4、第13章 5.1・5.4・5.5、試験設計書 03・05 | `trial_kit.py`（`trial_photos.txt`・`trial_repost.mjs`）、`openpgp_key_check.py`、`macos_self_signed_cert.sh` |

- `fetch_onnxruntime.sh`：開発の機械に ONNX ランタイムを置く（第11章 DD-11-14）。
- `trial_kit.py`：試行の作業の束（試験の設計書 04 の D-6）を作る。`--cosplay` の NRSD のコスプレ写真（自動配置の当たりの率 T-U-05 を測る。写る人の同意のある物）を写し、`trial_photos.txt` の写真50枚（The Met の Open Access。CC0）を取ってハッシュを照らし、`trial_repost.mjs`（拡張の源）で転載の例の記録を作り、課題と出どころの README を書く。記録の日時は作った時なので試行の直前に作る（手順書 10。P-12 の段1設計 決め30）。Node と Pillow が要る。
- `openpgp_key_check.py`：指摘の暗号化の OpenPGP の鍵（`site/.well-known/openpgp-key.txt`）を gpg（一時の homedir）で読み、公開鍵だけである事、取り消し・期限切れでない暗号化の鍵を持つ事、期限が security.txt の `Expires`（`site/src/security.yaml` の `expires`）より後である事と、`site/.well-known/security.txt` の電子署名（RFC 9116 の 2.3）がその鍵で正しい事を見る（手順書 10・07・05。P-12 の段1設計 決め35・36）。道具の試験がリポジトリに置かれた鍵にも流す。
- `refbuild/`：公開ページの生成（P-6。第8章 3.3）。`cargo run -p refbuild -- build` で `site/src/`・`reference/src/`・`dev/schemas/` から `site/` を作り、`-- check` で入れてある `site/` と一致するかを見る（CI）。`site/reference/`・`site/tuf/`・`site/update/` は `nrsd-operator` の物で触らない。試験は `cargo test -p refbuild`（Node 22 が要る。`site/src/verify/verify.test.mjs` も回す）。
- 試験：`python3 -m unittest discover -s tools/tests`（repo-check の `cargo test` からも回る）。

## CI が呼ぶ道具（P-10。`.github/workflows/`）

| 道具 | 役目 | 呼ぶ workflow |
|---|---|---|
| `known_red.py`・`known_red.txt` | 設計どおり赤い試験（NRSD が置く物が無い間）だけを許す | ci（test、shell、e2e、dist、pixels）、release、preview、perf |
| `xliff.py` | 文言の XLIFF 2.1 への書き出しと戻し、往復の確かめ（第10章 5） | ci（i18n） |
| `plain_language.py` | 文言の平易さ（1文60字、専門の語の用語集、略語。第10章 2.7） | ci（i18n） |
| `i18n_crosscheck.py` | Rust と JavaScript の ICU MessageFormat の出力の一致（第11章 4.2） | ci（i18n） |
| `verapdf_check.sh` | core-render が書いた PDF を veraPDF（Docker）で PDF/A・PDF/UA（第1章 10.11） | ci（pdf） |
| `reproducible_compare.sh` | 2つの成果物の署名を外して SHA-256 を比べる（第9章 3.2） | ci（reproducible）、手元 |
| `diff_elf_sections.py` | 2つの ELF の実行物を節ごとに比べ、違う節と前後の字を出す（`reproducible_compare.sh` が違った時に呼ぶ） | ci（reproducible）、手元 |
| `http_get.py` | 道具が網から読む口。網の一時の落ちと HTTP の 429・5xx を10秒を置いて3度まで試し、試した後の誤りの訳（HTTP の番号か網の誤りの1行目）を呼ぶ側の注記に渡す（P-10 の段1設計 決め115） | この表の `check_action_pins.py`・`check_vendored.py`・`fetch_c2pa_testfiles.py`・`tuf_consistency.py`・`scorecard_fetch.py`・`release_ci_gate.py`・`ci_jobs_gate.py` が使う（呼ぶ workflow は各々の行） |
| `check_action_pins.py` | workflow の action の固定が、注記の版の札の commit であること（第11章 8.1）。固定の action（composite は中の段も）が Node 24 未満で走らないこと | ci（deps） |
| `build_env.sh` | 組んだ時の環境（commit、`SOURCE_DATE_EPOCH`・`RUSTFLAGS`、道具の版、OS。Linux は入っている包みの全部）を印字する。release が `dist/<版>/build-env-<OS>.txt` に置く（第9章 3.2。P-9 の段1設計 決め43） | release |
| `sbom_local.py` | cargo-cyclonedx の部品表の path の部品から組む機械の道（`file://`）を除き、repo の URL と commit の道に替える（依りの節も）。直した写しに CycloneDX の pedigree（crates.io の purl と .crate の SHA-256）を足す。替えた後に `file://` が残れば落ちる（P-10 の段1設計 決め98） | release |
| `check_vendored.py` | 手で直して置く外の部品（`dev/vendor/vendored.toml`）が上流の .crate と直したファイルの外で同じ事、3つの manifest の差し替えと Cargo.lock の項。`--fetch` は .crate を取り直して記録の出どころを、`--advisories` は RustSec の勧告を見る（core-common の段1設計 決め57） | ci（deps）、道具の試験 |
| `fetch_c2pa_testfiles.py`・`c2pa_testfiles.txt` | C2PA の公開の試験ファイル（試験の設計書 04 の D-2。CC-BY-SA-4.0 なので Git に入れない）を固定の commit から取り、一覧の SHA-256 と照らして置く。置いた所を `NRSD_C2PA_SAMPLES` に渡し、それを使う `#[ignore]` の試験を流す（P-10 の段1設計 決め104） | ci（test）、手元 |
| `tuf_expiry.py` | TUF の root・targets・委任 reference・委任 release の期限が30日を切ったら落とす（第9章 4.3、第1章 18.1） | pages（expiry） |
| `tuf_consistency.py` | 公開する TUF の委任の targets と、包み（`site/reference/`）・リリースの配布物（SHA256SUMS）の一致（第11章 8.1） | pages（tuf） |
| `e2e_postmortem.py` | 端から端の試験が落ちた時、試験の場所の殻の記録の末尾・WebView2 の置き場・調べの口の印を出す | ci（e2e、dist） |
| `release_version.py` | タグ ＝ `tauri.conf.json` ＝ `CHANGELOG.md`。リリースの本文を切り出す（第9章 6.4）。正式版は、適合報告に未評価の印が無く版が合う事と、`known_red.txt` に項が無い事も（第11章 8.2） | release |
| `actionlint.sh` | workflow の式・文脈・action の入力（actionlint 1.7.7。版と tar の SHA-256 を固定して取る）と run の台本（shellcheck の warning 以上）を当て、誤りを注記に出す。既定の枝でしか動かない workflow の誤りを動く前に捕まえる（P-10 の段1設計 決め114） | ci（lint） |
| `signing_mode.py` | 署名の形を environment `release` の秘密の組の有無から決める（第9章 DD-9-1・3.1：コード署名は資格がある時だけ。Windows は signed・unsigned、macOS は developer-id・self-signed・adhoc。組の一部だけは止める。P-10 の段1設計 決め109） | release、preview |
| `sign_windows.ps1` | SignTool ＋ Artifact Signing の dlib（第9章 3.1）。`tauri.windows.conf.json` の `signCommand`。Windows の署名の資格がある時だけ | release、preview |
| `macos_self_signed_cert.sh` | macOS の自己署名の証明書（任意・無料。更新の後の鍵束の確かめを無くす。第9章 3.1）を作る。手順書 01 の段5、CI の dist（macOS）の使い捨ての証明書（P-12 の段1設計 決め38） | 手元、ci（dist の macOS） |
| `install_shots_linux.sh` | README の「3. 入れ方」の linux-1.png を撮る（Ubuntu の既定の端末を Xvfb の別の画面・別の D-Bus の席で開き、README の命令を打った窓だけを撮る。題とプロンプトは見本の利用者）。手順書 02 の「入れ方の画像」（P-12 の段1設計 決め47） | 手元 |
| `install_shots_macos.sh` | README の「3. 入れ方」の macos-1 を言語ごとに撮る（隔離の印の付いた DMG を開いた Finder の窓だけ）。全体の言語の設定を変えるので、GitHub の macOS の runner でだけ流す。macos-2（Gatekeeper が止めた後の［このまま開く］）は runner の Gatekeeper が止めないので本物の Mac で撮る。手順書 02 の「入れ方の画像」（P-12 の段1設計 決め49・50） | install-shots.yml |
| `flathub_shots.sh` | Flathub の screenshot 4枚を撮る（私的な bus と画面の無い GNOME Shell の上で e2e の流れ 01〜04 を英語・見本の値で流し、決めた所の窓を題の帯・影・丸い角ごと写す）。手順書 02 の「Flathub の screenshot」（P-9 の段1設計 決め52） | 手元 |
| `gnome_shot.py` | 私的な session bus の上の画面の無い GNOME Shell の焦点の窓を、写しの口の許しの名を持って写す（`flathub_shots.sh` の流しの中で e2e が呼ぶ） | 手元 |
| `cargo_auditable_runner.sh` | `cargo tauri build --runner`：cargo-auditable で依存の一覧を埋める（DD-11-12） | release、preview |
| `check_macos_minos.sh` | 同梱の dylib の minos がアプリの下限以下（第11章 8.2） | ci（dist）、release、preview |
| `macho_content_hash.py` | Mach-O の署名の区画を除いた中身の SHA-256（第11章 DD-11-14。core-mark の起動の照らしと同じ規則）。REUSE.toml の macOS のランタイムの `nrsd-sha256-content` を作り、T-L5-01 が署名し直した同梱の dylib を照らす | ci（dist）、release、preview（T-L5-01）、手元 |
| `appimage_libs.sh`・`lgpl_sources.sh` | AppImage の共有の部品の一覧と、対応するソースの包み（第11章 5.1 の例外、第9章 6.2）。源は組むのに使った版を名指しで取る。`--check` は版が置き場にあるかだけを見る | ci（dist の Linux。`--check`）、release、preview |
| `scorecard_fetch.py` | OpenSSF Scorecard の結果を `site/src/scorecard.json` に（第8章 3.3） | scorecard |
| `tuf_online.sh` | snapshot・timestamp の署名し直しとミラー（04） | pages（environment `tuf-online`） |
| `build_licenses.py` | 同梱するライセンスの一覧 `assets/licenses.txt`（DD-11-9、第9章 6.2） | ci（build、reproducible、shell、e2e、dist）、release、preview、install-shots |
| `bundle_assets.py` | 同梱の参照情報の包みと TUF の root を `site/` から殻の資源に写す（第8章 3.4、第9章 4.3）。リリースに置く写しの zip も作る | release、preview、Flatpak の定め |
| `collect_dist.sh` | 組んだ配布物を集める（`--app` は macOS の .app も） | ci（dist）、release、preview、install-shots |
| `fetch_bundler_tools.py` | tauri-bundler が組む時に網から取る道具（Linux の AppImage の5つ、Windows の NSIS）を、試し直す口で先に同じ置き場へ置く（bundler の取り方は試し直さず、GitHub の 503 で組みが落ちた。P-10 の段1設計 決め120） | ci（dist）、release、preview |
| `apt_get.sh` | CI で apt の包みを入れる。落ちた回ごとに apt の出力の末尾を注記に出す。update の落ちでは止めず、install が通るまで update から3回まで試す。容器（git が無い）の job は checkout の前に API で取った写しを `/tmp` から走らせる | ci（lint、test、pixels、appimage-2404、容器の build・reproducible・shell・cpu-baseline・e2e・dist）、perf、pages、release、preview |
| `check_dist_size.sh` | 配布物（.exe・.dmg・.AppImage）が 300MB 以下（第9章 2.1） | ci（dist）、release、preview |
| `appimage_smoke.sh` | 組んだ AppImage を FUSE で付けて起こし、主の窓の画面の読み終わりの記録を待つ（試験設計書 03 の T-L5-03 の 24.04） | ci（appimage-2404） |
| `appimage_host_libs.txt` | AppImage が同梱せず机に求める共有の部品（soname と Ubuntu の包み。dlopen で開く libGLESv2 も）。24.04 の job が無い物を入れ、配布物の試験が実物の DT_NEEDED と照らす | ci（appimage-2404、dist の試験） |
| `appimage_runtime_hash.sh` | AppImage の実行部と linuxdeploy とそのプラグインの SHA-256（DD-9-8）。実行部は `--appimage` で組んだ AppImage の始めの ELF から（上流の commit も） | ci（dist の Linux）、release、preview |
| `sbom_assets.py` | 同梱の素材（素材の目録）と AppImage の実行部のハッシュの部品表（CycloneDX 1.6。第11章 6、DD-9-8） | release |
| `notarize_dmg.sh` | DMG の公証と staple（第9章 3.1） | release、preview（macOS） |
| `cargo_auditable_runner.bat` | Windows の `cargo tauri build --runner`（`.sh` は直に起こせない） | release、preview（Windows） |
| `release_ci_gate.py` | リリースの門：タグ（プレビュー版は組む）の commit の CI の検査 `check` が緑の時だけ進める | release、preview |
| `ci_jobs_gate.py` | 集めの `check` の判定：その回の全部の job（matrix の脚ごと）の結論が success の時だけ通す | ci（check） |
| `pixel_diff.py` | 3つの OS で書き出した同じ作品の画素の差（第1章 14.2 の5、T-L5-06） | ci（pixels-compare） |
| `colr_compare.py` | COLRv1 の絵文字の全字の描画を、Skia（blackrenderer の Skia の描き口）と見比べる（第4章 6.3） | ci（test） |
| `fetch_ossutil.sh` | ミラーへ写す道具 ossutil 1.x を版と SHA-256 を固定して取る（手順書 03） | pages（`tuf`）、運営者の PC |
| `trace_requirements.py` | 要件の追跡の表 `dev/generated/requirements.json`（計画 WP-11） | 手元（`tools/tests/test_requirements.py` が古さを見る） |
| `bridges.py` | 橋の表（app-client のページ）→ `dev/generated/commands.json`。画面の COMMANDS・殻の generate_handler と照らす（P-13。第1章 6.2） | ci（test：tools/tests/test_bridges.py） |

- workflow の形の試験：`tools/tests/test_ci.py`（Actions のコミットの番号での固定、permissions、environment、集めの job `check`）。
