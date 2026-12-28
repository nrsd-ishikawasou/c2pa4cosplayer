# Overall Implementation Design (17th draft, 2026-10-10)

## Position of this document
- The specification is the set of design documents (Draft Project Proposal, Design Plan 2nd edition, Outline Design, Basic Design Chapters 1 to 13, Research Materials, Legal Research; the Japanese md is authoritative). This document does not copy the specification; it holds only the decisions needed to assemble the source as one system. The structure inside each block is in blocks/<block>.md, the flows per entry point are in sequences/, and decisions that belong to the specification are placed in the specification sections (section 13 of this document is their index).
- The 16th draft (2026-10-01) was only an index of artifacts, dependencies, links to pages, boundaries and the location of decisions; it did not hold what must be decided for the system as a whole (where it is heading, the runtime shape, states, relations between records, boundary types, verification levels, distributables, operations flows). Nineteen blocks were then closed with unit tests on top of it, and the result was a row of "done" marks with not a single path that runs end to end. The 17th draft corrects this. Each section starts with its decisions, with reasons and the specification sections.
- Facts confirmed on 2026-10-10 as the basis of this draft:
  - tauri 2.12.2 on Linux requires `webkit2gtk` through `tauri-runtime` and `gtk` through `muda` even with all default features disabled (`default-features = false`, `features = ["test"]`) (confirmed with `cargo tree -i javascriptcore-rs-sys` and `-i gtk` in a scratch crate). Tauri's `MockRuntime` tests also cannot be built on this machine (no webkit2gtk).
  - specta (2.0.0-rc.25) and specta-typescript (0.0.12) do not depend on tauri and can collect types and function signatures from `#[derive(Type)]` and `#[specta]` functions and emit TypeScript. The first argument `&App` of a command can be excluded from type collection with an implementation of `FunctionArg` (confirmed by building a spike; scratchpad/specta-spike). specta-typescript forbids u64, i64 and usize by default. How to map them (confirmed by the spike of 2026-10-11): specify a type that maps to TypeScript `number` on the field with `#[specta(type = …)]` (f64 is emitted as `number | null`, so core-common provides `Num64` with a hand-written `Type` implementation, `number` in TypeScript, JSON integers up to 2^53). `serde_json::Value` fields use `specta_typescript::Unknown` for `unknown`. The command return `Result<T, Event>` is emitted by specta as `{ok, err}`, so the generator extracts `T` as the return and `Event` as the failure form. tauri-specta (2.0.0-rc.25) is its Tauri wrapper. The unified `Format` of specta-serde (0.0.12) rejects types with `skip_serializing_if` fields, so generation uses `PhasesFormat`, and for split types (`X_Serialize`, `X_Deserialize`) the generator selects the Serialize phase for returns and the Deserialize phase for arguments with `select_phase_datatype` (confirmed on 2026-10-11 by a core-sign test).
  - Tauri's WebDriver tests run on Linux CI with `webkit2gtk-driver`, `xvfb-run` and `tauri-driver` (for Tauri 2, `cargo install tauri-driver --version '^2' --locked`; the latest on crates.io is 3.0.0-alpha.1) (Tauri's official guide "Continuous Integration").
  - (verified 2026-10-12) tauri-driver 2.0.6 can start the built AppImage with `APPIMAGE_EXTRACT_AND_RUN=1` (no FUSE), and the four flows of Chapter 10, 2.4 passed (WP-0 (c)). The extracted child process survives the session, so the test side kills it. GTK prefers `WAYLAND_DISPLAY` over `DISPLAY`, so Xvfb needs `GDK_BACKEND=x11`.
  - There is one loop. Requests are taken as revisions of the design documents, and the step state of the affected blocks is rolled back (CLAUDE.local.md 0.12).

## 1. Where the system is heading
### 1.1 Definition of completion
- Decision: "completion" of this system is the state in which the first official version (`year.month.1`; Chapter 9 6.4) has been published through S-14 (sequences/13_Operations.md) and `tools/known_red.txt` is empty (no reds by design). Before that comes the state in which the preview version (Chapter 9 5.1) can be handed to trial participants (Chapter 10 2.4), and the official version is released after the trial judgement (the rates in Chapter 10 2.4) passes (order of Chapter 9 5.1). The state in which the preview version can be handed over is when the following four hold at once (revised 2026-10-11; plan 5.2 C-1).
  1. Distributables: the three OS distributables (the forms of Chapter 9 2.1: NSIS, DMG, AppImage) build on CI. Code signing is added only when the credentials (Chapter 1 8.5) exist; without them the official and preview builds are still built and distributed (Chapter 9 DD-9-1; revised on 2026-12-26). CI's dist always builds the form without credentials, and the distributable test (T-L5-05) runs the check for the signing form that was built, in release, preview and CI's dist alike (P-10 decisions 79 and 109).
  2. Flows: the four flows the trial requires (Chapter 10 2.4: first-run input and posting the notice G-01 to G-04, image editing G-25, export G-08 to G-11, repost registration G-14 to G-16) run end to end with the real shell and screens and pass the L4 tests of section 6.
  3. Quality scenarios: of the eight scenarios of Chapter 1 14.2, the scenario of goal 2 (a first-time user finishes without explanation) is confirmed by the trial judgement of Chapter 10 2.4, and the other seven pass in the tests of section 6 (L1 to L5) (revised 2026-12-14; goal 2 cannot be an L1 to L5 test).
  4. Acceptance: Chapter 9 6.1 item 5 (fresh install, update from the previous version, record migration, start-up and export in fresh environments with the minimum OS) passes on real machines. The pass criteria are in the test document set (6.3).
- "All artifacts of Overall Implementation Design section 1 went through the ten steps" is not completion. A step's "done" is a unit confirmation; the four items of 1.1 are system confirmations.
- Requirements (the 150 R-numbers of the Outline Design) are satisfied in three ways: code and tests (L0 to L5 of section 6), documents (confirmed by Chapter 13 1 to 3), and NRSD actions and real machines (trial judgement, expert confirmation, code signing, screen readers). The correspondence between the 150 requirements and tests is held by the test document set (6.3) (Outline Design: "Chapter 13 and the test documents refer to this number").

### 1.2 Distance from the current state (facts as of 2026-12-17; the 2026-10-12 table was rewritten)
|Item|State|
|---|---|
|Unit tests|The CI test job runs every test of the workspace (the 10 reds by design are in `tools/known_red.txt`; all are things NRSD places). ui 469, extension 22, tools 260|
|End-to-end paths|L1: S-01 to S-12 run as paths in `app-client/tests/seq_01..12.rs`. L4: the seven specs of `ui/e2e/` (the four flows of Chapter 10 2.4, the hand-over from the extension, the screens no flow passes, the wipe flow) run in the CI e2e jobs (an Ubuntu 22.04 container and Windows) and in dist (the AppImage), with the outside network replaced by a local proxy ("Isolation of L4" in Test Design Document 04)|
|Shell (app-tauri)|Built in the CI shell job; the L2 tests (the gate for every command in the eight states, each wrapper passing the gate under its own name) pass|
|Types between screens and core|`ui/src/lib/bindings.ts` is generated by app-client's gen-bindings. `bindings_up_to_date` and `bridges.py --check` stop mismatches|
|Distributables|The CI dist job builds the distributables of the three OSes (NSIS, DMG, AppImage) in the signing form without credentials, and `RealArtifacts` in `tools/tests/test_dist.py` (T-L5-01, 02, 04, 05, 08) reads the real artifacts. The AppImage is started in an Ubuntu 22.04 container and on the 24.04 runner. The check of the forms signed with credentials (signer name and notarization) is done on the release distributables|
|CI|Eight workflows (ci, release, preview, pages, perf, scorecard, codeql, install-shots). The ci run of `5ad252e0` on feat/loop_1 on 2026-12-17 had all 26 jobs green. install-shots takes the macOS installation images of the README and runs on pushes that change its tool or the workflow. The others run on the default branch and with NRSD's credentials|
|Operations flows|Tests that pass S-13 to S-15 through the operator tool's commands (T-O-01 to 03; `t_o_0*_through_the_commands` in app-operator); runbooks 02 to 10 carry the step names and the test names (checked by tools/tests)|

### 1.3 Order of travel (the order that follows from the design)
- The order is not a plan but follows from dependencies; later items cannot be confirmed without earlier ones.
  1. Unify boundary types (5). Without this, screen tests and shell tests stand on hand-copied types.
  2. Run the sequences (L1 of 6). app-client does not depend on tauri, so the 12 sequences can be run on this machine through the real core. The system logic closes before the shell.
  3. Shell tests (L2) and end to end (L4). In the Linux CI container, or on this machine once the packages are installed.
  4. Distributables (7, L5). L4 is run against the built distributable.
  5. Acceptance (L6). Real machines.
- Holes exposed at each step are closed by rolling the owning block's step back from "done" (CLAUDE.local.md 0.12). If this document must be revised, that comes first.

