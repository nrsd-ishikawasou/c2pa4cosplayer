# core-backup（業務。控えの作成・戻し・置き場・自動の控え・緊急キット）

## 受ける節
- [第2章 7.3 複数の端末](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#73-複数の端末)
- 第8章：[5.1 形式](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#51-形式)、[5.2 作り方](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#52-作り方)、[5.3 戻し方（取り込み）](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#53-戻し方取り込み)、[5.5 控えの置き場と自動の控え](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#55-控えの置き場と自動の控え)、[5.6 控えの置き方の案内](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#56-控えの置き方の案内)、[8 失敗の扱い](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#8-失敗の扱い)
- 読むだけ：第8章 2.1「配置」の「控えに含む」の列（何を入れるか）、5.4 の揃え方（統合は core-work の `Merge` と core-store の `Chain` による）。

## 依存
- 下：[core-common](core-common.md)（`Qr`・`AppUrl::Recovery`、`Clock`（名の地方時 `local_offset`）、エラー番号、SHA-256 の B-003（流しの `Sha256Stream`）、文言 `text`）、[core-store](core-store.md)（`Chain`（揃え・検証・報告だけの `inspect`）、写しの口 B-035、ZIP の流しの口 `zip_entries`（B-027）、記録の読み口・書き口 B-024、`Space`、`Settings`（`merge_remote`・`adopt_remote`）、`Retention::sweep_assets`）、[core-identity](core-identity.md)（`current`、`export_keys`／`import_keys`、`reload`）、[core-render](core-render.md)（緊急キットの PDF/A-2u＋PDF/UA-1）、[core-work](core-work.md)（`Merge::merge_remote`（テンプレート・作業の統合）、`Templates::assets_gc_candidates`・`Sessions::referenced_assets`、追記の記録の名 `history::LOG_FILE`）、[core-sign](core-sign.md)（`Works`：原本の差分の見積もり）。
- 上：[app-client](app-client.md)（G-05、G-06、G-07 ホームの「最後のバックアップ」と控えが止まった知らせ、G-20 設定、起動時の `run_due`、閉じる時の `run_all`、取り込みの前の OS の本人の確かめ `os_user_verify`、引き継ぎの窓）。`Device` の置き場は [core-sync](core-sync.md) の `backup_folder` を app-client がつなぐ（本ブロックは core-sync に依存しない）。
- 外部：OS の取り外せる媒体の検出と Cloud の同期フォルダーの既定の場所（第8章 5.5。OS の API を直接呼ぶのは本ブロック）。

## クラス図
```mermaid
classDiagram
  class BackupOutcome {
    <<enumeration>>
    Written(BackupFile)
    UpToDate  %% 変わった物が無い（書かない）
    Skipped  %% 作成の鍵を他が持つので裏の作成が今回を飛ばした
  }
  class Job {
    +Option~ProgressSink~ progress  %% MB の進み。中の ZIP の1項目ごと
    +Option~Cancel~ cancel  %% 1項目ごとに見る。取り込みは今の記録に触れる前まで（BAK-015）
    +bool wait_for_lock  %% 作成の鍵 state/backup-create/lock を待つか（裏の作成は待たない）
  }
  class BackupFile {
    +Path path  %% backup-<YYYYMMDD-HHMMSS>-<seq>.nrsdbak（日時は端末の地方時）
    +Manifest manifest
    +[WorkId] originals_skipped  %% 作品データの値と違う原本（入れない）
  }
  class Manifest {
    +String schema  %% nrsd.backup/1。中の ZIP の最後の項目
    +Rfc3339 created_at
    +Version app_version
    +Map~String,u32~ record_versions
    +NoticeCode notice_code
    +DeviceId device
    +BackupKind kind  %% Full | Diff
    +Uuid chain_id
    +u32 seq
    +Option~Hash~ parent_sha256
    +bool include_originals
    +[FileEntry] files  %% path, size, sha256
  }
  class RecoveryKey {
    +AgePublicKey public  %% 公開鍵と合言葉で包んだ秘密鍵は端末に依らない設定。秘密鍵は各端末の OS の鍵保管と緊急キット
    +generate() (RecoveryKey, AgeSecretKey)
    +setup(env) (RecoveryKey, AgeSecretKey)
    +ready(env) (RecoveryKey, AgeSecretKey)  %% 鍵保管の秘密鍵が設定の公開鍵と合わなければ BAK-013
    +unlock(env, passphrase)  %% 設定の包みを開いて鍵保管へ
    +recreate(env, passphrase) AgeSecretKey  %% 作り直し。次は置き場ごとに全体
    +adopt(env, secret, recovery_blob) bool  %% 戻しで開いた鍵を受け継ぐ
    +set_passphrase(env, passphrase)
  }
  class Writer {
    +with_job(job) Writer
    +create(dest, kind) BackupOutcome  %% 5.2 の順1〜5。写し（B-035）から age の流しへ直に書き、平文を置かない。変わった物が無ければ書かない
    +cleanup_after_crash(env) [Path]  %% 作成と取り込みの中断の段に応じて戻すか終える
  }
  class Reader {
    +with_job(job) Reader
    +open(path, secret: Passphrase | RecoveryKey) Opened  %% 目録だけ。scrypt 2^22 の上限、新しい版は BAK-005
    +plan_chain(picked, secret) (ChainPlan, AgeSecretKey)  %% 同じ場所の同じ連なりを選んだ物まで。最初の欠け
    +restore(picked, secret, chosen: Option~MergePolicy~, stop_at_gap) RestoreReport  %% 5.3 の順1〜7。展開して照らし、連鎖を確かめてから当て、鍵は最後
    +open_as_successor(picked, recovery_key) RestoreReport  %% 引き継ぎの窓の中で。鍵を入れない
  }
  class MergePolicy {
    <<enumeration>>
    Fresh
    SameRoot
    ReplaceAfterBackup
    Cancel
  }
  class Destinations {
    +detect() [Dest]  %% Removable（UDisks2、届かなければ sysfs。GetDriveType / DiskArbitration は未実装 BAK-012）| CloudFolder（Dropbox の info.json、環境変数 OneDrive、Google Drive の名前、iCloud の場所）（初回）、Device（リンク後）
    +add(kind, path) (Dest, Option~AgeSecretKey~)
    +remove(id)
    +verified() [DestVerified]  %% 置き場と最後に検証が通った日時だけ（控えのフォルダーを読まない。ホームの上端）
    +list() [DestStatus]  %% reachable, last_verified, backups, prunable（同じルートの全体が3つ以上の時の最も古い物）
  }
  class Scheduler {
    +with_job(job) Scheduler  %% 裏の印（利用者の控えの処理が始まると止まる）
    +schedule(on)  %% 自動の控えは切れない（第10章 10）
    +run_due(now) [(DestId, BackupOutcome)]  %% 1時間ごと
    +run_all() [(DestId, BackupOutcome)]  %% 閉じる時（間隔を見ない）
    +status(now) BackupHealth  %% 控えが7日最新にならない・置き場が無い時に理由つきで stale
    +verify_monthly(now) [VerifyReport]  %% 一時の場所へ実際に戻す（空き2倍。鍵は書かない）
    +consolidate() [BackupFile]  %% 月1。全体を作り最後の全体より前の自分の差分を消す。素材の掃除の候補は core-work から集めて core-store の Retention::sweep_assets（第1章 8.4）
  }
  class PassphrasePolicy {
    <<trait>>
    +check(p, has_kit) Strength  %% too_short, common, zxcvbn, crack_time
  }
  class EmergencyKit {
    +emergency_kit(recovery_secret, dests, fonts, app_version) Pdf  %% PDF/A-2u + PDF/UA-1、QR recovery、3言語
  }
  Writer --> BackupFile
  Writer ..> Job
  Reader ..> Job
  Scheduler ..> Job
  BackupFile --> Manifest
  Writer ..> RecoveryKey
  Writer ..> PassphrasePolicy
  Reader ..> MergePolicy
  Scheduler ..> Writer
  Scheduler ..> Destinations
  EmergencyKit ..> RecoveryKey
```

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-240|`Writer::create`（`BackupOutcome`。`with_job` で進み・取り消し・作成の鍵の待ち方。第1章 10.5）、`Scheduler::schedule`、`run_due`、`run_all`（閉じる時）、`status`（控えが止まった知らせ）、起動の時の `Writer::cleanup_after_crash` と設定の名の移し `migrate_settings`|app-client|第8章 5.2、5.5、8|
|B-241|`Reader::plan_chain`、`restore`（`stop_at_gap`。`with_job` で進みと取り消し）|app-client|第8章 5.3、第1章 10.5|
|B-242|`Reader::open_as_successor`（引き継ぎの窓の中だけ）|app-client|第8章 5.3、第1章 13|
|B-243|`EmergencyKit::emergency_kit`|app-client|第8章 5.1|
|B-244|`Destinations`（`detect`・`add`・`remove`・`list`（`prunable`）・`verified`（ホーム）。最初の `add` で `RecoveryKey::setup`）|app-client|第8章 5.5、5.1、5.6|
|B-245|`PassphrasePolicy::check`|app-client|第8章 5.2|
|B-246|`Scheduler::verify_monthly`、`consolidate`|app-client|第8章 5.5、5.6|
|B-247|`RecoveryKey`（`ready`・`unlock`・`recreate`・`secret`（緊急キットの印刷）・`set_passphrase`。`adopt` は `restore` の中）|app-client|第8章 5.1|

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`PassphrasePolicy`|zxcvbn の方式、同梱の一覧（10万件）、長さ（15字。緊急キットを印刷した人は8字）|初期値の定数|第8章 5.2|
|控えの暗号|age（scrypt 2^18、回復の鍵の X25519 への暗号化と、秘密鍵を合言葉で包んだ添付）|固定|第8章 5.1|
|差分の選び方|置き場の `state.json` の `known`（連なりに入れた物）と大きさ・更新の日時を比べ、違う物だけを読む。`settings.json` は控えの帳簿（`device.backup.*`）を除いたハッシュで比べる。原本は `known` に名がある物を読み直さない。Cloud の置き場は原本を除く|`Dest.kind`|第8章 5.2、5.5|

## データ設計
|記録・出力|形|欄|由来|
|---|---|---|---|
|`backup-<日時>-<seq>.nrsdbak`（日時は端末の地方時）|ZIP（圧縮なし）：`README.txt`、`recovery.age`（合言葉で包んだ回復の鍵の秘密鍵）、`payload.age`（回復の鍵への age。中は流しで書いた ZIP：`keys/`（`root.pkcs8`・`signing.pkcs8`・`tsa/<番号>`）、`data/`（原本は `data/originals/<SHA-256>.<拡張子>`）、最後の項目に `manifest.json`）|`Manifest` の欄|第8章 5.1、5.6|
|緊急キット|PDF/A-2u＋PDF/UA-1、1枚、3言語|第8章 5.1 の緊急キットの中身|第8章 5.1|
|設定（core-store の `Settings`。端末に依らない `backup.*`）|—|回復の鍵の公開鍵 `recovery_public_key`、合言葉で包んだ秘密鍵 `recovery_wrapped`、原本を含めるか `include_originals`、緊急キットを印刷したか `has_kit`|第8章 5.1、5.5、第10章 10|
|設定（端末ごとの `device.backup.*`。控えの帳簿で、差分の判定から除く）|—|置き場の一覧 `destinations`、控えが最新になった日時 `last_backup_at`、最後の失敗 `last_error`、置き場ごとの最後の確かめ `last_verified`、まとめ直しの日時 `last_consolidated_at`。前の名は起動の時に `migrate_settings` が移す|第8章 5.5、第10章 10|
|OS の鍵保管の項目 `backup-recovery-key`|—|回復の鍵の秘密鍵（端末ごと。service は鍵保管の構成。引き継ぎの窓は別の service）|第8章 5.1、第2章 7.5|
|`state/backup-progress.json`（`nrsd.backup_progress/1`）|JSON|作成中：一時の名前、写しの場所。取り込み中：一時の場所、段（`staged`・`moved_aside`・`applied`・`keys_imported`）、当て方、退かした場所 `state/replaced-<作業>`（中断の後に段に応じて戻すか終える）|第8章 5.3、8、第1章 7.8|
|`state/backup/<置き場の id>/state.json`（`nrsd.backup_dest_state/1`）|JSON|連なりを始めた時の回復の鍵の公開鍵 `chain_public`（設定の公開鍵と違えば次は全体）、最後の目録とその SHA-256、この端末が書いた控えの一覧（まとめ直しで消す）、連なりに入れた物 `known`（名前 → 大きさ・更新の日時・SHA-256。差分の判定に使い、全体を書けば作り直す）、開いた目録の要点 `seen`（名と大きさ。`prunable` に使う）|第8章 5.5、5.6|
|`state/backup-create/lock`|OS のファイルの鍵（core-store の B-030）|作成を1つにする（中身は空。落ちれば OS が解く）|第1章 10.5|
|`state/backup-snap/<作業>/`、`state/restore-stage/`|フォルダー|控えの時点の写し（core-store の B-035）、取り込みの展開の場所。終われば消す|第8章 5.2、5.3|
