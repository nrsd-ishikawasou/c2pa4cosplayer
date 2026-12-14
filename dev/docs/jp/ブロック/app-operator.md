# app-operator（殻。運営者ツール M-01・M-02。利用者に配らない別の実行物）

## 受ける節
- [第1章 19 運営者ツール](../../../../docs/jp/design/01_基本設計書_全体構成.md#19-運営者ツール)（M-01 参照情報、M-02 リリースの電子署名、原稿の形、オフラインの PC からの持ち出し）
- 読むだけ：第8章 3.4（包みの形。所有は core-ref）、3.5（主の枝の規則）、第9章 4.3（TUF のメタデータ）、6.1（リリースの手順）、DD-9-4（鍵の置き場）、第11章 7（`reference/`、`site/`、`tools/`）、7.1。

## 依存
- 使う下のブロック：core-common（SHA-256 の B-003、置き換えの B-017、型の生成の `specta::gen`）、core-store（記録の書き口 `Schema::write_record` B-024、`Minisign` B-034）、core-net（IANA のブートストラップの取得。M-01 の PC だけ）、[core-ref](core-ref.md)（`Writer::write_bundle`・`diff_bundle`・`iana_bootstrap_diff`・`budget_check`・`mark_errata`、`BundleSigner` の trait、`SignerAdapter`、TUF の検証）、core-guidance（`placeholders`。原稿の差し込みの確かめ）。
- 依存の逆転：`BundleSigner` は core-ref が定義し、本ブロックが実装する（`SoftSigner`：鍵のファイル、`PivSigner`：yubikey の PIV。署名のたびに PIN）。
- 外部：git・gh（電子署名つきのコミットと引き込みの要求）、ハードウェアトークン（pcsclite）、USB（M-02 は網に出ない）。tauri-cli は使わない（更新の電子署名は本ブロックが同じ形で付ける）。
- 上：なし。crate の分け方は第11章 7.1 の app-operator の行（library・CLI `nrsd-operator` と画面の殻 `app-operator-tauri`。殻は識別子 `jp.nrsd.c2pa4cosplayer.operator` で workspace の外）。画面 M-01・M-02・設定の源は `ui/operator/`（本ブロックの持ち物）。CLI と殻はどちらも `commands` を呼び、画面の型は `gen-operator-bindings` が生成する（全体実装設計書 5.1）。

## クラス図
```mermaid
classDiagram
  class Workspace {
    +open(clone) Workspace  %% reference/src が無ければ REF-014
    +src() Path  %% reference/src/
    +src_file(rel) Path  %% 成分が全部ふつうの名前の相対パスだけ（.. ・絶対・. は REF-013）
    +site() Path  %% site/（公開ページの源。reference/・tuf/・update/）
    +sources() Sources  %% 表は YAML → JSON（schema を補う）、Markdown・そのままの形式は verbatim
  }
  class Editor {
    +edit_table(ws, file, row_id, field, lang, value)  %% 行は id（無い表は L・url）
    +edit_text(ws, file, body)  %% 前書きは残す
    +validate(ws, schema) [Issue]  %% schema、3言語の揃い、前書き、差し込み、terms の版、置き場
  }
  class BundleBuilder {
    +build(ws, schema, signer, issued_at, corrections) BuildReport  %% 版＋1。前の版の訂正の行を受け継ぐ。Writer::write_bundle → diff_bundle → budget_check
    +mark_errata(ws, signer, issued_at, items: [ErrataItem]) BuildReport  %% 同じ版の目録を書き直す。fixed はその版。since が0・その版以上・知らないファイルは REF-017
    +write_dev_bundle(repo_root, out, issued_at) DevBundle  %% 開発・試験用。固定の種の鍵で原稿から包みと TUF の連鎖（root・targets・release・snapshot・timestamp）を作る。CI の試験（L4・L5）の殻の resources（正式版・プレビュー版は使わない）
  }
  class IanaBootstrap {
    +fetch(http, app_version) [(name, Json)]
    +diff(ws, fetched) [(name, Diff)]
    +accept(ws, fetched) [path]
  }
  class KeyFile {
    +key_id, signing
    +generate() KeyFile
    +save(path, password, comment, force)  %% minisign の秘密鍵の形（tauri signer generate と同じ）。path.pub に公開鍵。既にあれば force の時だけ置き換え（無ければ STO-011）
    +load(path, password) KeyFile  %% UPD-006
  }
  class SoftSigner {
    +new(key: KeyFile)  %% BundleSigner（Ed25519）
  }
  class PivSigner {
    +open(serial, pin)  %% feature piv。9c、ECC P-256、attest
  }
  class TufRepo {
    +init_root(keys: RoleKeySet, signers, days)
    +rotate_root(keys, signers, days)  %% 古い鍵と新しい鍵の両方で署名
    +sign_targets(keys, signers, days)  %% 委任 reference・release だけ
    +sign_release(signers, days, dist: [ReleaseTarget])  %% 前の release から他方の流れ（正式版・プレビュー版）の target を残す（第9章 5.1）
    +sign_online(signers, expiry)  %% snapshot・timestamp（tuf-online）
    +tuf_set() TufSet
  }
  class ReleaseSigner {
    +verify_hashes(dir, sums) [name]  %% UPD-008
    +sign_update(key, artifact, version, unix) sig  %% Minisign::sign（B-034）。注記 timestamp/file/version
    +make_app_tar_gz(app_dir, dest) Path
    +make_update_json_pair(schema, version, notes, pub_date, github, mirror, artifacts) (Json, Json)
  }
  class Publisher {
    +export_usb(src, dest) Path  %% release/ と manifest-sha256.txt
    +verify_usb(dest) [path]  %% UPD-007
    +clear_usb(dest)
    +commit_and_pr(ws, message, opts) hash  %% git add・commit -S・push・gh pr create
  }
  class commands {
    <<module>>
    +get_config・set_config・keygen
    +validate・source_files・read_table・read_text・edit_table・edit_text・build・errata・iana・commit  %% M-01
    +tuf_init・tuf_rotate・tuf_targets・tuf_release・verify_hashes・sign_update・app_tar・update_json・usb_export・usb_verify・usb_clear  %% M-02
  }
  class OperatorConfig {
    +clone, token, token_serial, update_key, offline_key, online_key
    +load() / save()
  }
  Editor ..> Workspace
  BundleBuilder ..> Workspace
  BundleBuilder ..> Editor
  BundleBuilder ..> SoftSigner
  BundleBuilder ..> PivSigner
  TufRepo ..> SoftSigner
  TufRepo ..> PivSigner
  ReleaseSigner ..> KeyFile
  SoftSigner ..> KeyFile
  Publisher ..> Workspace
  commands ..> Editor
  commands ..> BundleBuilder
  commands ..> TufRepo
  commands ..> ReleaseSigner
  commands ..> Publisher
```

## 橋（このブロックが所有する操作）
|番号|操作|相手|由来|
|---|---|---|---|
|B-310|`SoftSigner`・`PivSigner`（`BundleSigner` の実装）。M-01 は core-ref の `write_bundle`・`diff_bundle`・`iana_bootstrap_diff`・`budget_check`・`mark_errata` を呼び、TUF の root・targets・release・snapshot・timestamp を `TufRepo` が署名する|core-ref|第8章 3.4、第9章 4.3|
|B-311|`ReleaseSigner`（更新の電子署名は core-store の `Minisign`、`.app.tar.gz`、更新の案内）|core-store|第9章 4.3、6.1|

## 算法
- 本ブロックは算法を持たない。包みの形・TUF の検証は core-ref、ハッシュは core-common の B-003、鍵のファイルの KDF は minisign の定義（scrypt。係数は libsodium の pickparams）をそのまま使う。

## データ設計
|記録・出力|形|欄|由来|
|---|---|---|---|
|`reference/src/`（リポジトリ）|YAML（表。1表1ファイル、行の鍵は `id`（無い表は `L`・`url`）、`ja:`・`zh:`・`en:`）、Markdown（長い文。1文書1言語1ファイル。前書きに `version`、ひな形は `kind` も）、そのままの形式（RDAP のブートストラップ、ClearURLs、VEX）|第1章 19|第1章 19|
|`site/`（リポジトリ。公開ページの源）|`reference/<版>/`・`reference/latest.json`・`tuf/N.<役割>.json`・`tuf/timestamp.json`・`update/latest.json`（GitHub 用）・`update/mirror/latest.json`（ミラー用。ミラーの `update/` へ写す）・プレビュー版は `update/preview/latest.json`・`update/mirror/preview/latest.json`（第9章 5.1）|core-ref の形、第9章 4.3|第8章 3.4、第11章 7|
|鍵のファイル（更新の鍵、TUF のオフラインの鍵、オンラインの鍵）|minisign の秘密鍵の形の base64（tauri の形）。隣に `.pub`|`Ed`・`Sc`・`B2`、塩、opslimit、memlimit、鍵の番号、秘密鍵、検査値（合言葉で XOR）|第9章 DD-9-4|
|USB の持ち出し|`release/`（`.sig`・更新の案内・`N.release.json`）、`manifest-sha256.txt`（`<hex>  release/<相対パス>`）|第1章 19|第1章 19|
|画面 `ui/operator/`（M-01・M-02・設定）|Svelte（`ui/` の道具で組み、`ui/operator-dist` に出す。殻の `frontendDist`）。型は生成物の `bindings.ts`、文言は `text.ts`|`commands` の命令と型（失敗は `OpError`）|第1章 19|
|運営者の PC の設定 `operator.json`（`jp.nrsd.c2pa4cosplayer.operator` の下）|JSON|`clone`、`token`・`token_serial`（主か予備と製造番号）、`update_key`・`offline_key`・`online_key`（鍵のファイルのパス）|第1章 19、第9章 DD-9-4|