## 2. Runtime shape
### 2.1 Processes
|Process|Role|Launch|Basis|
|---|---|---|---|
|Main (`c2pa4cosplayer`)|Shell (app-tauri) and core (app-client and core-*). One per machine per identifier|OS. A second launch passes its arguments to the first and exits|Chapter 1 9.3; S-01a|
|Handover window (the same executable with `--successor <name>`)|Runs the same shell and core as the main one under the identifier `jp.nrsd.c2pa4cosplayer.successor.<name>`. The data, cache and log locations, the single-instance lock and the OS key store's service are separated by that identifier, and it runs side by side with the owner's app. It has no self-update and no deep links|The owner's app, G-06 (`open_successor_window`)|Chapter 8 5.3; Chapter 1 13|
|Crash report child (the same executable with `--crash-handler`)|Writes minidumps. Also writes when the main process requests one on a fault|Started first by the main process|Chapter 1 10.3|
|WebView (OS component)|Screens. Display and input only|The shell creates the window|Chapter 1 6.1; DD-1-8|
|Operator tool (`nrsd-operator`, app-operator-tauri)|M-01 and M-02. A separate executable not distributed to users|Operator|Chapter 1 19|
- Decision: the core runs inside one process; no separate worker processes are started. Per-photo parallelism in image processing is done with the threads of 2.2. Reason: keep one writer per record (Chapter 1 10.2). The handover window has a separate data location, so there is still one writer per location.

### 2.2 Threads and queues
- Decision: one async runtime, Tauri's (tokio). On it, processing is split into the four kinds below, each with its own concurrency.
|Processing|Where it runs|Concurrency|Progress and cancel|Basis|
|---|---|---|---|---|
|Commands (requests from screens)|Shell command invocation. Short ones return in place|As requested by the screen|—|Chapter 1 6.2|
|Long processes started by the user (export, registration, backup create and restore, auto-placement, portable kit)|`spawn_blocking` threads, one per kind of process|One per kind (never two exports at once); different kinds run side by side|`Progress` (B-012) through the `progress` notification; cancel checks `Cancel` at boundaries (one photo, one item)|Chapter 1 10.5|
|Per-photo parallelism (inside export)|Split with `std::thread::scope` inside the long process thread (as of 2026-10-10 the implementation processes photos sequentially on one thread; unimplemented; plan WP-3)|`Exporting::parallelism` (B-149; from pixel size and free memory)|Cancel at a photo boundary|Chapter 4 14.4|
|Background automatic processing|core-net `Scheduler` (B-044). One queue|1 (never concurrent with each other; never interferes with user-started processing)|Notifications only|Chapter 1 7, 4.2|
|Direct connections (iroh)|iroh's tokio tasks. `Endpoint::accept` waits for the whole run|Per connection|Received items are taken by the shell with `take_inbound` (every 5 seconds)|Chapter 8 5.4; S-09|
|Watch folder (`.wacz`)|The shell's 5-second loop|1|—|Chapter 6 2.2.2|
- The order of the background queue is the background order of Chapter 1 7 (the order of `JobKind`). Owners re-`schedule` on every start-up; the queue lives only in memory (data design of core-net.md).
- One `Onnx` runtime is shared by all processing; the watermark model and the auto-placement model are never held at the same time (core-mark B-102). At most two inferences at once.

### 2.3 Memory budget
|Object|Limit|Owner|Basis|
|---|---|---|---|
|Decoding one image|`Header::memory_estimate` (pixels × bytes per pixel). Input limits 100 megapixels and 200 MB|core-image|Chapter 3 2|
|Images read at once|`parallelism` (free memory ÷ estimate per image, capped by cores)|core-work|Chapter 4 14.4|
|ONNX|One model (TrustMark about 65 MB or u2netp about 4.6 MB) plus two inferences. Released after 5 minutes|core-mark|Chapter 3 5; Chapter 4 14.4|
|Repost pages and responses|Streamed to disk and cut at the limit (never whole in memory)|core-net|Chapter 1 4.2|
|Backups and ZIP|Sequential (never whole in memory)|core-backup, core-store|Chapter 8 5.2; Chapter 1 10.2|
|Thumbnail cache|1 GB (oldest removed beyond that)|core-store `Retention`|Chapter 8 6.1|

### 2.4 One consistent form of failure
- Decision: in every block a failure is either an `Event` (normal case; a ledger row) or a `Fault` (anomaly detection) (Chapter 1 10.3). Core to shell is `Result<T, Event>`, shell to screens is the wire form (5.3), and screens map the number to the wording `err.<number>.what/.safe/.next` (Chapter 10 DD-10-8). A `Fault` is logged, stops the processing, leaves no partial write, and asks the child process for a minidump. Screens show a `Fault` number in the same form as a normal case (always including whether originals and records are safe).
- Test decision: every row of the ledger `dev/errors.yaml` names a failing test (Chapter 1 10.3). L1 of section 6 confirms each row by "actually triggering it and seeing it fall into the defined handling" (Chapter 13 5.1 "every event of the error list").

