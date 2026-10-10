<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

# 同梱のモデルの出どころと確かめ（第11章 4.3・4.4・6、P-8）

出典・版・SHA-256・大きさ・ライセンスは `REUSE.toml` の素材の注記（`nrsd-*` の鍵）が正。ここは取り直す手順と、確かめ方だけ。

| モデル | 置き場 | 元 | 取り直し |
|---|---|---|---|
| TrustMark Q（埋め込み `encoder_Q.onnx`、読み出し `decoder_Q.onnx`） | `assets/models/` | Adobe の配布元（`REUSE.toml` の `nrsd-source`。trustmark の `cargo xtask fetch-models` が使う固定の URL。ハッシュは確かめない） | `curl -fL -o assets/models/encoder_Q.onnx <nrsd-source>`。取った物の SHA-256 が注記と同じでなければ採らない（上流が差し替えたなら、注記を改める改訂を経る） |
| u2netp（自動配置） | `assets/models/u2netp.onnx` | rembg のリリース（U-2-Net の u2netp を rembg が ONNX に変換した物。opset 11） | 同上 |

- 第11章 6 の「`tools/models/` に PyTorch → ONNX の変換の手順（`torch.onnx.export`、opset を固定、出典のコミット）を置く」について：u2netp は NRSD が変換せず、rembg が配る ONNX をそのまま採った（2026-10-03。変換の再現は rembg の `tools/` の `torch.onnx.export(..., opset_version=11)` による）。自前で変換し直す時は、変換した物の SHA-256 と出典のコミットを `REUSE.toml` の注記に載せ、CI（repo-check の素材の注記の試験）で同梱の物と照らす。
- 確かめ：`cargo test -p repo-check asset_annotations`（注記の `nrsd-sha256`・`nrsd-size` と実ファイルの一致）。ONNX ランタイムの共有ライブラリは `tools/fetch_onnxruntime.sh`（Git には入れない。DD-11-14）。
