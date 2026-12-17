# app-client (shell; Tauri commands, the state machine, start-up and the background queue, points of contact with the OS)

## Sections taken
- Chapter 1: [6.1 Layers of the app](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#61-app-layers), [6.2 Between the screen and the core](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#62-between-the-screen-and-the-core), [7 Run-time scenarios](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#7-runtime-scenarios) (the start-up order and the eight states, 7.1–7.9), [9.3 Single instance](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#93-single-instance)
- [Chapter 2, 2.1 Input procedure](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#21-input-procedure)
- Chapter 9: [2.3 Procedure of “Erase this device's records”](../../../../docs/en/design/09_Basic Design_Distribution and Updates.md#23-procedure-for-erase-this-devices-records), [4.1 Flow and states](../../../../docs/en/design/09_Basic Design_Distribution and Updates.md#41-flow-and-states), [4.5 Failures and takeover](../../../../docs/en/design/09_Basic Design_Distribution and Updates.md#45-failures-and-hijacking), [5 Acquisition routes](../../../../docs/en/design/09_Basic Design_Distribution and Updates.md#5-download-routes) (making the portable kit)
- [Chapter 10, 8 Integration with the OS](../../../../docs/en/design/10_Basic Design_Screens and Design.md#8-os-integration)
- [Chapter 1, 13 Devices and people](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#13-devices-and-people) (multiple devices, succession, the state of a person who only checks. The content of backups is core-backup; reconciliation is core-sync)
- Read-only: Chapter 10, 3.1 and 3.2 (screens and transitions; the command groups correspond to screens), Chapter 1, 10.6 (checking inputs), Chapter 11, 4.1 (Tauri plugins).

## Dependencies
- Below: all blocks except core-hash ([core-common](core-common.md) (B-003 for the SHA-256 of SHA256SUMS), [core-store](core-store.md), [core-net](core-net.md), [core-image](core-image.md) (checking QR images), [core-render](core-render.md) (the clues PDF), [core-identity](core-identity.md), [core-mark](core-mark.md), [core-sign](core-sign.md), [core-rights](core-rights.md), [core-work](core-work.md), [core-case](core-case.md), [core-guidance](core-guidance.md), [core-ref](core-ref.md), [core-backup](core-backup.md), [core-sync](core-sync.md)). It holds no business judgment; it receives commands, passes them to the business blocks, and sends notifications to the screen (Chapter 1, 6.1).
- Above: [ui](ui.md) (calls the commands and subscribes to the notifications; the dependency inversion is that this block defines the `Event` type).
- The strength of the Linux keystore passphrase (Chapter 2, 7.5): because core-identity does not depend on core-backup, this block first passes it through `PassphrasePolicy::check` (B-245) before handing it to `Keystore::unlock`.
- Boundaries with the outside: B-331 (fetching distributables; the replacement is Tauri's update component, Chapter 9, 4.3), B-336 (opener: `mailto:`, URLs, `.ics`), B-339 (OS notifications), B-340 (deep-link, watching the save folder), B-341 (OS code signature verification).
- Wiring across blocks is done by this block: passing reference information (core-ref) to core-case, core-guidance, and core-identity; putting the personal root remaking row (core-identity) onto core-sync's reconciliation; the extension's `.wacz` to core-case; the `Device` backup location from core-sync's `backup_folder` to core-backup; the `WipeNotice` (the claim period before erasing) to ui.

## Class diagram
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
    Successor  %% opened as a successor (read-only; Chapter 8, 5.3)
  }
  class App {
    +build(cfg: AppConfig) App  %% bundles every core part (paths, schema, keystore, identity, chain, settings, http, reach, scheduler, ref_store, consent, fetcher, timestamps, works, fonts, onnx, sync)
    +state() AppState
    +case_env() CaseEnv  %% builds the Env of core-case, core-backup and core-sync on the spot
    +backup_env() BackupEnv
    +sync_env() SyncEnv
    +start_sync()  %% after the keystore is unlocked, starts core-sync's Node and adds PeerBundleSource to core-ref
    +take_inbound()
    +RwLock data_gate  %% background jobs, export and registration take the read lock, importing a backup takes the write lock (no records are written during an import)
    +AtomicBool registering  %% no backup is made in the middle of a registration (Chapter 8, 5.2)
    +Cancel backup_cancel  %% cancels the user's backup creation, import or handover opening (separate from the export token; Chapter 1, 10.5)
    +Cancel backup_bg_cancel  %% stops background backups (raised when a user's backup task starts)
    +AtomicBool backup_user_active  %% during a user's backup task (background backups are skipped)
    +AtomicBool backup_bg_running  %% while a background backup runs (the user's task waits for it to end)
  }
  class AppConfig {
    +String identifier  %% the window's identifier and the OS key store's service (the handover window uses jp.nrsd.c2pa4cosplayer.successor.name)
    +Option~String~ successor  %% the handover window's name (the shell's --successor; Chapter 8, 5.3)
    +Paths paths
    +Path assets_dir
    +String app_version
    +String platform  %% key of the update manifest (linux-x86_64 etc.)
    +KeystoreKind keystore  %% Os | File | Memory
    +bool online
    +bool with_models
    +[Url] sources  %% the public page and mirrors
    +Option~Path~ bundled_reference
    +[u8] trusted_root  %% TUF's initial root
    +String update_pubkey  %% minisign
    +bool self_update  %% false for the Flatpak build (Chapter 9, 2.1; the shell decides by FLATPAK_ID)
    +bool install_read_only  %% started from a location where updates cannot be installed (read-only on macOS; Chapter 9, 2.1; the shell decides by the executable path)
    +Option~[TsaCredential]~ tsa_override  %% local TSA for tests (17th draft 2.5; none in production)
    +EventSink events
    +OsBridge os
  }
  class Startup {
    +cpu_supported() bool  %% checks the seven x86-64-v2 features (the body is core-mark's B-104; Chapter 11, 3.1); the shell calls it right after registering single-instance (top of setup, before any window) and exits with a dialog if unsupported (Chapter 1, 7)
    +run(app) StartupReport  %% serial: update-pending, logging and the clock file's version, RunMarker, consent and terms change, migration, (if it passed) the clock floor, defaults and settings migration, minimum version, model check, scope, signing information and keystore, state
    +second_instance(app, args) [Path]  %% photos and folders from the second launch, as dropped_files
    +deep_links_in(args) [String]  %% c2pa4cosplayer: URLs in the start arguments and the second start's arguments (Linux, Windows); the shell passes them to deep_link in the background
    +on_close(app) bool  %% saves sessions, backup at close, clears the marker; true if an update is staged
    +on_os_exit(app)  %% only saves sessions and places the update-pending marker
    +log_main_window(begun, created)  %% the shell calls it before (false) and after (true) building the main window, and it writes the time since the start of setup to the log (Chapter 1, 10.4); run also writes its time at the end
    +webview2_browser_args(configured, extra) Option~String~  %% browser arguments the shell passes to WebView2 through the API: the content of the environment variable WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS is appended after the window setting (or wry's defaults), because WebView2 does not add the environment variable's arguments when the shell passes its own
  }
  class StartupReport {
    +AppState state
    +bool last_exit_was_clean
    +bool terms_changed
    +bool keystore_locked
    +bool applied_pending_update
  }
  class BackgroundJobs {
    +schedule_all(app, last_exit_was_clean)  %% into core-net's Scheduler in JobKind order; every 24 hours via every; re-queued when the network returns
    +cleanup_after_crash(app)
    +pending_timestamps(app)
    +ref_and_update(app)
    +device_sync(app)
    +alarms(app)
  }
  class Commands {
    +startup  %% B-280 (also verify_only)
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
    +guarded(app, cmd, f)  %% calls after Guard::check_state
  }
  class Guard {
    +check_state(cmd, state) Result  %% the table in ui.md (group x 8 states; read-only states refuse commands that change records; INP-019)
    +scope(app, path) Result  %% under the app's locations, or under a picked or dropped path (INP-020)
    +allow(app, paths)  %% only the pickers, drops, deep links, the watch folder and the default export destination add to the scope (Chapter 1, 6.2; paths containing .. are refused)
  }
  class EventSink {
    <<trait>>
    +emit(e: Event)  %% app-tauri uses AppHandle::emit; memory in tests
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
    +check() Option~Available~  %% the manifest of the version's channel in Sources order (a preview takes the higher version of the two manifests that pass verification; Chapter 9, 5.1), verified with core-ref's TUF; skipped within 24 hours
    +check_now() Option~Available~  %% the check without skipping (retry)
    +attempt(av)  %% download and verification, the state (G-21 lines) and notices; a retry returns NET
    +download(available) Staged  %% not on metered networks, twice the free space, 500MB and 30 minutes, SHA-256 and size after download (UPD-001, 002)
    +verify(staged) Staged  %% minisign (Ed and ED) and version match (UPD-003); on success device.update.staged
    +apply_on(trigger: Close | Now | NextStart)  %% the swap is done by app-tauri (plugin install and restart)
    +pending() bool  %% at the head of start-up: true if the update-pending marker and a staged update exist (the shell swaps them before the window)
    +clear_pending_marker()  %% after the swap (whether it succeeded or failed)
    +import_update_file(path) Staged  %% portable kit: 500MB, the kit's dist/tuf/ (reference/tuf/ if absent) and dist/latest.json, CodeSignVerifier, minisign (UPD-004, 005)
  }
  class CodeSignVerifier {
    <<trait>>
    +verify(artifact) Result  %% the OS API of B-341; UPD-005 where not implemented
  }
  class OsBridge {
    <<trait>>
    +notify(kind, title, body)  %% only completion and deadlines (wording keys core.client.notify.＜name＞)
    +open_url(url)
    +open_mailto(to, subject, body)
    +pick_files(filter) [Path]
    +pick_folder() Path
    +pick_folder_from(start) Option~Path~  %% location of a corrected version (default: the parent of the original location)
    +restart()
    +exit()
    +user_verify(enabled, reason) AuthOutcome  %% the OS user check (by default core-identity's OsAuth; Chapter 2, 7.4). The handover window sends no OS notifications
    +trash(path) Result  %% moves the evidence of a withdrawn case to the OS trash (Chapter 6, 7; the test bridge moves it inside the test location)
    +display_output() Option~String~  %% the connector name of the window's display (the shell gets it from GTK on Linux; Chapter 4, 14.3)
    +display_icc(output) Option~Icc~  %% by default core-image's B-071; the test bridge returns the ICC it was given
  }
  class OsBridgeOps {
    +deep_link(app, url) Result  %% c2pa4cosplayer://import?path=… only under Downloads or the watch folder (INP-020), then import_capture, then the arrived-record row and a notice (one per record); a capture_failed notice when outside
    +drop(app, paths, screen)  %% dropped_files
    +scan_watch_folder(app) [Path]  %% every 5 seconds; the watched location is in Chapter 6, 2.2.2; seen names are kept in imported_wacz
    +mailto_url(to, subject, body) Option~String~  %% up to 2,000 characters
  }
  class Wipe {
    +retention_notice(app) WipeNotice  %% last backup, retention period keys, confirmation word
    +wipe_device(app, confirm_word) WipeReport  %% the order of Chapter 9, 2.3 step 4 (INP-021)
  }
  class PortableKit {
    +portable_kit(app, dest) KitReport  %% README.txt, dist/<version>/<OS>/, dist/latest.json, dist/tuf/, reference/, SHA256SUMS (Chapter 9, 5)
    +keep_distributable(app, version, artifact, sig, meta: KitMeta?)  %% one version under kits/; the verified update copy with its original name, manifest and set
  }
  class Notices {
    +all(app) [NoticeItem]  %% everything in Chapter 10, 3.7 (terms, reference, corrections, VEX, update, changes of the updated version (`state/updated-from` and that version's section of the built-in CHANGELOG.md; `changelog::changes`), backup, deadlines, free space, key expiry, pending timestamps)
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

## Bridges (commands and notifications owned by this block; called by ui)
|No.|Command|Screen|Origin|
|---|---|---|---|
|B-280|`get_startup_state`, `verify_only`, `set_language`, `get_terms`, `record_consent`, `device_link_qr` (linking a new device; a device with signing information gets SYN-008)|G-01, G-02|Chapter 1, 7.1; Chapter 8, 5.4|
|B-281|`validate_identity_input`, `identity_draft_save` / `load`, `create_identity`, `keystore_status`, `set_keystore_passphrase`, `unlock_keystore`, `keystore_can_use_file` / `use_passphrase_keystore` (switch to the passphrase file at first use on Linux when the keystore cannot be written; Chapter 2, 7.5), `notice_code`, `notice_texts(level, lang, platform)`|G-03, G-04|Chapter 2, 2.1|
|B-282|`backup_destinations`, `add_destination`, `remove_destination`, `check_passphrase`, `backup_originals_estimate`, `set_backup_options(include_originals)`, `create_backup`, `set_backup_schedule`, `emergency_kit`, `restore_backup(path, secret, merge, stop_at_gap)`, `decode_recovery_qr(image)`, `open_as_successor` (inside the handover window only), `open_successor_window(name)`, `list_successors`, `remove_successor(name)`, `unlock_backup_key(passphrase)`, `recreate_recovery_key(passphrase)`, `cancel_backup`|G-05, G-06, G-20|Chapter 1, 7.7 and 13|
|B-283|`home_summary`, `recover_after_crash`, `template_drafts`, `pending_timestamps`, `session_rename`, `session_delete`|G-07|Chapter 1, 7.8 and 7.9; Chapter 4, 11.5|
|B-284|`probe_photos`, `create_session`, `open_session`, `list_presets`, `session_grid`, `auto_place_all`, `place_pending` (the first auto-placement), `cancel_auto_place`, `relink_photo`, `relink_folder`, `remove_photo`, `photo_extensions`, `bulk_edit`, `adopt_template_version`, `get_scope_options`, `available_countries`, `set_scope`, `preview_enclosure`, `precheck`, `start_export`, `cancel_export`, `export_result`, `platform_residual(preset)`, `open_output_folder`, `configure_session` (the choices for a single-photo export), `default_template_id`, `save_custom_preset`|G-08 to G-11|Chapter 1, 7.2|
|B-285|`list_works`, `work_detail`, `check_work_id(text)` (the G-12 identification number field), `regenerate_enclosure`, `corrections_pending`, `original_issues` (G-12 Original marks), `find_originals(dir)` and `cancel_find_originals` (search for originals), `errata(id, dest)`, `correct_work`, `record_published`, `link_original`, `search_urls`, `inspect_image`, `match_image`, `verify_enclosure_folder`, `clues`, `export_clues`, `work_thumbnail` (thumbnail of a work), `session_of_work` (from a work to its session)|G-12, G-13, G-24|Chapter 1, 7.4|
|B-286|`normalize_url`, `match_image`, `import_capture`, `register_case`, `cancel_register`, `tsa_accounts`, `list_cases`, `case_detail`, `check_now`, `record_status(id, kind, fields)` (provider's response, removal, reposting), `export_bundle`, `withdraw_case`, `case_deadlines`, `export_ics`|G-14 to G-16|Chapter 1, 7.3; Chapter 6, 6.1|
|B-287|`guidance_options`, `guidance_draft`, `record_filing`, `references`, `operator_steps`|G-17|Chapter 7|
|B-288|`list_grants`, `create_grant`, `create_revoke`, `co_rights_draft`, `co_rights_countersign`, `import_grant`, `renewals_due`, `renew_grant(id, out_dir)`, `usable_grants(shoot, taken_at)` (the authorizations selectable in G-08), `send_document`, `contact_qr`, `contact_passphrase`, `add_contact`, `safety_number`, `confirm_contact`, `remove_contact`, `send_template`, `peers`|G-18|Chapter 2, 5|
|B-289|`identity_status`, `update_identity`, `rotate_root` (the remaking row reaches the other devices through device sync), `identity_history`, `add_past_root_from_image`|G-19|Chapter 2, 3.4 and 3.6|
|B-290|`get_settings`, `set_setting`, `open_log_dir`, `open_data_dir`, `link_device`, `devices`, `remove_device`, `portable_kit`, `import_update_file`, `import_reference_file`, `set_tsa_account` / `remove_tsa_account` (to the keystore; `settings.json` holds only the number and name), `wipe_device`, `exit_app` (exiting after showing what could not be deleted), `confirm_close` (the mark that the User chose to stop and close when closing during a long task; Chapter 1, 10.5), `consent`, `retention_notice`|G-20|Chapter 9, 2.3 and 5; Chapter 10, 10|
|B-291|`notices` (gathers reference information, corrections, updates, backups, deadlines, free space, VEX, key expiry), `mark_read`, `help(screen)`, `compose_feedback`, `open_mailto`, `crash_reports`, `send_crash_report`, `about` (including the publisher of its own code signature), `licenses`, `terms_full`, `vex_report` (VEX rows)|G-21 to G-23|Chapter 10, 6.3 and 9|
|B-292|`templates_*`, `open_edit`, `preview`, `display_changed` (whether the ICC of the window's display has changed since the last preview, Chapter 4, 9.4), `apply_edit`, `apply_edits` (align and distribute as one step), `undo`, `redo`, `history`, `goto`, `import_layer_image`, `import_font`, `missing_glyphs`, `set_sample_photo`, `save_template`, `save_from_session`, `grid_thumbnail` (grid thumbnails in G-09 and why a photo needs adjustment), `save_template_as`, `edit_document` (the open document), `fonts_list`, `pick_color` (pick a color from the photo)|G-25|Chapter 4, 9 and 13|
|B-293|`open_url`, `pick_files` / `pick_folder` / `pick_folder_from(start)`, `dropped` (paths of dropped files), `verify_os_password` (PAM in Chapter 2, 7.4), `decode_qr_image` (read a QR image)|All screens|Chapter 1, 6.2; Chapter 10, 8; Chapter 2, 7.4|
|B-294|Notifications: `progress`, `notice`, `save_state`, `update_ready`, `startup_prompt`, `dropped_files`, `close_blocked` (closing during a long task the User started; Chapter 1, 10.5), `peer_event` (`inbound_document`, `inbound_template`, `sync_request`; from core-sync's `Endpoint::accept`) (only the CPU dialog is an OS dialog before the screen)|All screens|Chapter 1, 6.2|
|B-295|Start-up value `webview_info { user_agent, accept_language, lang }`|—|Chapter 1, 6.2|
- Generation of commands and types (Chapter 1, 6.2; 17th draft 5.1): this block's command signatures and boundary types (Rust) are the source of truth. The binary `gen-bindings` (feature `bindings`) writes `ui/src/lib/bindings.ts`, `dev/generated/commands.json` (version 2: name, arguments, return, group, allowed states, screens) and `dev/generated/screens.json` (`SCREEN_STATES` in `guard.rs`, one to one with the table in ui.md). Freshness is checked by the test `bindings_up_to_date`, agreement with the tables by P-13's `tools/bridges.py --check`. The L1 tests (`tests/seq_01` to `seq_12.rs`) write every command's return to `dev/generated/fixtures/<command>.json` (17th draft 5.7; a command that fails by design is recorded as `{"error": {number, args}}`).
- One long process per kind (Chapter 1, 10.5): `start_export`, `register_case` and `auto_place_all` (with `place_pending`, which shares its mark) each check their running mark (`App.export_running`, `registering`, `auto_place_running`) and answer INP-022 while one is running. Registration and auto-placement can be cancelled (`cancel_register`, `cancel_auto_place`; the shell runs them on a background thread so the window is not blocked). Photos run in parallel with `std::thread::scope` (as many as `Exporting::parallelism`; 17th draft 2.2).

## Algorithms (behind traits)
- This block holds no algorithms. The CPU check (Chapter 11, 3.1) and the single instance (tauri-plugin-single-instance) are calls to components. Verification of the update signature calls core-store's `Minisign` (B-034); verification of the OS code signature is `CodeSignVerifier` (B-341).
- Two crates: `app-client` (library; holds every type on this page; testable without tauri) and `app-tauri` (binary; `dev/src/app-tauri`; plugin registration, the `#[tauri::command]` wrappers, the `EventSink` and `OsBridge` implementations; built on a machine that has webkit2gtk).

## Data design (records whose form this block holds)
|Record|Form|Fields|Origin|
|---|---|---|---|
|`state/running`|Empty file|Created at start, deleted on a clean exit|Chapter 8, 2.1; Chapter 1, 7.8|
|`state/update-pending`|Empty file|Placed at OS shutdown, deleted after swapping in at the next start|Chapter 9, 4.1|
|`consent.json` (`nrsd.consent/1`)|JSON|The version of the Terms consented to, date/time, language|Chapter 12, 4.3; Chapter 2, 2.1|
|`identity/draft.json` (`nrsd.identity_draft/1`; written by core-identity's `Draft`)|JSON|The first-run input in progress (Chapter 2, 2.1 “even if stopped midway”)|Chapter 2, 2.1; Chapter 8, 2.1|
|Read notices|`notices.read` in `settings.json` (device-independent; core-store's `Settings`)|Notice numbers and the date/time read|Chapter 10, 10|
|`kits/` (cache)|Folder|Copy of the distributables for the portable kit (one version)|Chapter 9, 5|
|Staged update|`device.update.staged` in `settings.json` (per device)|Version, location of the distributable, SHA-256, update signature, verified mark|Chapter 9, 4.1|
|Watch folder|`device.registration.watch_folder`, `imported_wacz` and `arrived` in `settings.json` (per device)|Where the extension's `.wacz` lands, the names already seen, and the arrived-record rows (G-21 notices; keyed by the SHA-256 of the original file)|Chapter 6, 2.2.2; Chapter 10, 8|
|`fonts/` (data location)|Folder|Copies of imported fonts (loaded after the bundled ones at every start)|Chapter 4, 6.4|
