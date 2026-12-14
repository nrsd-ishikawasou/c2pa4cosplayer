<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 04 tuf-online（第9章 4.3、第11章 8.3、第8章 3.6）

- CI の環境 `tuf-online` が3日ごと（`timestamp.json` の期限は7日）と、`site/tuf/` に新しい `targets`・`reference`・`release` が置かれた時に `tools/tuf_online.sh <写し>` を呼ぶ：`nrsd-operator tuf-online`（snapshot と timestamp を online の鍵で署名し直す）→ `site/tuf/` を公開ページへ（CI の後段）とミラーの `tuf/` へ（`mirror_sync.sh tuf`）。
- 置く秘密（`tuf-online` 環境だけ）：online の鍵のファイル（`nrsd-operator keygen` の形。合言葉で包まれている）を base64 の1行にした `NRSD_ONLINE_KEY_B64`（`base64 -w0 <鍵のファイル>`。台本が一時のフォルダーに戻して使い、終わりに消す）、その合言葉 `NRSD_ONLINE_KEY_PASSWORD`、ミラーの `tuf/` だけに書ける AccessKey（`tools/mirror_ram_policy_tuf.json`）。root・targets・更新の電子署名の鍵は CI に置かない（DD-11-13）。
- 週1回の確かめ（00）：公開ページとミラーの `tuf/timestamp.json` の `expires` を見る。止まっていれば CI の実行の記録を見て、手元で `tools/tuf_online.sh` を回す。GitHub は公開のリポジトリで60日のあいだ活動（commit 等）が無いと定期の workflow を止める（GitHub の説明書「Disabling and enabling a workflow」）。この job は commit を作らないので、運営者の commit が60日無いと止まる。止まっていたら Actions の画面で pages の workflow を有効に戻す（定期の codeql・perf・scorecard の workflow も同じ）。
- 役割の期限：pages の `expiry` の job（deploy の後）が `python3 tools/tuf_expiry.py --tuf site/tuf --days 30` で root・targets・委任 reference・委任 release の期限を見て、残りが30日を切ると落ちる（定期の workflow の知らせは、その workflow を作った人に届く）。落ちたら 00 の5か月ごとの行（targets・委任 release）か 05（root）で署名し直す。
- online の鍵を替える時：`nrsd-operator tuf-rotate`（05）→ 新しい鍵のファイルの base64（`NRSD_ONLINE_KEY_B64`）と合言葉（`NRSD_ONLINE_KEY_PASSWORD`）を `tuf-online` 環境の secret に置き直す。