### 2.5 Injection for tests
- Decision: everything that touches the outside of the device or the OS is injected through `AppConfig` (app-client.md). Existing injections: `EventSink`, `OsBridge`, `KeystoreKind { Os | File | Memory }`, `online`, `with_models`, `sources`, `bundled_reference`, `trusted_root`, `update_pubkey`, `lookup` and `directory` (in-memory pkarr), `sync_in_memory`, `self_update`.
- Injections to add (for L1 of section 6; app-client rolled back to step 1):
  - Clock (changed on 2026-10-11): no clock is added to `AppConfig`. Because each crate's `now()` read the wall clock directly (core-backup, core-case, core-identity, core-sign, core-work, core-sync, core-net, core-ref, app-client), the clock is unified into core-common's `Clock`, and each crate's `now()` reads core-common's `clock::now()` (the wall clock plus an advance for tests, `clock::advance_for_test`; the advance is under feature `test-support` and cannot be called from the production shell; 2026-12-09). Record timestamps, the 24-hour checks and deadline notices follow that advance (T-L1-07). Each L1 test is a separate binary (a cargo integration test), so the advance does not leak into other tests. For the chain's `ClockSource`, `App::build` opens one `Clock` and passes it to the identity store and the chain (as of 2026-10-10 two were opened; the code became one on 2026-12-09, as `ClockSource::Shared(Arc<Clock>)`. There is no process-global). Calendar days (deadlines, reminders, dates in names) use core-common's `clock::local_date` and `local_today` (the local time of the device; Chapter 1, 10.7; 2026-12-10).
  - Replacement of `tsa: Vec<Url>` (the TSA URLs of the reference information pointing to the local HTTP server of the tests; reuse core-sign's fake TSA).
  - The network is replaced by a local HTTP server inside the tests and its URL is passed in `sources` (the same as the core-case and core-ref tests). L1 never touches the real network, the public DHT or relays (Chapter 13 5.1 "from three OSes and mainland China" is L6).
  - `OsAuth` is always true with `KeystoreKind::Memory` (core-identity's decision).
  - `Onnx` uses the bundled models through `with_models` (real u2netp and TrustMark inference runs at L1, as in the core-work and core-sign tests).

## 3. State machines
- Decision: the system's states are limited to the machines in the table below. Each machine's authoritative type belongs to its owning block and can be reconstructed from its storage on every start-up (no state exists only in memory, except the queue of 2.2). Only the "advanced by" entry advances the transitions. Screens hold no state; they mirror it through `get_startup_state` and notifications.
|Machine|States|Advanced by|Storage (source of reconstruction)|Basis|
|---|---|---|---|---|
|Application (`AppState`)|Before first run, verify only, no consent, normal, over 20 years, below minimum version, migration failed, successor (8)|app-client `Startup::run` (the start-up sequence). Moves through `record_consent`, `create_identity`, `verify_only`, `open_as_successor`|`consent.json`, `identity/`, `identity/epoch.json`, minimum version of reference information, migration result, successor mark|Chapter 1 7; S-01a|
|Command gate (`Guard`)|Command group (B-280 to B-293) × 8 states → allow or refuse (INP-019)|app-client `Commands::guarded`|The "how screens are housed" table of ui.md is authoritative. app-client's `Guard` table is 1:1 with it (test `guard_table_follows_screen_states`). The generated `commands.json` of 5.2 carries group and allowed states, and ui's `Router::can_open` reads it|Chapter 10 3.2; Chapter 1 7|
|Keystore (`KeystoreStatus`)|OS, file (unset, locked or unlocked), memory|core-identity `Keystore`|OS keystore, `keystore/key.age` (the device's public key in `keystore/device.pub`)|Chapter 2 7.1, 7.5|
|Identity expiry (`ExpiryStatus`)|Ok, Warn19, Stop20. Rotation (20 years, loss, suspected leak) moves to a new personal root|core-identity `IdentityStore`|`identity/epoch.json`, certificates, `identity/history/`, `past_roots/`|Chapter 2 3.4, 3.6; S-11b|
|Consent (`ConsentState`)|None, consented (version), declined. Re-consent when the terms version changes|core-ref `Consent`|`consent.json`, reference information `terms.json`|Chapter 12 3.1, 4.3|
|Reference information (`Outcome`, `Verdict`)|Latest, local as is (within expiry / expired mark / stale-check mark), rejected, not consented|core-ref `Fetcher`|`reference/<version>/`, `reference/latest.json`, `tuf/`, `state/fetch-state.json`|Chapter 8 3.4; S-07c|
|Session (`Session.stage`)|Photos, apply, rights, export, exported|core-work `Sessions` (app-client `save`s along the screen transitions)|`sessions/<id>/work.json`|Chapter 4 11, 15.2|
|Photo (`PhotoStatus`)|Auto, edited, needs fix, reposition, unreadable|core-work `Editor` (from `Layouter` issues)|`sessions/<id>/photos/<n>.json`|Chapter 4 12.2|
|Export queue (`ExportQueue`)|Queued, running (stages 1 to 14 per photo), done, failed, cancelled|core-sign `Exporter`|`state/export-queue.json` (including the list of temporary names), the session's `exports`|Chapter 3 9; S-03d, e|
|Work timestamp (`TsaState`)|Pending, attached|core-sign `Timestamps::attach_pending_timestamps`|`timestamp` rows in the `works/` chain|Chapter 3 4; S-07a|
|Registration stage (`case_progress`)|Marks for intake, capture, match, record, timestamp|core-case `Registrar` (interruptions resume with `resume_pending`)|`state/case-<id>.json`|Chapter 6 2.1; Chapter 1 7.8|
|Case status (`StatusKind`)|registered → (filed → response) / removed / reposted / checked / timestamped / withdrawn. Append only|core-case `Status` (app-client calls `append_status` from G-16 and G-17; core-guidance writes no records)|`cases/<id>/status/<device>.jsonl`|Chapter 6 6.1, 7|
|Grant document (`Document`)|Valid, out of term, revoked, renewal proposed (30 days before)|core-identity `Grants`|`approvals/`|Chapter 2 5; S-11c|
|Backup chain|Full → differential × n → consolidation (the next one is full when the recovery key changes). A notice with the reason (no location, none reachable, the last failure) 7 days after backups were last up to date. An import leaves its phase in a marker (extracted → current records moved aside → applied → keys put in), and after an interruption it is rolled back or finished according to the phase|core-backup `Scheduler`, `Writer`, `Reader`|`state/backup/<dest>/state.json`, `state/backup-progress.json`, settings `backup.*` and `device.backup.*`|Chapter 8 5.3 and 5.5; S-08|
|Update (`Updater`)|Checked → downloading → verified (staged) → time of replacement (on close, now, next start)|app-client `Updater`|Settings `device.update.staged`, `state/update-pending`|Chapter 9 4.1; S-07c; S-01d|
|Contact (`PeerState`) and devices|Contact: pending → confirmed. Device: linked → removed|core-sync `Contacts`, `Link`|`peers.json`|Chapter 8 5.4; Chapter 2 5.5; S-09|
|Background queue (`JobKind`)|The background order of Chapter 1 7. Memory only|core-net `Scheduler`|Re-queued from the owners' records on every start-up|Chapter 1 7, 4.2|
- Screen transitions (Chapter 10 3.2) are not a state machine but screen rules over the mirror of the machines above. ui's `Router` holds them; app-client is not involved.

## 4. Relations between records and invariants
- The list of records and their locations are Chapter 1 8.3 and Chapter 8 2.1 (not copied here). This section decides only the references between records and who handles them when broken.
### 4.1 References
|Holding record (owner)|Field|Target|When the target is missing or differs|Who checks and when|
|---|---|---|---|---|
|Session (core-work)|`template` (copy), `template_id`, `template_version`|Template|Works from the copy. If the original is newer, "a newer version exists"|core-work `Sessions::open`|
|Session|`grant`|Grant document (core-identity)|Export does not start if revoked or if all photos are outside the term or scope (only the photos that do not match are left out)|app-client `precheck` (`Grants::is_revoked`, `fits` per photo)|
|Session|`coholder`|Counterparty of the co-rights document (core-identity)|No co-rights holder if missing|app-client `create_session`|
|Session|`dest`|Destination (a place on the device)|Chosen in G-11 if missing. A session received by sync or by importing a backup keeps this device's value|app-client `open_session` (adds it to the scope), core-work `merge_remote`|
|Session|`reference` (`RefPin`: version and SHA-256 of text files)|`reference/<version>/texts/` and the copy inside the session|Use the copy (pinned)|core-work `pin_reference`, core-rights `EnclosureBuilder`|
|Session photo|`exports[].work_id`|Work data (core-sign)|An identification number not in the chain cannot be looked up in the index → re-export|core-sign `mark_exported` is called only after `Chain::append` (guaranteed by order; S-03d)|
|Work data (core-sign)|`original.path`, `sha256`|The user's photo file|Missing or different → relink on G-12|core-sign `Works::verify_originals` (S-07d)|
|Work data|`rights.ref_version`, `text_file_hashes`|Reference information version (pinned copy)|If hit by a correction mark (`corrections`), errata|app-client `corrections_pending` (S-11c)|
|Work data|`rights.enclosure_hashes`|Enclosed Documents in the output folder|Matching, mismatching, missing, extra|Only when the user asks: `verify_enclosure_folder` (S-04b)|
|Work data|`tsa.responses[].tsa_id` and the response's certificate|Root certificates (`roots`) in the reference information `tsa.json`|Cannot verify if the root disappears from the reference information|Decision (revision in 15): rows of `tsa.json` are never deleted but kept with a `retired` mark, and the `timestamp` rows of work data and status carry the SHA-256 of the root certificate. Verification is core-sign `verify_tsr`, `verify_record`|
|Work index `works/index.json` (core-store)|All fields|The work-data chain|Rebuilt if it disagrees with the chain|Decision (revision in 15): core-store `Startup::verify_all_on_startup` checks that index rows exist in the chain and, if not, replaces them with what it read from the chain. Decision (2026-12-10): the app keeps the index in memory, `add` changes only memory, and app-client writes the copy with `WorkIndex::flush` at the end of an export batch. On opening, streams whose size changed are folded in from the chain, and after a restore or after receiving rows by sync, app-client calls `WorkIndex::invalidate`|
|Case record (core-case)|`work_refs[].work_id`|Work data|Never missing because work data is never deleted. Looked up in the index at registration|core-case `Registrar::register`|
|Case record|`rights_ref`|The Permitted Scope of the work data (`scope_id`, version, reference version)|Same|core-case|
|Case record|`evidence[].sha256`|Files in `cases/<id>/evidence/`|Missing → notice CAS-005, restore from backup|core-case `Cases::verify_evidence_files` (S-01b)|
|Status row|`filing.filing_copy` (SHA-256)|`filings/<UUID>.txt`|Missing → notice|Same|
|Grant and co-rights documents (core-identity)|Notice codes and certificates of `issuer`, `counterparty`, `co_party`|Own identity, a confirmed contact (core-sync `peers.json`), or a party received by file|The document is valid without the contact (only the checks of Chapter 2 5.4)|core-identity `Grants::import`|
|Past root (core-identity)|`cert`, `period`|`root` rows in `identity/history/`|`unverifiable` mark if they disagree|core-identity `PastRoots`|
|Device list `peers.json` (core-sync)|Device IDs|`<device>.jsonl` of each stream|Chains of removed devices remain readable|core-store `Chain::read_merged`|
|Chain heads `chain-heads.json` (core-sign)|`heads[]`|Heads of all streams|A new leaf at the next bundling when a head advances|core-sign `timestamp_chain_head` (S-07b)|
|Backup manifest (core-backup)|`parent_sha256`, `seq`, `chain_id`|The previous backup|Stops at a gap and asks (BAK-010)|core-backup `Reader::plan_chain` (before `restore`)|
|Settings (core-store)|`notices.read`|Notice numbers in the reference information `notices.json`|Unknown numbers ignored|app-client `Notices`|
|Consent (core-ref)|`version`|Reference information `terms.json`|Re-consent if the version changed|core-ref `terms_changed_since` (S-01a)|
|Staged update (app-client)|Location and SHA-256 in `device.update.staged`|File in `kits/`|Missing or different → discard and re-check|app-client `Updater::pending` (the swap is done by the shell)|
### 4.2 Uniqueness of writers
- Decision: one writing process per family of records (Chapter 1 10.2).
|Record|Writing process (one)|How others ask|
|---|---|---|
|Work-data chain|core-sign `Exporter` (`Works::correct`, `record_*` are inside core-sign too)|app-client passes commands to core-sign|
|Case records and status|core-case `Registrar`, `Status`|app-client calls `append_status` (core-guidance only reads the triggers of deadlines from the status rows)|
|Identity and grant documents|core-identity|core-sync calls `Grants::import` (documents received over the wire)|
|Sessions and templates|core-work `Sessions`, `Templates`|core-sync and core-backup call `Merge::merge_remote`|
|Settings|core-store `Settings`|Everyone `set`s; merging is `merge_remote`|
|`peers.json`|core-sync|—|
|`state/*`|Each owner (core-common, core-net, core-sign, core-case, core-backup, app-client; per the table in Chapter 8 2.1)|—|
- Records (those with a form in the list of Chapter 1, 8.3) go only through core-store's record read and write gateway (`Schema::read_record` and `write_record` of B-024). What the gateway takes care of: validating the form, raising an older version to the latest in memory, never overwriting a newer version, moving an unreadable record aside to `<name>.bad`, refusing writes after a failed migration, and writing with core-common's replacement (B-017; Chapter 1, 10.2 steps 1 to 4). Blocks below core-store (the clock's `state/clock.json` in core-common, `state/fetch-state.json` in core-net) do not depend on core-store, so they go through core-common's gateway for lower-layer records (B-018's `read_lower` and `write_lower`: unreadable ones are moved aside to `.bad`, and nothing is written over a newer version, over an older version before migration, or while `writable` is false; the `RecordCheck` it checks with is implemented by core-store and passed by app-client), and writing is B-017. Files that are not records (thumbnails, outputs, PDFs, downloads in progress) use B-017 only (2026-12-09).
- That no two processes write the same file at once is guaranteed by writer uniqueness and the concurrency of 2.2. Where the same replacement can still race (sync and automatic processing writing the same settings), the temporary name of B-017 being distinct per writer (Chapter 1 10.2 item 1; 2026-10-10) keeps either side from failing.
### 4.3 Owners of versions and migration
- The `schema` version of a record is raised by its owning block. Migration is core-store `Schema::migrate_all` calling the owners' migration functions in version order (rewriting only unsigned JSON; chain rows are corrected when read; Chapter 9 4.4). The migration functions live in the owners' crates, and core-store only receives registrations (the fifth dependency inversion; 9).
- Decision (2026-12-09; how the procedure of Chapter 9, 4.4 is divided between blocks): app-client calls `migrate_all` in the startup order of Chapter 1, 7, and places no processing that writes records before it (settings, consent, identity and the clock are only opened and read; `ensure_defaults`, which places the default templates, comes after migration). Before the call it calls each owner's `register_migrations(&Schema)`, registers the migration functions of core-common and core-net, passes the app version, and turns a failure into the "migration failed" `AppState`. core-store holds the per-run copy and its completion marker, the restoring of an interrupted migration, `state/last-version`, and read-only mode after a failure (`write_record` and `Chain::append` refuse).

## 5. Boundary types
### 5.1 Unification
- Decision: the types on the boundary between screens and core are authoritative only as Rust types, and TypeScript is generated. The hand-copied `ui/src/lib/types.ts` and `api.ts` are abolished.
- Method: specta (the core that does not depend on Tauri). `#[specta::specta]` on the command bodies in app-client (the functions of `commands::*`), `#[derive(specta::Type)]` on the types that cross the boundary (core types derive under feature `specta`, off by default). The generation tool is app-client's binary `gen-bindings` (under feature `bindings`), which writes the following with `specta_typescript`.
  - `ui/src/lib/bindings.ts`: types, one function per command (argument names in Tauri's camelCase rule; `invoke` goes through the injection point in `runtime.ts`, today's `setInvoke`), the notification types (`AppEvent`) and the list of names.
  - `dev/generated/commands.json`: command names, argument names and types, return types, command group (B-28x), allowed states (the gate of 3), screens. P-13's `tools/bridges.py` is changed to read this file (the check against the bridge tables remains).
- Freshness check: the app-client test `bindings_up_to_date` regenerates and compares with the files in Git; a difference is red (the same form as `refbuild check`). Runs in CI `test`.
- The Operator Tool's screens (`ui/operator/`) follow the same decision: from the functions and types of app-operator's `commands`, the binary `gen-operator-bindings` (feature `bindings`) writes `ui/operator/src/lib/bindings.ts`, and the test `operator_bindings_up_to_date` checks freshness. How the two generators render is kept in one place, core-common's `specta::gen` (feature `bindgen`) (2026-12-10; app-operator stage-1 design decisions 14 and 25).
- This satisfies Chapter 1 6.2 "generate the screen and core types from the boundary list". The "boundary list" is two things: the bridge tables of the block pages (for people) and `commands.json` (for machines); the latter is generated from the Rust types, not from the former, and their agreement is checked by tests.
### 5.2 Shell wrappers (app-tauri)
- Decision: the wrappers in the shell's `commands.rs` stay hand-written (tauri-specta is not adopted; reason: the shell cannot be built on this machine, so the correctness of generated wrappers could not be confirmed here. The hand-written wrappers are thin one-function-per-command wrappers, and their agreement with `commands.json` (names, argument names, return type names) is checked by `tools/tests/test_bridges.py`). Whether to move the shell to tauri-specta generation is decided after L2 runs on CI.
### 5.3 Wire form of failures
- Decision: a failure returned from the shell to the screens is `{ number: "SIG-012", args: [...] }` (the `Event` number and its substitution values). Today's "number string only" is changed (without `args`, substitutions such as `{n}` in `err.<number>.what` cannot be filled). A `Fault` has the same form with number `<category>-000` or a registered number. The screen's `AppError` carries this form.
### 5.4 Notifications
- `Event` (B-294 of app-client.md) keeps its serde form tagged by `kind`. specta emits it as a TypeScript discriminated union.
### 5.5 Binary values
- No binary values go over the wire (changed on 2026-10-11). The transparent block images and the full-size crop of `PreviewFrame` are written by the core to cache files (PNG, `previews/`) just like the reduced images, and `preview` returns their paths (the screen reads them via `asset://`, the same as the list virtualization in ui.md). Every command is thus generated by specta and there is no hand-written exception. As of 2026-10-10 the implementation returned only the frames and no images, a hole that left the screen unable to draw the blocks.
### 5.6 Permissions
- The Tauri capabilities and permissions list `dev/permissions.yaml` (P-13) agrees with the set of commands in `commands.json` (`test_bridges.py`). Minimal per screen and per command (Chapter 1 6.2).
### 5.7 Stand-in responses for screen tests
- Decision: the values returned by the stand-in core in screen tests (vitest) are not hand-written; the L1 sequence tests write the actual command returns to `dev/generated/fixtures/<command>.json` and the screen tests read them (volatile fields such as numbers, times and hashes are replaced by fixed values when written; fixtures are samples of shape, and the meaning of values is checked by L1 and L4). A test checks that every command has a fixture (red if not). The axe test's `DEFAULTS` (hand-written on 2026-10-10) is replaced by this.

## 6. Verification levels
### 6.1 Levels
|Level|What is confirmed|Where it runs|Tools|Location|State today|
|---|---|---|---|---|---|
|L0 unit|Inside blocks (1:1 with specification sections)|This machine, CI|cargo test, vitest, unittest|`tests.rs` of each crate, `ui/tests`, `extension`, `tools/tests`|Green in the CI fmt, lint and test jobs (2026-12-14)|
|L1 sequence|Each entry point of S-01 to S-12 as one path through the real core. Confirms the final records (chains, files) and outputs (an exported image verified with G-13's `inspect_image` shows the notice code; Enclosed Documents; evidence package; backup restore). Chapter 1 14.2 goals 1, 3 and 4 and Chapter 13 5.1 "every event of the error list" live here (14.2 goal 5 is L5, goal 2 is the trial judgement)|This machine, CI|app-client `tests/seq_01` to `12.rs`. Network and TSA are a local HTTP server, the keystore is in memory, the clock is fixed (2.5)|`dev/src/app-client/tests/`|Green in the CI test job (2026-12-14)|
|L2 shell commands|The shell wrappers receive commands and call the core, refuse at the gate (3), and return failures in the form of 5.3. Notifications arrive|Linux CI container (`libwebkit2gtk-4.1-dev`). This machine after the packages are installed|Tests querying the command gate for every command × 8 states and tests of the wire form (core); a test reading the source to see that every shell wrapper passes its own name through the gate (the shell is an executable-only crate and its wrappers cannot be called from tests); `tauri::test::mock_builder` (window and updater component)|app-client `src/tests.rs` and `tests/wire.rs`, `tools/tests/test_bridges.py`, `dev/src/app-tauri/tests/`|Green in the CI test and shell jobs (locations corrected, 2026-12-17)|
|L3 screens|Screens work with generated types. Transition table, wording, accessibility (axe)|This machine, CI|vitest, fixtures of 5.7|`ui/tests`|Green in the CI test job (304 vitest tests; values from the fixtures of 5.7; 2026-12-14)|
|L4 end to end|The four flows of Chapter 10 2.4 with the real shell and screens of the built distributable (AppImage). Confirmed through the screens, the files in the application's data location, and G-13's verification display|Linux CI (`xvfb-run`, `webkit2gtk-driver`, `tauri-driver`). This machine after the packages are installed|WebdriverIO (Tauri's official example)|`ui/e2e/`|Flows 1 to 7 green in the CI e2e jobs (linux, windows) and with the AppImage in dist (linux) (`3104026`). The intermittent red of flow 1 in dist (linux) (G-01's start button sits on the bottom edge of the window and the click does not arrive) is fixed by bringing the element into the window and waiting for it to settle before each click (ui decisions 171 and 172; since it was intermittent, whether it stays green is watched run by run; 2026-12-14)|
|L5 distributables|The three OS distributables build (an OS without credentials adds the overlay in the table of 7.2 via `--config`). Size (300 MB or less; Chapter 9 2.1), presence of resources (table of 7.1), the AppImage starts in fresh Ubuntu 22.04 and 24.04 environments (Chapter 13 5.2), pixel differences of the same session exported on three OSes (Chapter 1 14.2 goal 5)|CI dist job (three OSes). Linux also on this machine|`cargo tauri build`, `tools/collect_dist.sh`, `tools/check_dist_size.sh`, `tools/tests/test_dist.py`, L4 against the distributable|`.github/workflows/ci.yml` dist, release|Green for all three OSs in the CI dist job (`3104026`; for macOS, up to mounting the DMG and the tests on the real artifacts; P-9 decisions 25 to 29). The macOS runtime is in Contents/Frameworks (core-mark decision 22), and its content value that re-signing does not change (Chapter 11, DD-11-14) is checked in pixels (macos) on a copy re-signed ad hoc with Apple's codesign, and T-L5-01 checks it on the distributable's dylib (core-mark decision 26; 2026-12-27). The DMG notarization (P-10 decision 71) is checked in the release after the credentials arrive (2026-12-14)|
|L6 acceptance|Chapter 9 6.1 item 5 (fresh minimum-OS environment: install, update from the previous version, record migration, start-up and export), Chapter 13 5.2 to 5.5|Real and virtual machines|Procedure table (6.3)|Procedures placed in `tools/runbooks/02` (release)|None (on real machines; recorded in the table of step 7 of runbook 02)|
- Definition of green: across L0 to L5, zero reds other than those by design (`tools/known_red.txt`). What counts as red and how the logs are read are in the “Red by design” row of Chapter 11, 8.1 (revised on 2026-12-13 to also count a test that does not build, a test binary that dies without a test line, and a cargo error as red).
### 6.2 Form of L1
- One test function per sequence. Build `App` with the test `AppConfig` (2.5), start from `Startup::run`, and call `commands::*` in the order the screens would (not through the shell). Branches (events with rows in the "handling of failures" sections) are separate tests in the same file. S-07 drives `BackgroundJobs` by hand (no waiting). S-09 uses two `App`s in the same process (the same form as the core-sync tests). Deep link and drop of S-01c call `OsBridgeOps` directly.
- At the end of each test a common tear-down confirms that chain verification (`Startup::verify_all_on_startup`) passes, that no in-progress marks remain in `state/`, and that no temporary-name files remain.
- Fixtures (5.7) are written from the returns of each command in L1.
### 6.3 L6 and the pass criteria of each level
- Decision: the test items, pass criteria, environments and the correspondence with requirements (R-numbers) of each level are defined by the test document set that the specification delegates to (Chapter 1 14.2 "the confirmation method is defined in the test documents", Chapter 9 6.1 item 5 "the test contents are defined in the test documents", Chapter 13 5 "the confirmation method and pass criteria are defined in the test documents", Outline Design "tests are handled in a separate document set"). This document holds only the levels (6.1) and locations and does not write the criteria. The test document set is docs/<lang>/test/01 to 05 (drafted on 2026-10-11; plan WP-T).
- Of the "items to confirm early in implementation" of Chapter 13 5.1, those already confirmed in unit tests (step 10 of each block) have those tests as evidence. The test document set decides which level receives the rest.

## 7. Distributables
### 7.1 Contents
|Item|Location (inside the distributable)|Runtime resolution|Expected size|Source|
|---|---|---|---|---|
|Executable (shell and core; the screens' `ui/dist` is embedded in the executable)|Inside the OS format|—|Tens of MB|CI `cargo tauri build`|
|Bundled fonts (screen text and visible signatures)|`resources/assets/fonts/`|`resource_dir()/assets/fonts` (app-tauri's `AppConfig.assets_dir`)|About 71 MB|`assets/fonts` (REUSE.toml)|
|Models (TrustMark Q encoder and decoder, u2netp)|`resources/assets/models/`|Same|About 70 MB|`assets/models`|
|ONNX runtime shared library|`resources/assets/runtime/<target triple>/` (on macOS, `Contents/Frameworks/`; Chapter 9, 3.1)|`Onnx::verify_runtime` checks the SHA-256 (the macOS distributable is checked by the content value without the signature area, DD-11-14 in Chapter 11)|About 21 MB (Linux)|`tools/fetch_onnxruntime.sh` (not in Git)|
|Password list|`resources/assets/passwords/`|core-backup|A few MB|`assets/passwords`|
|Initial reference information package and TUF root|`resources/assets/reference/`, `resources/assets/tuf/root.json`|`AppConfig.bundled_reference`, `trusted_root`|Under 1 MB|The operator tool (P-8; NRSD's key) writes them into the public page sources (`site/tuf/1.root.json`, `site/reference/`), and `tools/bundle_assets.py` copies them before the build (official, preview and Flatpak builds; 2026-12-14). The CI tests (L4, L5) are built with the output of `nrsd-operator dev-bundle` (fixed-seed keys; app-operator) (2026-10-12)|
|Licence list|`resources/assets/licenses.txt`|G-23|A few MB|`tools/build_licenses.py` (cargo-about from the dependencies of the shell `app-tauri`, npm; Chapter 11, DD-11-9)|
|Message text (text the core writes and the text of OS verification dialogs)|`resources/i18n/`|`resource_dir()/i18n` (app-tauri's `AppConfig.messages_dir`, then core-common's `text::init`; 2026-12-10)|Under 1 MB|`i18n/`|
|Icons|OS format|—|Small|`assets/` (placeholder artwork; NRSD)|
|(Linux only) Shared components such as WebKitGTK, GTK and GLib and the AppImage runtime|Inside the AppImage|—|70 MB or more (to be measured)|tauri-bundler (linuxdeploy). The LGPL source bundle is placed in the release|
- Budget: 300 MB or less per OS (Chapter 9 2.1). The sum of the estimates above is about 240 MB on Linux. Measured at the first build (Chapter 13 5.2); if exceeded, return to the provisions of Chapter 9 2.1 (Lite fonts, model variant).
- The screen wording `i18n/` is included in `ui/dist` (read by the screens). The wording read by the core is the same files read from `resources` by core-common `Text` (Chapter 10 5).
### 7.2 Build variants
|Version|Configuration|Difference|
|---|---|---|
|Official|`tauri.conf.json` plus `tauri.<os>.conf.json`|Version `year.month.serial`; update manifests at `update/latest.json` on the public page and mirror|
|Preview|plus `tauri.preview.conf.json` (version only)|Version `year.month.serial-preview.serial`; update manifest at `update/preview/latest.json` (the app picks it from the version mark); distributables in the draft prerelease of `preview.yml` (Chapter 9 5.1). Identifier, record formats and signing are the same|
|Flatpak|Manifest in `dev/flatpak/`|Built by Flathub's CI. `self_update` is false (`FLATPAK_ID`)|
|Signing forms without credentials (official and preview builds on an OS without credentials; the CI `dist` job always)|`tauri.windows-unsigned.conf.json` (Windows unsigned), `tauri.macos-adhoc.conf.json` (macOS ad-hoc signature); when a self-signed certificate is placed, `tauri.macos-selfsigned.conf.json` and the identity environment variable|Builds, runs and is distributed as is (Chapter 9 DD-9-1, 3.1). The "signing form" step decides the form from which secret groups exist, and T-L5-05 runs the check for that form|
### 7.3 Tests against distributables
- L5 is against the built artefacts: presence and SHA-256 of every item in the contents table (`test_dist.py` extended to read the real distributable), size, AppImage start-up (L4 run on that AppImage), macOS `minos`, the signing form (T-L5-05).

## 8. Operations flows
- Decision: the operations flows are placed in sequences/13_Operations.md as S-13 (publishing reference information), S-14 (release) and S-15 (faulty version and key incidents) (they did not exist before). This section holds only owners and key locations.
|Flow|Trigger|Tools|Keys|End|Basis|
|---|---|---|---|---|---|
|S-13 reference information|The operator edits `reference/src/`|`nrsd-operator build` (core-ref `Writer`), signed commits, pull request, CI `refbuild check`, Pages, `tuf-online`, `mirror_sync.sh`|Delegation `reference` is on the hardware tokens (primary and spare). `snapshot` and `timestamp` are CI `tuf-online`|The application's `Fetcher::refresh` (S-07c)|Chapter 1 19; Chapter 8 3.3 to 3.6; Chapter 9 4.3|
|S-14 release|A `v*` tag|CI (three OS builds, code signing when credentials exist, SBOM, attestation, draft release) → operator PC (`verify-hashes`, `.app.tar.gz`, update signature, `release.json`) → USB → publishing PC (`verify_usb`, release publication, `update/latest.json`, `tuf/`) → `tuf-online` → mirror → README|The update signing key and the `release` key are on the offline PC. Code-signing credentials are in the CI environment `release`|The application's `Updater` (S-07c)|Chapter 9 6.1; Chapter 11 8.2, 8.3|
|S-15 faulty version and key incidents|Noticing|The four stages of Chapter 9 6.5, the five stages of Chapter 1 18.3. `nrsd-operator tuf-*`, notices on the public page, reference information `notices.json`|Root rotation uses the two root keys (threshold 1)|The application's TUF verification refuses old versions|Chapter 9 6.5; Chapter 1 18.3|

## 9. Blocks and dependencies
- The list of crates and their roles is Chapter 11 7.1. This table is authoritative for dependency edges.
|Block|Layer|Lower blocks depended on|
|---|---|---|
|core-common|foundation|—|
|core-store|foundation|`core-common`|
|core-net|foundation|`core-common`|
|core-hash|business|`core-common`|
|core-image|business|`core-common`|
|core-identity|business|`core-common`, `core-store`|
|core-mark|business|`core-common`, `core-image`|
|core-render|business|`core-common`, `core-image`|
|core-ref|business|`core-common`, `core-store`, `core-net`|
|core-rights|business|`core-common`, `core-store`, `core-ref`|
|core-work|business|`core-common`, `core-store`, `core-image`, `core-render`, `core-mark`, `core-rights`, `core-ref`|
|core-sign|business|`core-common`, `core-store`, `core-net`, `core-hash`, `core-image`, `core-identity`, `core-mark`, `core-render`, `core-rights`, `core-work`|
|core-case|business|`core-common`, `core-store`, `core-net`, `core-hash`, `core-image`, `core-mark`, `core-render`, `core-sign`, `core-rights`, `core-identity`, `core-ref`|
|core-guidance|business|`core-common`, `core-ref`, `core-case`, `core-sign`|
|core-backup|business|`core-common`, `core-store`, `core-identity`, `core-render`, `core-work`, `core-sign`|
|core-sync|business|`core-common`, `core-store`, `core-net`, `core-identity`, `core-ref`, `core-work`|
|app-client|shell|`core-common`, `core-store`, `core-net`, `core-image`, `core-identity`, `core-mark`, `core-render`, `core-sign`, `core-rights`, `core-work`, `core-case`, `core-guidance`, `core-ref`, `core-backup`, `core-sync`|
|app-operator|shell|`core-common`, `core-store`, `core-net`, `core-ref`, `core-guidance`|
|ui|screens|`app-client`|
- Dependency inversions (the lower block defines, the upper implements; not counted as edges): `RecordSigner` (defined by core-store, implemented by core-identity; the device ID is also passed here), `BundleSource` (defined by core-ref, implemented by core-sync), `BundleSigner` (defined by core-ref, implemented by app-operator), screen events (emitted by app-client, subscribed by ui), record migration functions (core-store receives registrations, each owner implements; how they are registered is in Chapter 9, 4.4; 4.3; added 2026-10-10), the record-validation hook `RecordCheck` (defined by core-common, implemented by core-store, passed by app-client; validation, latest version, and whether writing is allowed; 4.2; added 2026-12-09).
- Only app-client and app-operator depend on tauri. The shells are app-tauri (outside the workspace; built on a machine with webkit2gtk) and app-operator-tauri. The idea of moving the shell's command wrappers into a separate crate inside the workspace to run MockRuntime tests on this machine was rejected because tauri requires webkit2gtk and gtk on Linux (the facts at the start of this document).
- Correspondence with the 12 blocks of Design Plan 4.2 "System blocks":
|Design Plan 4.2|Implementing block|
|---|---|
|Signing information|core-identity|
|Settings|core-store (settings), core-work (templates)|
|Updates|app-client (replacement), core-ref (manifest verification)|
|Image editing|core-work, core-render, ui (G-25)|
|Batch application|core-work, core-image (thumbnails), core-mark (running the auto-placement model)|
|Rights document creation|core-rights, ui (G-10)|
|Signing|core-sign, core-mark, core-hash, core-image|
|Delivery output|core-sign (the flow of Chapter 3 8.1), core-rights (Enclosed Documents)|
|SNS output|core-sign, core-image (resize, colour), core-render (visible signature)|
|Registration and evidence preservation|core-case, core-net|
|Status check|core-case|
|Legal action guidance|core-guidance, core-ref (reference information)|
|(Added by the design documents, not in the plan)|core-common (Chapter 1 10 cross-cutting), core-store's record storage and integrity (Chapter 1 8.3, Chapter 8 4), core-net (Chapter 1 4.2), core-backup (Chapter 8 5), core-sync (Chapter 8 5.4, Chapter 2 5.5), app-operator (Chapter 1 19)|
### 9.1 Algorithm blocks (replacement points)
- Algorithms (choosable methods, those switched by measurement, those with thresholds) are placed behind traits inside the owning block, with the choice in one place per block. The list is the "algorithms" table of each block page (user instruction 2026-10-01).
### 9.2 Ownership
- Each section is owned by exactly one block. The list of owned sections is the "received sections" at the top of each page. When another block needs a matter of that section it goes through the owner's bridge. If the same matter is written in two places, it is moved into a common lower block (user instruction 2026-10-01).
- Ownership settled to one by this draft: checks of relations between records (the "who checks" column of 4.1), record migration (4.3), boundary types (5.1: app-client is authoritative), stand-in responses for tests (5.7: L1 is authoritative).

## 10. Implementation artifacts
|No.|Artifact|Location (Chapter 11 7)|
|---|---|---|
|P-1|16 core crates (core-* of 9)|`dev/src/`|
|P-2|The user application shell (Tauri; app-client and app-tauri)|`dev/src/app-client/`, `dev/src/app-tauri/`|
|P-3|Screens (Svelte; ui)|`ui/`|
|P-4|Wording files (Japanese, Chinese, English; ICU MessageFormat)|`i18n/`|
|P-5|Operator tool (app-operator and app-operator-tauri; M-01, M-02)|`dev/src/app-operator/`, `dev/src/app-operator-tauri/`|
|P-6|Public page (static; the "verify notice code" page, `/rights/`, `update/`, `reference/`, terms)|`site/` (`tools/refbuild`)|
|P-7|Reference information (sources and package: contact points, model texts, laws, texts, examples, deadlines, notices, minimum version, terms)|`reference/`|
|P-8|Bundled assets (fonts, models, default templates, guide character and procedure images, application icons, password list, initial package, licence documents)|`assets/`|
|P-9|Distributables (NSIS, DMG and `.app.tar.gz`, AppImage, Flatpak; signing, SBOM, attestation, LGPL sources)|Releases, mirror|
|P-10|Repository skeleton and CI|Top level, `.github/`|
|P-11|README (three languages), LICENSE, NOTICE, SECURITY.md, `LICENSES/`, `REUSE.toml`|Top level|
|P-12|Operator tools and procedures (copying to the mirror, releases, key incidents, publishing reference information)|`tools/` and `tools/runbooks/`|
|P-13|Developer-side documents (`commands.json`, permissions list, fixtures (generated; 5), JSON Schemas and test vectors, error list)|`dev/`|
|P-14|Browser extension "Keep evidence"|`extension/`|
- The preview version is a difference in build configuration of P-2 and P-9 (7.2), not a separate artifact.
- The tests of L1, L2, L4 and L5 (6) are not artifacts; they belong to steps 9 and 10 of P-2 (L1, L2), P-3 (L4) and P-10 (L5, CI stages).

## 11. Block designs (pages) and sequences
- Sequences (every route of who calls what per entry point; S-01 to S-12 are the user application, S-13 to S-15 are operations) start from the table in [sequences/00_How to Read.md](sequences/00_How%20to%20Read.md). Gaps found while tracing are at the end of each file together with where they were fixed.
- Each sequence corresponds 1:1 to L1 of section 6 (S-01 to S-12) or to the operator tool tests (S-13 to S-15; `tools/tests` and the app-operator tests). A sequence without a corresponding test means there is no test, and it does not close.
|Block|Page|Audit (received sections checked against the page in full)|
|---|---|---|
|core-common|[blocks/core-common.md](blocks/core-common.md)|Done 2026-10-01|
|core-store|[blocks/core-store.md](blocks/core-store.md)|Done 2026-10-01|
|core-net|[blocks/core-net.md](blocks/core-net.md)|Done 2026-10-01|
|core-hash|[blocks/core-hash.md](blocks/core-hash.md)|Done 2026-10-01|
|core-image|[blocks/core-image.md](blocks/core-image.md)|Done 2026-10-01|
|core-identity|[blocks/core-identity.md](blocks/core-identity.md)|Done 2026-10-01|
|core-mark|[blocks/core-mark.md](blocks/core-mark.md)|Done 2026-10-01|
|core-render|[blocks/core-render.md](blocks/core-render.md)|Done 2026-10-01|
|core-ref|[blocks/core-ref.md](blocks/core-ref.md)|Done 2026-10-01|
|core-rights|[blocks/core-rights.md](blocks/core-rights.md)|Done 2026-10-01|
|core-work|[blocks/core-work.md](blocks/core-work.md)|Done 2026-10-01|
|core-sign|[blocks/core-sign.md](blocks/core-sign.md)|Done 2026-10-01|
|core-case|[blocks/core-case.md](blocks/core-case.md)|Done 2026-10-01|
|core-guidance|[blocks/core-guidance.md](blocks/core-guidance.md)|Done 2026-10-01|
|core-backup|[blocks/core-backup.md](blocks/core-backup.md)|Done 2026-10-01|
|core-sync|[blocks/core-sync.md](blocks/core-sync.md)|Done 2026-10-01|
|app-client|[blocks/app-client.md](blocks/app-client.md)|Done 2026-10-01. The 17th draft adds S-01 to S-12 and sections 2 to 6 of this document to its received specification (rolled back to step 1)|
|app-operator|[blocks/app-operator.md](blocks/app-operator.md)|Done 2026-10-01. The 17th draft adds S-13 to S-15|
|ui|[blocks/ui.md](blocks/ui.md)|Done 2026-10-01. The 17th draft changes `Api` to the generated artifact (5.1)|
- Sections not subject to implementation (not owned): each chapter's "list of design decisions", "correspondence with requirements", "breaks declared in this chapter", "corrections to other chapters"; Chapter 1 2 to 5, 11, 14 to 18.2, 20 to 22; Chapter 8 6.3; Chapter 10 2.4; Chapter 11 2, 12; Chapter 12 2, 7; Chapter 13 (design verification; measurements and confirmations are received by the tests of 6).
- Sections owned by non-block artifacts:
|Artifact|Owned sections|
|---|---|
|Public page (P-6)|Chapter 8 3.3 "Public page (decision of O-05)"|
|Reference information (P-7)|Chapter 5 3.3 "Outline of the country-specific part", 3.7 "Draft text of the common part", 4 "Management of texts", 6.3 "Draft of the short text (three languages)"; Chapter 7 2.1 "Initial list of venues (initial content of reference information)", 3.2.1 "Liability for mistaken or false claims", 3.2.2 "Counter-notice procedure", 3.3.1 to 3.3.3 (model texts), 4 "References to national laws"; Chapter 12 4.1 "List of clauses", 4.2 "Draft wording of key clauses", 5.1 "List of clauses", 5.2 "List of transmissions outside the device"|
|Bundled assets (P-8)|Chapter 4 6.1 "Bundled fonts", 6.3 "Emoji", 8.4 "Default templates"; Chapter 11 4.3 "Assets", 4.4 "Importing TrustMark"|
|Distributables (P-9)|Chapter 1 9.2 "Installation"; Chapter 9 2.1 "Distributables per OS", 5.1 "Preview version (for user trials)"; section 7 of this document|
|Repository skeleton and CI (P-10)|Chapter 9 3.1 "Code signing", 6.2 "Bundled licence notices", 6.4 "Versioning"; Chapter 11 3 "Development environment and versions", 3.1 "Minimum supported OS", 4.1 "Rust components", 4.2 "Screen components", 5.1 "Permitted licences", 5.2 "Sources and prohibitions", 5.3 "Vulnerabilities", 6 "SBOM and provenance", 8.1 "On every change", 8.2 "At release", 8.3 "Handling of secrets", 10 "Versioning and branch operation"; L5 of 6.1 of this document and the definition of green|
|README etc. (P-11)|Chapter 8 3.2 "Distinguishing modified versions"; Chapter 9 2.2 "Uninstall and device records", 3.2 "How to distinguish", 5 "Acquisition routes"; Chapter 11 9 "NRSD's licence (decision of O-09)"|
|Operator tools and procedures (P-12)|Chapter 1 12 "External dependencies", 18.1 "NRSD's involvement and organisation", 18.3 "NRSD key incidents"; Chapter 7 2.2 "Following changes"; Chapter 8 3.5 "Protecting the GitHub account and repository", 3.6 "Operating the Hong Kong mirror", 6.2 "Mainland China", 7 "Dependence on GitHub"; Chapter 9 6.1 "Procedure", 6.3 "Export control of software containing cryptography", 6.5 "When a faulty version is released"; Chapter 11 5.4 "Updates"; Chapter 12 4.3 "Change procedure", 8 "Review of legal research"; section 8 of this document and S-13 to S-15|
|Browser extension (P-14)|Chapter 6 2.2.2 "Guidance on taking screenshots"|
|Developer-side documents (P-13)|The boundary list of Chapter 1 6.2 (the generated artifacts of 5), the JSON Schemas and test vectors of 8.3, the ledger of 10.3|

## 12. Bridges and boundaries with the outside
- Bridges (types and operations passing between blocks) are in the "bridges" table of the page of the receiving (lower) block. The content of a bridged type is defined by the table in the section named under "basis", and the Rust type mirrors it. The bridges with screens (B-280 to B-295) take their machine form from the generated artifacts of 5.
- When a request arrives, the places to fix are three: the specification md, this document and the block pages, and the source.
|No.|Caller|Counterpart|What passes|
|---|---|---|---|
|B-320|P-14 browser extension|core-case (form of B-182)|File `.wacz` (URL, time, screenshots, HTML, images, hashes, extension and browser versions)|
|B-321|P-7 reference information|core-ref (form of B-229)|Package `nrsd.reference/1` (`index.json`, each file (zstd), `latest.json`, TUF `root.json`, `targets.json` (delegation `reference`), `snapshot.json`, `timestamp.json`. No `index.json.sig`)|
|B-322|P-6 public page|core-identity (B-089), core-rights (B-125), P-13|The same computation and the same test vectors (notice code, Deed), the JSON Schemas of records|
|B-323|ui, core-common|P-4|The form of wording files (ICU MessageFormat JSON, three languages) and key naming. Round trip with XLIFF 2.1 is P-10|
|B-324|ui, app-tauri, P-6, tools|P-13 developer-side documents (generated)|`ui/src/lib/bindings.ts`, `dev/generated/commands.json`, `dev/permissions.yaml`, `dev/generated/fixtures/`, JSON Schemas, test vectors, error list (5)|
|B-330|core-ref (via core-net)|(outside) public repository, mirror|HTTPS GET: reference information package, update manifest|
|B-331|app-client (core-net; the replacement is Tauri's updater)|(outside) public repository, mirror|HTTPS GET: distributables (after core-ref's verification)|
|B-332|core-sign (via core-net)|(outside) TSA|RFC 3161 request and response|
|B-333|core-case (via core-net `Http` and `Dns`)|(outside) RDAP, DNS|Queries|
|B-334|core-case (via core-net)|(outside) repost pages|HTTP GET (only URLs the user registered)|
|B-335|core-sync (iroh)|(outside) other devices, confirmed contacts, relays|Direct connections called by public key (end-to-end encrypted)|
|B-336|app-client (opener)|(outside) mail client, default browser, calendar|`mailto:`, URLs, `.ics`|
|B-337|core-identity (keyring)|(outside) OS keystore, OS user verification|Store and retrieve, verification requests|
|B-338|core-case (trash)|(outside) OS trash|Move|
|B-339|app-client (notification)|(outside) OS notifications|Notifications|
|B-340|app-client (deep link, folder watch)|(outside) OS URL scheme, download folder|Receiving the `.wacz` made by the browser extension (passed to B-182)|
|B-341|app-client|(outside) OS code-signature verification (Windows WinVerifyTrust, macOS codesign; none on Linux)|Checking the code signature of an update distributable applied by hand from a file (only when the app itself is signed; portable kit; the update signature is checked by the Tauri component), `self_signature_info()` (publisher and version of its own executable; G-23)|

## 13. Location of decisions (decisions are written in specification sections; this table is an index)
|Matter|Decision|
|---|---|
|Definition of completion, runtime shape, state machines, relations between records, boundary types, verification levels, distributables, operations flows|Sections 1 to 8 of this document (17th draft)|
|Wording|Written in Chapter 1 10.3 and Chapter 10 5|
|Writers of records|Written in Chapter 1 10.2. The per-family table is 4.2 of this document|
|Values passed from screens to the core at start-up|Written in Chapter 1 6.2|
|Start-up order and states|Written in Chapter 1 7|
|ONNX runtime|blocks/core-mark.md (owner)|
|XMP and EXIF|blocks/core-image.md (owner)|
|Posting-site detection table|Written in Chapter 8 3.4|
|Form of each reference information file|Chapter 8 3.4, blocks/core-ref.md (owner)|
|Short notation of `{license}`|Written in Chapter 5 2.1|
|Collision of identification numbers|Written in Chapter 3 7.1|
|Locations|Operator tools in `tools/`, developer-side documents in `dev/` (separate from docs/ shown to others)|
|Boundaries that settle ownership to one|"Dependencies" of each page under blocks/. 9.2 of this document|
|Substitution values|blocks/core-work.md (owner)|
|Integration of backups and devices|blocks/core-work.md, core-backup.md (owners)|
|Errata of Enclosed Documents|blocks/core-rights.md (owner)|
|Passing of settings values|blocks/core-image.md, core-rights.md (owners)|
|Watermark model version|blocks/core-mark.md (owner)|
|Propagation of personal root rotation|Written in Chapter 2 7.2|
|Checking past roots|blocks/core-store.md (owner)|
|Component versions|Names, versions and licences confirmed on crates.io and npm on 2026-09-30. Functions confirmed at step 3 of each block|
|Identification number in names (A-2)|Written in Chapter 3 7.1|
|Means of linking devices (A-6)|Written in Chapter 8 5.4|
|Deep link and OS integration (A-7)|Written in Chapter 10 8|
|Distributables in the portable kit (A-9)|Written in Chapter 9 5|
|Backup of originals (A-10)|Written in Chapter 8 5.5|
|Automatic processing and keys (A-11, A-23)|Written in Chapter 2 7.4|
|Set of posting sites (A-15)|Written in Chapter 8 3.4|
|Initial backup destination (A-16)|Written in Chapter 8 5.5|
|Sample number in previews (A-17)|Written in Chapter 4 3.1|
|Destination of errata (A-18)|Written in Chapter 5 2.4|
|Users without consent and the minimum version (A-19)|Written in Chapter 9 4.2|
|Checking past roots (A-24)|Written in Chapter 2 3.6|
|Notice accounts in templates (A-26)|Written in Chapter 4 3.1|
|Permanent URLs (A-27, A-76)|Written in Chapter 8 3.1|
|Withdrawn evidence (A-31)|Written in Chapter 8 5.4|
|Safety number (A-36)|Written in Chapter 2 5.5 (from the personal root's public key and the notice code; device keys excluded)|
|Removing a device (A-38)|Written in Chapter 9 2.3|
|Start-up order (A-39)|Written in Chapter 1 7|
|Verify-only use (A-40)|Written in Chapter 10 G-13|
|Updates at OS shutdown (A-41)|Written in Chapter 9 4.1|
|Certificate change during export (A-42)|Written in Chapter 2 7.6|
|Former notice accounts (A-43)|Written in Chapter 2 4.1|
|Documents after rotation (A-44)|Written in Chapter 2 3.6|
|Co-rights when the counterparty does not use this system (A-46)|Written in Chapter 2 5.2|
|Export queue (A-47)|Written in Chapter 3 9|
|Temporary names and sync folders (A-48)|Written in Chapter 1 10.2|
|Serial numbers on re-export and folder collisions (A-49)|Written in Chapter 3 10.1|
|Linking RAW originals (A-50)|Written in Chapter 2 4.2|
|Importing a template with the same `id` (A-51)|Written in Chapter 4 8.3|
|`recolor: auto` of image layers (A-52)|Written in Chapter 4 5|
|Distinguishing errata (A-53)|Written in Chapter 5 3.4|
|Matches to several works (A-56)|Written in Chapter 6 4.1|
|Chain verification after withdrawal (A-57)|Written in Chapter 6 7|
|Signing the extension's WACZ (A-58)|Written in Chapter 6 2.2.1|
|Extension version and when the application is not running (A-59)|Written in Chapter 6 2.2.2|
|Copies of sent claims (A-61)|Written in Chapter 6 6.1|
|TUF for the Flatpak version (A-64)|Written in Chapter 9 4.3|
|Form of differential backups (A-65)|Written in `manifest.json` of Chapter 8 5.1|
|Recovery key (A-66)|Written in Chapter 8 5.1|
|Primary device (A-69)|Written in Chapter 8 5.4 (there is no "primary device")|
|Form of reference information sources (A-70)|Written in Chapter 1 19|
|Key collisions (A-72)|Written in Chapter 4 9.3|
|List of record formats (A-73)|Written in Chapter 1 8.3|
|Assigning error numbers (A-75)|Written in Chapter 1 10.3|
|Carrying out from the offline PC (A-79)|Written in Chapter 1 19|
|Cleaning temporary files (A-87)|Written in Chapter 3 9|
|Reachability by passphrase (A-96)|Written under "connecting by passphrase" in Chapter 8 5.4 (published to the pkarr DHT with a key derived by Argon2id, confirmed with SPAKE2)|
|Receiving items from contacts (A-99)|Written in Chapter 2 5.5|
|Watermarking 16-bit images (A-103)|Written in Chapter 3 5|
|Converting u2netp (A-107)|Written in Chapter 11 6|
|Limit on appended history (A-108)|Written in Chapter 4 11.3|
|Rights-holder fields of Enclosed Documents (A-109)|Written in Chapter 5 3.6 (`assigner` is the single signer; the primary and co-rights holders are `nrsd:grantor` and `nrsd:coRightsHolder`)|
|Application identifier (A-120)|Written in Chapter 1 9.1|
|Extension releases (A-121)|Written in Chapter 9 6.1|
|Temporary location of update distributables (A-122)|Written in Chapter 9 4.1|

## 14. What NRSD provides (prerequisites for implementation)
- The GitHub organization and its protection (Chapter 8 3.5, Chapter 11 8.3). Code-signing credentials (optional; the table for no credentials in Chapter 9 3.1). The update signing key (Chapter 9 DD-9-4). The reference information signing keys (two hardware tokens; Chapter 8 3.4). The Hong Kong mirror (Chapter 8 3.6). The mailbox for reports (Chapter 10 9, Chapter 12 5). Expert confirmation of texts (Chapter 12 DD-12-10). Trial participants (Chapter 10 2.4). Virtual machines with the minimum OS (Chapter 9 6.1 item 5; L6).
- Development machine: to run the shell and L2, L4 and L5 on this machine, the Linux prerequisites of Tauri 2 are needed (`libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`, `libxdo-dev`, `webkit2gtk-driver`; on Ubuntu 26.04, `webkitgtk-webdriver`). While absent, the Linux CI container substitutes.

## 15. Revisions this draft asks of the specification (decisions here are provisional until revised)
|Specification section|Revision|Reason|
|---|---|---|
|Chapter 1 6.2|The form of "generate the screen and core types from the boundary list": Rust types are authoritative and specta generates. The boundary list is the bridge tables (people) and `commands.json` (machines)|5.1 of this document|
|Chapter 1 7, Chapter 8 4|Add "checking the work index against the chain (rebuild if they disagree)" to start-up verification|4.1 of this document|
|Chapter 3 4, Chapter 8 3.4|Rows of `tsa.json` are kept with a `retired` mark instead of being deleted. The `timestamp` rows of work data and status carry the SHA-256 of the root certificate|4.1 of this document (timestamp verification does not break when reference information changes)|
|Chapter 9 4.4|Migration functions live in the owners' crates and core-store receives registrations|4.3 of this document|
|Chapter 10 DD-10-8, Chapter 1 10.3|The failure form from shell to screens is number and substitution values (`{number, args}`)|5.3 of this document|
|Chapter 11 4.1|Add specta and specta-typescript (development tools; under a feature; not in distributables) and tauri-driver and WebdriverIO (CI tools)|Sections 5 and 6 of this document|
|Chapter 11 7.1|app-tauri tests (MockRuntime) run in the Linux CI container (`libwebkit2gtk-4.1-dev` added to the test job)|The facts at the start of this document|
|Chapter 11 8.1|Add test levels L1 to L5 to the table and extend `known_red` to vitest and WebdriverIO|Section 6 of this document|
|Chapter 9 6.1 item 5, Chapter 13 5|The skeleton of the test document set is 6.3 of this document. Each row of Chapter 13 5 is assigned to L1 to L6|6.3 of this document|
|Chapter 1 19, Chapter 9 6.1|The operations flows are diagrammed as S-13 to S-15 (no new decisions)|Section 8 of this document|
|Chapter 1 7|The start-up order "CPU check → single instance": because the single-instance plugin can only be registered inside `tauri::Builder`, both are the first stage of start-up (before the screens), and the CPU dialog uses the dialog plugin|Plan F-22, F-23|

## 16. Confirmation
- Judgements are made by reading the text (CLAUDE.local.md 2 "do not rely on tool output"). The generated artifacts (5) are produced by machine from the Rust types, but their agreement with the hand-written wrappers and bridge tables is checked by tests (`bindings_up_to_date`, `test_bridges.py`).
- Each decision in this draft is "established" when the corresponding verification level (6) turns green. Until then it is provisional.
