# app-client（殻。Tauri の命令、状態機械、起動と裏の待ち行列、OS との接点）

## 受ける節
- 第1章：[6.1 アプリの層](../../../../docs/jp/design/01_基本設計書_全体構成.md#61-アプリの層)、[6.2 画面と中心の間](../../../../docs/jp/design/01_基本設計書_全体構成.md#62-画面と中心の間)、[7 実行時の場面](../../../../docs/jp/design/01_基本設計書_全体構成.md#7-実行時の場面)（起動の順序と8つの状態、7.1〜7.9）、[9.3 単一起動](../../../../docs/jp/design/01_基本設計書_全体構成.md#93-単一起動)
- [第2章 2.1 入力の手順](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#21-入力の手順)
- 第9章：[2.3 「この端末の記録を消す」の手順](../../../../docs/jp/design/09_基本設計書_配布と更新.md#23-この端末の記録を消すの手順)、[4.1 流れと状態](../../../../docs/jp/design/09_基本設計書_配布と更新.md#41-流れと状態)、[4.5 失敗と乗っ取り](../../../../docs/jp/design/09_基本設計書_配布と更新.md#45-失敗と乗っ取り)、[5 入手経路](../../../../docs/jp/design/09_基本設計書_配布と更新.md#5-入手経路)（持ち出しキットの作成）
- [第10章 8 OS との統合](../../../../docs/jp/design/10_基本設計書_画面とデザイン.md#8-os-との統合)
- [第1章 13 端末と人](../../../../docs/jp/design/01_基本設計書_全体構成.md#13-端末と人)（複数の端末・引き継ぎ・確かめるだけ使う人の状態。控えの中身は core-backup、揃えは core-sync）
- 読むだけ：第10章 3.1・3.2（画面と遷移。命令の群は画面に対応）、第1章 10.6（入力の確かめ）、第11章 4.1（Tauri のプラグイン）。

## 依存
- 下：core-hash を除く全ブロック（[core-common](core-common.md)（SHA256SUMS の SHA-256 は B-003）、[core-store](core-store.md)、[core-net](core-net.md)、[core-image](core-image.md)（QR の画像の確かめ）、[core-render](core-render.md)（手がかりの PDF）、[core-identity](core-identity.md)、[core-mark](core-mark.md)、[core-sign](core-sign.md)、[core-rights](core-rights.md)、[core-work](core-work.md)、[core-case](core-case.md)、[core-guidance](core-guidance.md)、[core-ref](core-ref.md)、[core-backup](core-backup.md)、[core-sync](core-sync.md)）。業務の判断を持たず、命令を受けて業務のブロックに渡し、知らせを画面へ送る（第1章 6.1）。
- 上：[ui](ui.md)（命令を呼び、知らせを購読する。依存の逆転は `Event` の型を本ブロックが定める）。
- Linux の鍵保管の合言葉（第2章 7.5）の強さは、core-identity が core-backup に依存しないため、本ブロックが先に `PassphrasePolicy::check`（B-245）を通してから `Keystore::unlock` に渡す。
- 外部との境界：B-331（配布物の取得。入れ替えは Tauri の更新の部品。第9章 4.3）、B-336（opener：`mailto:`、URL、`.ics`）、B-339（OS の通知）、B-340（deep-link、保存のフォルダーの監視）、B-341（OS のコード署名の検証）。
- ブロックをまたぐ配線は本ブロックが行う：参照情報（core-ref）を core-case・core-guidance・core-identity へ渡す、個人のルートの作り直し（core-identity）の行を core-sync の揃えに乗せる、拡張の `.wacz` を core-case へ、`Device` の控えの置き場を core-sync の `backup_folder` から core-backup へ、`WipeNotice`（消す前の請求の期間）を ui へ。

## クラス図
```mermaid
classDiagram
  class AppState {
    <<enumeration>>
    BeforeFirstRun
    VerifyOnly
    NoConsent
    Normal
    Over20Years
    BelowMinimumVersion
    MigrationFailed
    Successor  %% 引き継ぎとして開く（読み取り専用。第8章 5.3）
  }
  class App {
    +build(cfg: AppConfig) App  %% 全 core の部品を束ねる（paths・schema・keystore・identity・chain・settings・http・reach・scheduler・ref_store・consent・fetcher・timestamps・works・fonts・onnx・sync）
    +state() AppState
    +case_env() CaseEnv  %% core-case・core-backup・core-sync の Env をその場で組む
    +backup_env() BackupEnv
    +sync_env() SyncEnv
    +start_sync()  %% 鍵保管が解けた後に core-sync の Node を起こし、PeerBundleSource を core-ref に足す
    +take_inbound()
    +RwLock data_gate  %% 裏の処理・書き出し・登録は読みの鍵、控えの取り込みは書きの鍵（取り込みの間に記録を書かせない）
    +AtomicBool registering  %% 登録の途中は控えを作らない（第8章 5.2）
    +Cancel backup_cancel  %% 利用者の控えの作成・取り込み・引き継ぎの開きの取り消し（書き出しの印と別。第1章 10.5）
    +Cancel backup_bg_cancel  %% 裏の控えを止める印（利用者の控えの処理が始まると立てる）
    +AtomicBool backup_user_active  %% 利用者の控えの処理の間（裏の控えは飛ばす）
    +AtomicBool backup_bg_running  %% 裏の控えが走る間（利用者の処理はその終わりを待つ）
  }
  class AppConfig {
    +String identifier  %% 窓の識別子と OS の鍵保管の service（引き継ぎの窓は jp.nrsd.c2pa4cosplayer.successor.名）
    +Option~String~ successor  %% 引き継ぎの窓の名（殻の --successor。第8章 5.3）
    +Paths paths
    +Path assets_dir
    +String app_version
    +String platform  %% 更新の案内の鍵（linux-x86_64 等）
    +KeystoreKind keystore  %% Os | File | Memory
    +bool online
    +bool with_models
    +[Url] sources  %% 公開ページとミラー
    +Option~Path~ bundled_reference
    +[u8] trusted_root  %% TUF の初版の root
    +String update_pubkey  %% minisign
    +bool self_update  %% Flatpak の版は偽（第9章 2.1。殻が FLATPAK_ID で決める）
    +bool install_read_only  %% 更新を入れ替えられない場所（macOS の読み取り専用の場所）からの起動（第9章 2.1。殻が実行物の道で決める）
    +Option~[TsaCredential]~ tsa_override  %% 試験の手元の TSA（第17稿 2.5。本番は無し）
    +EventSink events
    +OsBridge os
  }
  class Startup {
    +cpu_supported() bool  %% x86-64-v2 の7つの機能を見る（本体は core-mark の B-104。第11章 3.1）。殻は単一起動の登録の直後（setup の先頭、窓の前）に呼び、対応しなければ dialog で示して終了（第1章 7）
    +run(app) StartupReport  %% 直列：update-pending → 記録・時計の版 → RunMarker → 同意・規約の変更 → 移行 →（通れば）時計の床・既定・設定の移行 → 最低限の版 → モデルの照合 → 範囲 → 署名の情報と鍵保管 → 状態
    +second_instance(app, args) [Path]  %% 2つ目の起動から受けた写真・フォルダー → dropped_files
    +deep_links_in(args) [String]  %% 起動の引数・2つ目の起動の引数の c2pa4cosplayer: の URL（Linux・Windows）。殻が裏で deep_link へ
    +on_close(app) bool  %% 作業の保存、閉じる時の控え、印を消す。控えた更新があれば真
    +on_os_exit(app)  %% 作業の保存と update-pending の印だけ
    +log_main_window(begun, created)  %% 殻が主の窓の build の前（偽）と後（真）に呼び、setup の始めからの所要時間を記録に書く（第1章 10.4）。run も終わりに所要時間を書く
    +webview2_browser_args(configured, extra) Option~String~  %% 殻が WebView2 に API で渡すブラウザの引数。環境変数 WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS の中身を窓の設定（無ければ wry の既定）の後ろに足す（殻が引数を渡すと WebView2 は環境変数の引数を足さないため）
  }
  class StartupReport {
    +AppState state
    +bool last_exit_was_clean
    +bool terms_changed
    +bool keystore_locked
    +bool applied_pending_update
  }
  class BackgroundJobs {
    +schedule_all(app, last_exit_was_clean)  %% core-net の Scheduler へ JobKind の順。24時間ごとは every、回線の復帰で積み直す
    +cleanup_after_crash(app)
    +pending_timestamps(app)
    +ref_and_update(app)
    +device_sync(app)
    +alarms(app)
  }
  class Commands {
    +startup  %% B-280（verify_only も）
    +identity  %% B-281
    +backup  %% B-282
    +home  %% B-283
    +export  %% B-284
    +works  %% B-285
    +cases  %% B-286
    +guidance  %% B-287
    +grants  %% B-288
    +identity_status  %% B-289
    +settings  %% B-290
    +notices  %% B-291
    +editor  %% B-292
    +os  %% B-293
    +guarded(app, cmd, f)  %% Guard::check_state を通してから呼ぶ
  }
  class Guard {
    +check_state(cmd, state) Result  %% ui.md の表（群 × 8状態。読み取り専用は記録を変える命令を断る。INP-019）
    +scope(app, path) Result  %% アプリの場所の下か、選んだ・落としたパスの下（INP-020）
    +allow(app, paths)  %% 選ぶ窓・落とす・深いリンク・監視のフォルダー・既定の書き出し先だけが範囲に足す（第1章 6.2。.. を含む道は断る）
  }
  class EventSink {
    <<trait>>
    +emit(e: Event)  %% app-tauri は AppHandle::emit。試験は記憶
  }
  class Event {
    <<enumeration>>
    Progress
    Notice
    SaveState
    UpdateReady
    StartupPrompt
    DroppedFiles
    PeerEvent
  }
  class Updater {
    +check() Option~Available~  %% Sources の順に版の流れの案内（プレビュー版は2つの案内のうち検証に通った物の版の高い方。第9章 5.1）→ core-ref の TUF で検証。24時間以内は飛ばす
    +check_now() Option~Available~  %% 飛ばさない確かめ（取り直し）
    +attempt(av)  %% 取得と検証、状態（G-21 の行）と知らせ。取り直しは NET で返す
    +download(available) Staged  %% 従量制なら取らない、空き2倍、500MB・30分、取得後に SHA-256 と大きさ（UPD-001・002）
    +verify(staged) Staged  %% minisign（Ed・ED）と版の一致（UPD-003）。通れば device.update.staged
    +apply_on(trigger: Close | Now | NextStart)  %% 入れ替えは app-tauri（plugin の install と restart）
    +pending() bool  %% 起動の先頭：update-pending の印と控えがあれば真（殻が画面の前に入れ替える）
    +clear_pending_marker()  %% 入れ替えの後（成功・失敗とも）
    +import_update_file(path) Staged  %% 持ち出しキット：500MB、キットの dist/tuf/（無ければ reference/tuf/）と dist/latest.json、CodeSignVerifier、minisign（UPD-004・005）
  }
  class CodeSignVerifier {
    <<trait>>
    +verify(artifact) Result  %% B-341 の OS の API。未実装の環境は UPD-005
  }
  class OsBridge {
    <<trait>>
    +notify(kind, title, body)  %% 完了と期限だけ（文言の鍵 core.client.notify.＜名＞）
    +open_url(url)
    +open_mailto(to, subject, body)
    +pick_files(filter) [Path]
    +pick_folder() Path
    +pick_folder_from(start) Option~Path~  %% 訂正版の置き場（既定は元の場所の親）
    +restart()
    +exit()
    +user_verify(enabled, reason) AuthOutcome  %% OS の本人の確かめ（既定は core-identity の OsAuth。第2章 7.4）。引き継ぎの窓は OS の知らせを出さない
    +trash(path) Result  %% 取り下げた事件の証拠を OS のごみ箱へ（第6章 7。試験の橋は試験の場所の中へ）
    +display_output() Option~String~  %% 窓の画面の接続口の名（殻の Linux は GTK から。第4章 14.3）
    +display_icc(output) Option~Icc~  %% 既定は core-image の B-071。試験の橋は置いた ICC
  }
  class OsBridgeOps {
    +deep_link(app, url) Result  %% c2pa4cosplayer://import?path=… → Downloads か監視のフォルダーの下だけ（INP-020）→ import_capture → 届いた記録の行と知らせ（同じ記録は1つ）。外れたら capture_failed の知らせ
    +drop(app, paths, screen)  %% dropped_files
    +scan_watch_folder(app) [Path]  %% 5秒ごと。監視の場所は第6章 2.2.2。見た名前は imported_wacz に残す
    +mailto_url(to, subject, body) Option~String~  %% 2,000 文字まで
  }
  class Wipe {
    +retention_notice(app) WipeNotice  %% 最後の控え、請求の期間の鍵、確認の語
    +wipe_device(app, confirm_word) WipeReport  %% 第9章 2.3 の4の順（INP-021）
  }
  class PortableKit {
    +portable_kit(app, dest) KitReport  %% README.txt、dist/<版>/<OS>/、dist/latest.json、dist/tuf/、reference/、SHA256SUMS（第9章 5）
    +keep_distributable(app, version, artifact, sig, meta: KitMeta?)  %% kits/ に1版。照らしに通った更新の写しを、元の名・案内・組と一緒に
  }
  class Notices {
    +all(app) [NoticeItem]  %% 第10章 3.7 の全部（規約・参照情報・訂正・VEX・更新・更新した版の変更点（`state/updated-from` と組み込みの CHANGELOG.md の版の節。`changelog::changes`）・控え・期限・空き・鍵の期限・時刻証明の待ち）
    +mark_read(app, id)
    +deadlines_for(app, case) [DeadlineDue]
  }
  Startup --> AppState
  Startup --> StartupReport
  App --> AppConfig
  App ..> EventSink
  App ..> OsBridge
  Commands ..> Guard
  Commands ..> App
  EventSink --> Event
  Commands ..> Updater
  Updater ..> CodeSignVerifier
  Commands ..> OsBridgeOps
  OsBridgeOps ..> OsBridge
  Commands ..> Wipe
  Commands ..> PortableKit
  Commands ..> Notices
  BackgroundJobs ..> App
```

## 橋（このブロックが所有する命令と知らせ。ui が呼ぶ）
|番号|命令|画面|由来|
|---|---|---|---|
|B-280|`get_startup_state`、`verify_only`、`set_language`、`get_terms`、`record_consent`、`device_link_qr`（新しい端末のリンク。身元のある端末は SYN-008）|G-01、G-02|第1章 7.1、第8章 5.4|
|B-281|`validate_identity_input`、`identity_draft_save`／`load`、`create_identity`、`keystore_status`、`set_keystore_passphrase`、`unlock_keystore`、`keystore_can_use_file`・`use_passphrase_keystore`（鍵保管に書けない Linux の初回に合言葉のファイルへ替える。第2章 7.5）、`notice_code`、`notice_texts(level, lang, platform)`|G-03、G-04|第2章 2.1|
|B-282|`backup_destinations`、`add_destination`、`remove_destination`、`check_passphrase`、`backup_originals_estimate`、`set_backup_options(include_originals)`、`create_backup`、`set_backup_schedule`、`emergency_kit`、`restore_backup(path, secret, merge, stop_at_gap)`、`decode_recovery_qr(image)`、`open_as_successor`（引き継ぎの窓の中だけ）、`open_successor_window(name)`、`list_successors`、`remove_successor(name)`、`unlock_backup_key(passphrase)`、`recreate_recovery_key(passphrase)`、`cancel_backup`|G-05、G-06、G-20|第1章 7.7・13|
|B-283|`home_summary`、`recover_after_crash`、`template_drafts`、`pending_timestamps`、`session_rename`、`session_delete`|G-07|第1章 7.8、7.9、第4章 11.5|
|B-284|`probe_photos`、`create_session`、`open_session`、`list_presets`、`session_grid`、`auto_place_all`、`place_pending`（最初の自動配置）、`cancel_auto_place`、`relink_photo`、`relink_folder`、`remove_photo`、`photo_extensions`、`bulk_edit`、`adopt_template_version`、`get_scope_options`、`available_countries`、`set_scope`、`preview_enclosure`、`precheck`、`start_export`、`cancel_export`、`export_result`、`platform_residual(preset)`、`open_output_folder`、`configure_session`（1枚の書き出しの選び）、`default_template_id`、`save_custom_preset`|G-08〜G-11|第1章 7.2|
|B-285|`list_works`、`work_detail`、`check_work_id(text)`（G-12 の識別番号の欄）、`regenerate_enclosure`、`corrections_pending`、`original_issues`（G-12 の原本の印）、`find_originals(dir)`・`cancel_find_originals`（原本を探す）、`errata(id, dest)`、`correct_work`、`record_published`、`link_original`、`search_urls`、`inspect_image`、`match_image`、`verify_enclosure_folder`、`clues`、`export_clues`、`work_thumbnail`（作品の縮小の画像）、`session_of_work`（作品から作業へ）|G-12、G-13、G-24|第1章 7.4|
|B-286|`normalize_url`、`match_image`、`import_capture`、`register_case`、`cancel_register`、`tsa_accounts`、`list_cases`、`case_detail`、`check_now`、`record_status(id, kind, fields)`（事業者の応答・削除・再掲載）、`export_bundle`、`withdraw_case`、`case_deadlines`、`export_ics`|G-14〜G-16|第1章 7.3、第6章 6.1|
|B-287|`guidance_options`、`guidance_draft`、`record_filing`、`references`、`operator_steps`|G-17|第7章|
|B-288|`list_grants`、`create_grant`、`create_revoke`、`co_rights_draft`、`co_rights_countersign`、`import_grant`、`renewals_due`、`renew_grant(id, out_dir)`、`usable_grants(shoot, taken_at)`（G-08 の選べる承認書）、`send_document`、`contact_qr`、`contact_passphrase`、`add_contact`、`safety_number`、`confirm_contact`、`remove_contact`、`send_template`、`peers`|G-18|第2章 5|
|B-289|`identity_status`、`update_identity`、`rotate_root`（作り直しの行は端末の同期で他の端末へ）、`identity_history`、`add_past_root_from_image`|G-19|第2章 3.4、3.6|
|B-290|`get_settings`、`set_setting`、`open_log_dir`、`open_data_dir`、`link_device`、`devices`、`remove_device`、`portable_kit`、`import_update_file`、`import_reference_file`、`set_tsa_account`／`remove_tsa_account`（鍵保管へ。`settings.json` には番号と名前だけ）、`wipe_device`、`exit_app`（消せなかった物を示した後の終了）、`confirm_close`（長い処理の途中の閉じるで止めて閉じるを選んだ印。第1章 10.5）、`consent`、`retention_notice`|G-20|第9章 2.3、5、第10章 10|
|B-291|`notices`（参照情報・訂正・更新・控え・期限・空き・VEX・鍵の期限をまとめる）、`mark_read`、`help(screen)`、`compose_feedback`、`open_mailto`、`crash_reports`、`send_crash_report`、`about`（自身のコード署名の発行元を含む）、`licenses`、`terms_full`、`vex_report`（VEX の行）|G-21〜G-23|第10章 6.3、9|
|B-292|`templates_*`、`open_edit`、`preview`、`display_changed`（窓の画面の ICC が前のプレビューから変わったか、第4章 9.4）、`apply_edit`、`apply_edits`（揃え・等間隔を1段）、`undo`、`redo`、`history`、`goto`、`import_layer_image`、`import_font`、`missing_glyphs`、`set_sample_photo`、`save_template`、`save_from_session`、`grid_thumbnail`（G-09 の格子の縮小の画像と要手直しの理由）、`save_template_as`、`edit_document`（開いている文書）、`fonts_list`、`pick_color`（写真から色を拾う）|G-25|第4章 9、13|
|B-293|`open_url`、`pick_files`／`pick_folder`／`pick_folder_from(start)`、`dropped`（落とされたファイルの経路）、`verify_os_password`（第2章 7.4 の PAM）、`decode_qr_image`（QR の画像を読む）|全画面|第1章 6.2、第10章 8、第2章 7.4|
|B-294|知らせ：`progress`、`notice`、`save_state`、`update_ready`、`startup_prompt`、`dropped_files`、`close_blocked`（利用者の長い処理の途中の閉じる。第1章 10.5）、`peer_event`（`inbound_document`・`inbound_template`・`sync_request`。core-sync の `Endpoint::accept` から）（CPU の窓だけは画面の前に OS の dialog）|全画面|第1章 6.2|
|B-295|起動時の値 `webview_info { user_agent, accept_language, lang }`|—|第1章 6.2|
- 命令と型の生成（第1章 6.2、第17稿 5.1）：本ブロックの命令の署名と境界の型（Rust）が正。binary `gen-bindings`（feature `bindings`）が `ui/src/lib/bindings.ts`・`dev/generated/commands.json`（版2：名前・引数・戻り・群・許す状態・画面）・`dev/generated/screens.json`（`guard.rs` の `SCREEN_STATES`。ui.md の表と1対1）を書く。鮮度は試験 `bindings_up_to_date`、表との一致は P-13 の `tools/bridges.py --check`。L1 の試験（`tests/seq_01〜12.rs`）が全命令の戻りを `dev/generated/fixtures/<命令>.json` に書く（第17稿 5.7。設計上失敗する命令は `{"error": {number, args}}` の形）。
- 長い処理は種類ごとに1つ（第1章 10.5）：`start_export`・`register_case`・`auto_place_all`（と同じ印の `place_pending`）はそれぞれの動作中の印（`App.export_running`・`registering`・`auto_place_running`）を見て、動いていれば INP-022。登録と自動配置は取り消せる（`cancel_register`・`cancel_auto_place`。殻では裏の糸で走らせ、画面を止めない）。写真ごとの並列は `std::thread::scope`（`Exporting::parallelism` の数。第17稿 2.2）。

## 算法（trait の後ろ）
- 本ブロックは算法を持たない。CPU の確かめ（第11章 3.1）と単一起動（tauri-plugin-single-instance）は部品の呼び出し。更新の電子署名の検証は core-store の `Minisign`（B-034）を呼び、OS のコード署名の検証は `CodeSignVerifier`（B-341）。
- crate は2つ：`app-client`（library。本ページの型を全部持つ。tauri に依らず試せる）と `app-tauri`（binary。`dev/src/app-tauri`。plugin の登録、`#[tauri::command]` の包み、`EventSink`・`OsBridge` の実装。webkit2gtk のある機械で組む）。

## データ設計（このブロックが形を持つ記録）
|記録|形|欄|由来|
|---|---|---|---|
|`state/running`|空のファイル|起動で作り、正しく閉じた時に消す|第8章 2.1、第1章 7.8|
|`state/update-pending`|空のファイル|OS の終了で置き、次の起動で入れ替えてから消す|第9章 4.1|
|`consent.json`（`nrsd.consent/1`）|JSON|同意した規約の版、日時、言語|第12章 4.3、第2章 2.1|
|`identity/draft.json`（`nrsd.identity_draft/1`。書くのは core-identity の `Draft`）|JSON|初回の入力の途中（第2章 2.1「途中でやめても」）|第2章 2.1、第8章 2.1|
|既読のお知らせ|`settings.json` の `notices.read`（端末に依らない。core-store の `Settings`）|お知らせの番号と既読の日時|第10章 10|
|`kits/`（キャッシュ）|フォルダー|持ち出しキット用の配布物の写し（1版）|第9章 5|
|控えた更新|`settings.json` の `device.update.staged`（端末ごと）|版、配布物の場所、SHA-256、更新の電子署名、検証済みの印|第9章 4.1|
|監視のフォルダー|`settings.json` の `device.registration.watch_folder`・`imported_wacz`・`arrived`（端末ごと）|拡張の `.wacz` の置き場、見た名前、届いた記録の行（G-21 の知らせ。鍵は元のファイルの SHA-256）|第6章 2.2.2、第10章 8|
|`fonts/`（データの場所）|フォルダー|持ち込みのフォントの写し（起動のたびに同梱の後に読む）|第4章 6.4|
