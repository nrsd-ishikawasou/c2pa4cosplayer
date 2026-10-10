<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 運営の道具と手順（P-12）

NRSD の運営者が使う。アプリの利用者向けではない。手順書は `runbooks/`、道具はこのフォルダー。運営者ツール本体は `nrsd-operator`（`dev/src/app-operator`。`cargo install --path dev/src/app-operator`）。

| 手順書 | 受ける節 | 使う道具 |
|---|---|---|
| [00_体制と頻度](runbooks/00_体制と頻度.md) | 第1章 18.1・12、第8章 7 | — |
| [01_GitHub_の設定](runbooks/01_GitHub_の設定.md) | 第8章 3.5 | `github_settings.sh` |
| [02_リリース](runbooks/02_リリース.md) | 第9章 6.1・6.3・6.4、第11章 8.2 | `nrsd-operator`、`crypto_components.py`、`readme_dist.py`、`mirror_sync.sh` |
| [03_ミラー](runbooks/03_ミラー.md) | 第8章 3.6・6.2 | `mirror_sync.sh`、`mirror_ram_policy_*.json` |
| [04_tuf-online](runbooks/04_tuf-online.md) | 第9章 4.3、第11章 8.3 | `tuf_online.sh` |
| [05_鍵の事故](runbooks/05_鍵の事故.md) | 第1章 18.3 | `nrsd-operator` |
| [06_誤りのある版](runbooks/06_誤りのある版.md) | 第9章 6.5 | `nrsd-operator` |
| [07_四半期の追従](runbooks/07_四半期の追従.md) | 第7章 2.2、第12章 8、第11章 5.4 | `quarterly.sh`、`check_windows.py` |
| [08_規約の変更](runbooks/08_規約の変更.md) | 第12章 4.3 | `nrsd-operator` |
| [09_拡張の店](runbooks/09_拡張の店.md) | 第9章 6.1 の8、第6章 2.2.2 | — |

- `fetch_onnxruntime.sh`：開発の機械に ONNX ランタイムを置く（第11章 DD-11-14）。
- `refbuild/`：公開ページの生成（P-6。第8章 3.3）。`cargo run -p refbuild -- build` で `site/src/`・`reference/src/`・`dev/schemas/` から `site/` を作り、`-- check` で入れてある `site/` と一致するかを見る（CI）。`site/reference/`・`site/tuf/`・`site/update/` は `nrsd-operator` の物で触らない。試験は `cargo test -p refbuild`（Node 22 が要る。`site/src/verify/verify.test.mjs` も回す）。
- 試験：`python3 -m unittest discover -s tools/tests`（repo-check の `cargo test` からも回る）。
