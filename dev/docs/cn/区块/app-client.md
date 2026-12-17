# app-client（外壳。Tauri的命令、状态机、启动与后台的队列、与OS的接点）

## 承担的节
- 第1章：[6.1 应用的层](../../../../docs/cn/design/01_基本设计书_整体结构.md#61-应用的层)、[6.2 界面与核心之间](../../../../docs/cn/design/01_基本设计书_整体结构.md#62-界面与核心之间)、[7 运行时的场景](../../../../docs/cn/design/01_基本设计书_整体结构.md#7-运行时的场景)（启动的顺序与8个状态、7.1〜7.9）、[9.3 单一启动](../../../../docs/cn/design/01_基本设计书_整体结构.md#93-单一启动)
- [第2章 2.1 输入的步骤](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#21-输入的步骤)
- 第9章：[2.3 “清除此终端的记录”的步骤](../../../../docs/cn/design/09_基本设计书_分发与更新.md#23-清除此终端的记录的步骤)、[4.1 流程与状态](../../../../docs/cn/design/09_基本设计书_分发与更新.md#41-流程与状态)、[4.5 失败与劫持](../../../../docs/cn/design/09_基本设计书_分发与更新.md#45-失败与盗用)、[5 获取途径](../../../../docs/cn/design/09_基本设计书_分发与更新.md#5-获取途径)（随身套件的制作）
- [第10章 8 与OS的集成](../../../../docs/cn/design/10_基本设计书_界面与设计.md#8-与操作系统的集成)
- [第1章 13 终端与人](../../../../docs/cn/design/01_基本设计书_整体结构.md#13-终端与人)（多台终端・交接・仅用于核验的人的状态。备份的内容为core-backup，对齐为core-sync）
- 只读：第10章 3.1・3.2（界面与迁移。命令的群组与界面对应）、第1章 10.6（输入的确认）、第11章 4.1（Tauri的插件）。

## 依赖
- 下层：除core-hash以外的全部区块（[core-common](core-common.md)（SHA256SUMS的SHA-256为B-003）、[core-store](core-store.md)、[core-net](core-net.md)、[core-image](core-image.md)（QR图片的确认）、[core-render](core-render.md)（线索的PDF）、[core-identity](core-identity.md)、[core-mark](core-mark.md)、[core-sign](core-sign.md)、[core-rights](core-rights.md)、[core-work](core-work.md)、[core-case](core-case.md)、[core-guidance](core-guidance.md)、[core-ref](core-ref.md)、[core-backup](core-backup.md)、[core-sync](core-sync.md)）。不持有业务的判断，接收命令后交给业务的区块，并把通知发送到界面（第1章 6.1）。
- 上层：[ui](ui.md)（调用命令，订阅通知。依赖的反转为`Event`的类型由本区块定义）。
- Linux密钥存储口令（第2章 7.5）的强度：因core-identity不依赖core-backup，由本区块先通过`PassphrasePolicy::check`（B-245）后再传给`Keystore::unlock`。
- 与外部的边界：B-331（分发物的获取。替换为Tauri的更新组件。第9章 4.3）、B-336（opener：`mailto:`、URL、`.ics`）、B-339（OS的通知）、B-340（deep-link、保存文件夹的监视）、B-341（OS代码签名的验证）。
- 跨区块的接线由本区块进行：把参考信息（core-ref）传给core-case・core-guidance・core-identity，把个人根证书重新制作（core-identity）的行放到core-sync的对齐上，把扩展的`.wacz`交给core-case，把`Device`的备份存放处从core-sync的`backup_folder`交给core-backup，把`WipeNotice`（清除前的请求期间）交给ui。

## 类图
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
    Successor  %% 作为交接打开（只读。第8章 5.3）
  }
  class App {
    +build(cfg: AppConfig) App  %% 捆绑全部core组件（paths・schema・keystore・identity・chain・settings・http・reach・scheduler・ref_store・consent・fetcher・timestamps・works・fonts・onnx・sync）
    +state() AppState
    +case_env() CaseEnv  %% 当场组装core-case・core-backup・core-sync的Env
    +backup_env() BackupEnv
    +sync_env() SyncEnv
    +start_sync()  %% 密钥存储解锁后启动core-sync的Node，并把PeerBundleSource加入core-ref
    +take_inbound()
    +RwLock data_gate  %% 后台处理・导出・登记持读锁，备份的导入持写锁（导入期间不让写记录）
    +AtomicBool registering  %% 登记途中不制作备份（第8章 5.2）
    +Cancel backup_cancel  %% 取消使用者的备份制作・导入・交接的打开（与导出的标记分开。第1章 10.5）
    +Cancel backup_bg_cancel  %% 停止后台备份的标记（使用者的备份处理开始时设立）
    +AtomicBool backup_user_active  %% 使用者的备份处理期间（后台备份跳过）
    +AtomicBool backup_bg_running  %% 后台备份运行期间（使用者的处理等待其结束）
  }
  class AppConfig {
    +String identifier  %% 窗口的标识符与OS密钥存储的service（交接窗口为jp.nrsd.c2pa4cosplayer.successor.名称）
    +Option~String~ successor  %% 交接窗口的名称（外壳的--successor。第8章 5.3）
    +Paths paths
    +Path assets_dir
    +String app_version
    +String platform  %% 更新公告的键（linux-x86_64等）
    +KeystoreKind keystore  %% Os | File | Memory
    +bool online
    +bool with_models
    +[Url] sources  %% 公开页面与镜像
    +Option~Path~ bundled_reference
    +[u8] trusted_root  %% TUF的初版root
    +String update_pubkey  %% minisign
    +bool self_update  %% Flatpak版为假（第9章 2.1。外壳依FLATPAK_ID决定）
    +bool install_read_only  %% 从无法替换更新的位置（macOS的只读位置）启动（第9章 2.1。外壳依可执行文件的路径决定）
    +Option~[TsaCredential]~ tsa_override  %% 测试用的本地TSA（第17稿 2.5。正式版无）
    +EventSink events
    +OsBridge os
  }
  class Startup {
    +cpu_supported() bool  %% 检查x86-64-v2的7项特性（本体为core-mark的B-104。第11章 3.1）。外壳在登记单一启动之后立即调用（setup开头、创建窗口之前），不支持时以dialog提示并退出（第1章 7）
    +run(app) StartupReport  %% 串行：update-pending → 日志・时钟文件的版本 → RunMarker → 同意・条款变更 → 迁移 →（通过时）时钟的下限・默认・设置的迁移 → 最低版本 → 模型的核对 → 范围 → 签名信息与密钥存储 → 状态
    +second_instance(app, args) [Path]  %% 第2次启动收到的照片・文件夹 → dropped_files
    +deep_links_in(args) [String]  %% 启动参数・第2次启动参数中的c2pa4cosplayer:的URL（Linux・Windows）。外壳在后台交给deep_link
    +on_close(app) bool  %% 保存作业、关闭时的备份、删除标记。有暂存的更新则为真
    +on_os_exit(app)  %% 仅保存作业并放置update-pending标记
    +log_main_window(begun, created)  %% 外壳在build主窗口之前（假）与之后（真）调用，把从setup开始起的所需时间写入日志（第1章 10.4）。run也在结束时写入所需时间
    +webview2_browser_args(configured, extra) Option~String~  %% 外壳通过API传给WebView2的浏览器参数。把环境变量WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS的内容加在窗口设置（没有则为wry的默认）之后（因为外壳传入自己的参数时，WebView2不再添加环境变量的参数）
  }
  class StartupReport {
    +AppState state
    +bool last_exit_was_clean
    +bool terms_changed
    +bool keystore_locked
    +bool applied_pending_update
  }
  class BackgroundJobs {
    +schedule_all(app, last_exit_was_clean)  %% 按JobKind的顺序放入core-net的Scheduler。每24小时用every，网络恢复时重新排队
    +cleanup_after_crash(app)
    +pending_timestamps(app)
    +ref_and_update(app)
    +device_sync(app)
    +alarms(app)
  }
  class Commands {
    +startup  %% B-280（含verify_only）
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
    +guarded(app, cmd, f)  %% 经Guard::check_state之后调用
  }
  class Guard {
    +check_state(cmd, state) Result  %% ui.md的表（群组×8状态。只读状态拒绝改变记录的命令。INP-019）
    +scope(app, path) Result  %% 应用的位置之下，或所选・拖放的路径之下（INP-020）
    +allow(app, paths)  %% 仅选择窗口・拖入・深度链接・监视的文件夹・默认的导出目标加入范围（第1章 6.2。含..的路径拒绝）
  }
  class EventSink {
    <<trait>>
    +emit(e: Event)  %% app-tauri用AppHandle::emit。测试为内存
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
    +check() Option~Available~  %% 按Sources的顺序取版本流程的说明（预览版取两个说明中通过验证者的版本较高者。第9章 5.1）→ 以core-ref的TUF验证。24小时内跳过
    +check_now() Option~Available~  %% 不跳过的确认（重试）
    +attempt(av)  %% 获取与验证、状态（G-21的行）与通知。重试时以NET返回
    +download(available) Staged  %% 计量网络不取、空闲2倍、500MB・30分钟、取得后核对SHA-256与大小（UPD-001・002）
    +verify(staged) Staged  %% minisign（Ed・ED）与版本一致（UPD-003）。通过则device.update.staged
    +apply_on(trigger: Close | Now | NextStart)  %% 替换由app-tauri进行（plugin的install与restart）
    +pending() bool  %% 启动开头：若有update-pending标记与暂存则为真（外壳在窗口前替换）
    +clear_pending_marker()  %% 替换之后（成功・失败均是）
    +import_update_file(path) Staged  %% 随身套件：500MB、套件的dist/tuf/（没有则reference/tuf/）与dist/latest.json、CodeSignVerifier、minisign（UPD-004・005）
  }
  class CodeSignVerifier {
    <<trait>>
    +verify(artifact) Result  %% B-341的OS API。未实现的环境为UPD-005
  }
  class OsBridge {
    <<trait>>
    +notify(kind, title, body)  %% 仅完成与期限（文字的键core.client.notify.＜名＞）
    +open_url(url)
    +open_mailto(to, subject, body)
    +pick_files(filter) [Path]
    +pick_folder() Path
    +pick_folder_from(start) Option~Path~  %% 订正版的位置（默认为原位置的上级）
    +restart()
    +exit()
    +user_verify(enabled, reason) AuthOutcome  %% OS的本人确认（默认为core-identity的OsAuth。第2章 7.4）。交接窗口不发出OS的通知
    +trash(path) Result  %% 把撤回案件的证据移到OS回收站（第6章 7。测试的桥移到测试位置内）
    +display_output() Option~String~  %% 窗口所在显示器的接口名（外壳在Linux上从GTK取得。第4章 14.3）
    +display_icc(output) Option~Icc~  %% 默认为core-image的B-071。测试的桥返回所放置的ICC
  }
  class OsBridgeOps {
    +deep_link(app, url) Result  %% c2pa4cosplayer://import?path=… → 仅Downloads或监视文件夹之下（INP-020）→ import_capture → 收到的记录的行与通知（同一记录为1条）。超出时为capture_failed的通知
    +drop(app, paths, screen)  %% dropped_files
    +scan_watch_folder(app) [Path]  %% 每5秒。监视的位置见第6章 2.2.2。已见的名称记在imported_wacz
    +mailto_url(to, subject, body) Option~String~  %% 至2,000字
  }
  class Wipe {
    +retention_notice(app) WipeNotice  %% 最后的备份、请求期间的键、确认词
    +wipe_device(app, confirm_word) WipeReport  %% 第9章 2.3第4步的顺序（INP-021）
  }
  class PortableKit {
    +portable_kit(app, dest) KitReport  %% README.txt、dist/<版本>/<OS>/、dist/latest.json、dist/tuf/、reference/、SHA256SUMS（第9章 5）
    +keep_distributable(app, version, artifact, sig, meta: KitMeta?)  %% kits/中1个版本。通过核对的更新的副本，与原名、更新说明、组一起
  }
  class Notices {
    +all(app) [NoticeItem]  %% 第10章 3.7的全部（条款・参考信息・订正・VEX・更新・已更新版本的变更点（`state/updated-from`与内置的CHANGELOG.md的该版本节。`changelog::changes`）・备份・期限・空闲・密钥期限・时间戳等待）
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

## 桥（本区块所有的命令与通知。由ui调用）
|编号|命令|界面|由来|
|---|---|---|---|
|B-280|`get_startup_state`、`verify_only`、`set_language`、`get_terms`、`record_consent`、`device_link_qr`（新设备的连接。已有签名信息的设备为 SYN-008）|G-01、G-02|第1章 7.1、第8章 5.4|
|B-281|`validate_identity_input`、`identity_draft_save`／`load`、`create_identity`、`keystore_status`、`set_keystore_passphrase`、`unlock_keystore`、`keystore_can_use_file`・`use_passphrase_keystore`（Linux首次无法写入密钥存储时改用口令文件。第2章 7.5）、`notice_code`、`notice_texts(level, lang, platform)`|G-03、G-04|第2章 2.1|
|B-282|`backup_destinations`、`add_destination`、`remove_destination`、`check_passphrase`、`backup_originals_estimate`、`set_backup_options(include_originals)`、`create_backup`、`set_backup_schedule`、`emergency_kit`、`restore_backup(path, secret, merge, stop_at_gap)`、`decode_recovery_qr(image)`、`open_as_successor`（仅在交接窗口中）、`open_successor_window(name)`、`list_successors`、`remove_successor(name)`、`unlock_backup_key(passphrase)`、`recreate_recovery_key(passphrase)`、`cancel_backup`|G-05、G-06、G-20|第1章 7.7・13|
|B-283|`home_summary`、`recover_after_crash`、`template_drafts`、`pending_timestamps`、`session_rename`、`session_delete`|G-07|第1章 7.8、7.9、第4章 11.5|
|B-284|`probe_photos`、`create_session`、`open_session`、`list_presets`、`session_grid`、`auto_place_all`、`place_pending`（最初的自动布局）、`cancel_auto_place`、`relink_photo`、`relink_folder`、`remove_photo`、`photo_extensions`、`bulk_edit`、`adopt_template_version`、`get_scope_options`、`available_countries`、`set_scope`、`preview_enclosure`、`precheck`、`start_export`、`cancel_export`、`export_result`、`platform_residual(preset)`、`open_output_folder`、`configure_session`（单张导出的选择）、`default_template_id`、`save_custom_preset`|G-08〜G-11|第1章 7.2|
|B-285|`list_works`、`work_detail`、`check_work_id(text)`（G-12的识别编号栏）、`regenerate_enclosure`、`corrections_pending`、`original_issues`（G-12的原图标记）、`find_originals(dir)`・`cancel_find_originals`（查找原图）、`errata(id, dest)`、`correct_work`、`record_published`、`link_original`、`search_urls`、`inspect_image`、`match_image`、`verify_enclosure_folder`、`clues`、`export_clues`、`work_thumbnail`（作品的缩略图）、`session_of_work`（从作品到作业）|G-12、G-13、G-24|第1章 7.4|
|B-286|`normalize_url`、`match_image`、`import_capture`、`register_case`、`cancel_register`、`tsa_accounts`、`list_cases`、`case_detail`、`check_now`、`record_status(id, kind, fields)`（事业者的应答・删除・再发布）、`export_bundle`、`withdraw_case`、`case_deadlines`、`export_ics`|G-14〜G-16|第1章 7.3、第6章 6.1|
|B-287|`guidance_options`、`guidance_draft`、`record_filing`、`references`、`operator_steps`|G-17|第7章|
|B-288|`list_grants`、`create_grant`、`create_revoke`、`co_rights_draft`、`co_rights_countersign`、`import_grant`、`renewals_due`、`renew_grant(id, out_dir)`、`usable_grants(shoot, taken_at)`（G-08中可选的授权书）、`send_document`、`contact_qr`、`contact_passphrase`、`add_contact`、`safety_number`、`confirm_contact`、`remove_contact`、`send_template`、`peers`|G-18|第2章 5|
|B-289|`identity_status`、`update_identity`、`rotate_root`（重新制作的行通过终端同步发往其他终端）、`identity_history`、`add_past_root_from_image`|G-19|第2章 3.4、3.6|
|B-290|`get_settings`、`set_setting`、`open_log_dir`、`open_data_dir`、`link_device`、`devices`、`remove_device`、`portable_kit`、`import_update_file`、`import_reference_file`、`set_tsa_account`／`remove_tsa_account`（存入密钥存储。`settings.json`只有编号与名称）、`wipe_device`、`exit_app`（显示未能删除的项目后退出）、`confirm_close`（在长时间处理进行中关闭时选择了停止并关闭的标记。第1章 10.5）、`consent`、`retention_notice`|G-20|第9章 2.3、5、第10章 10|
|B-291|`notices`（汇总参考信息・订正・更新・备份・期限・空余・VEX・密钥的期限）、`mark_read`、`help(screen)`、`compose_feedback`、`open_mailto`、`crash_reports`、`send_crash_report`、`about`（含自身代码签名的发布者）、`licenses`、`terms_full`、`vex_report`（VEX 的行）|G-21〜G-23|第10章 6.3、9|
|B-292|`templates_*`、`open_edit`、`preview`、`display_changed`（窗口所在显示器的ICC自上次预览以来是否改变，第4章 9.4）、`apply_edit`、`apply_edits`（对齐・等间距作为1步）、`undo`、`redo`、`history`、`goto`、`import_layer_image`、`import_font`、`missing_glyphs`、`set_sample_photo`、`save_template`、`save_from_session`、`grid_thumbnail`（G-09的网格缩略图与需调整的理由）、`save_template_as`、`edit_document`（打开中的文档）、`fonts_list`、`pick_color`（从照片取色）|G-25|第4章 9、13|
|B-293|`open_url`、`pick_files`／`pick_folder`／`pick_folder_from(start)`、`dropped`（拖入文件的路径）、`verify_os_password`（第2章 7.4 的 PAM）、`decode_qr_image`（读取二维码图片）|全部界面|第1章 6.2、第10章 8、第2章 7.4|
|B-294|通知：`progress`、`notice`、`save_state`、`update_ready`、`startup_prompt`、`dropped_files`、`close_blocked`（在使用者开始的长时间处理进行中关闭。第1章 10.5）、`peer_event`（`inbound_document`・`inbound_template`・`sync_request`。来自core-sync的`Endpoint::accept`）（只有CPU的窗口是界面之前的OS dialog）|全部界面|第1章 6.2|
|B-295|启动时的值`webview_info { user_agent, accept_language, lang }`|—|第1章 6.2|
- 命令与类型的生成（第1章 6.2、第17稿 5.1）：以本区块的命令签名与边界的类型（Rust）为准。binary `gen-bindings`（feature `bindings`）写出`ui/src/lib/bindings.ts`・`dev/generated/commands.json`（版2：名称・参数・返回・组・允许的状态・界面）・`dev/generated/screens.json`（`guard.rs`的`SCREEN_STATES`。与ui.md的表1对1）。新鲜度由测试`bindings_up_to_date`、与表的一致由P-13的`tools/bridges.py --check`确认。L1的测试（`tests/seq_01〜12.rs`）把全部命令的返回写入`dev/generated/fixtures/<命令>.json`（第17稿 5.7。设计上会失败的命令为`{"error": {number, args}}`的形式）。
- 长处理每种1个（第1章 10.5）：`start_export`・`register_case`・`auto_place_all`（及使用同一标记的`place_pending`）各自查看运行中的标记（`App.export_running`・`registering`・`auto_place_running`），若在运行则INP-022。登记与自动布局可取消（`cancel_register`・`cancel_auto_place`。外壳在后台线程运行，不阻塞界面）。按照片并行用`std::thread::scope`（`Exporting::parallelism`的数。第17稿 2.2）。

## 算法（trait之后）
- 本区块不持有算法。CPU的确认（第11章 3.1）与单一启动（tauri-plugin-single-instance）为组件的调用。更新电子签名的验证调用core-store的`Minisign`（B-034），OS代码签名的验证为`CodeSignVerifier`（B-341）。
- crate有2个：`app-client`（library。持有本页的全部类型。不依赖tauri可测试）与`app-tauri`（binary。`dev/src/app-tauri`。plugin的注册、`#[tauri::command]`的包装、`EventSink`・`OsBridge`的实现。在有webkit2gtk的机器上构建）。

## 数据设计（本区块持有形式的记录）
|记录|形式|栏|由来|
|---|---|---|---|
|`state/running`|空文件|启动时创建，正常关闭时删除|第8章 2.1、第1章 7.8|
|`state/update-pending`|空文件|OS关机时放置，下次启动替换后删除|第9章 4.1|
|`consent.json`（`nrsd.consent/1`）|JSON|同意的条款的版本、日期时间、语言|第12章 4.3、第2章 2.1|
|`identity/draft.json`（`nrsd.identity_draft/1`。写入者为core-identity的`Draft`）|JSON|首次输入的中途（第2章 2.1“中途停止也”）|第2章 2.1、第8章 2.1|
|已读的通知|`settings.json`的`notices.read`（不依赖终端。core-store的`Settings`）|通知的编号与已读的日期时间|第10章 10|
|`kits/`（缓存）|文件夹|随身套件用分发物的副本（1个版本）|第9章 5|
|暂存的更新|`settings.json`的`device.update.staged`（按终端）|版本、分发物的位置、SHA-256、更新电子签名、已验证的标记|第9章 4.1|
|监视文件夹|`settings.json`的`device.registration.watch_folder`・`imported_wacz`・`arrived`（按终端）|扩展的`.wacz`的存放处、已见的名称、收到的记录的行（G-21的通知。键为原文件的SHA-256）|第6章 2.2.2、第10章 8|
|`fonts/`（数据位置）|文件夹|导入字体的副本（每次启动在内置字体之后读取）|第4章 6.4|
