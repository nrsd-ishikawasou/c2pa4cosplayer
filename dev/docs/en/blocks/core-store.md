# core-store (base)

## Sections taken
- [Chapter 1, 8.1 List of data](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#81-list-of-data), [8.3 Formats and versions](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#83-formats-and-versions), [8.4 Retention and deletion](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#84-retention-and-deletion), [9.1 Locations per OS](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#91-locations-per-os), [10.1 Data model](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#101-data-model), [10.2 Saving](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#102-storage), [10.8 Language and country](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#108-languages-and-countries), [10.9 Version compatibility](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#109-version-compatibility)
- [Chapter 8, 2.1 Arrangement](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#21-arrangement), [2.2 What does not leave the device](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#22-not-leaving-the-device), [4 Integrity](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#4-integrity), [6.1 Guide to device capacity](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#61-guide-to-device-capacity)
- [Chapter 9, 4.4 Migration of record formats](../../../../docs/en/design/09_Basic Design_Distribution and Updates.md#44-record-format-migration), [Chapter 10, 10 Settings](../../../../docs/en/design/10_Basic Design_Screens and Design.md#10-settings)
- Roles and external components: [Chapter 11, 7.1](../../../../docs/en/design/11_Basic Design_Development Base.md#71-how-the-rust-components-are-divided)

## Dependencies
- Below: [core-common](core-common.md) (replacement B-017, SHA-256 and hex B-003, clock B-006, error numbers).
- Dependency inversion: this block defines `RecordSigner`; core-identity implements it and passes it in (signing, own roots, device number). Record migration functions take the same form: the block that defines the body registers them with `Schema::register_migration`, and this block only calls them in version order (Chapter 9, 4.4; 2026-10-11). In the other direction, this block's `Schema` implements the record-validation hook `RecordCheck` (B-018) defined by core-common (2026-12-09).

## Class diagram
```mermaid
classDiagram
  class Paths {
    +data_dir() Path
    +cache_dir() Path
    +log_dir() Path
    +state_dir() Path  %% state/ under data
    +ensure_layout()  %% creates the folders of Chapter 8, 2.1
  }
  class AtomicFile {
    <<module>>
    +rename_final(temp, final) Result  %% STO-011 if it already exists. OS no-replace rename (Linux RENAME_NOREPLACE, macOS RENAME_EXCL, a hard link where neither works, Windows MoveFileExW without REPLACE_EXISTING and with WRITE_THROUGH; core-common B-017)
  }
  class Jcs {
    <<module>>
    +canonicalize(json) Bytes  %% RFC 8785. Component (serde_json_canonicalizer)
    +canonicalize_ref(json) Bytes  %% own minimal implementation. CI checks that both agree and the RFC test vectors
  }
  class Minisign {
    +PublicKey::parse(text) PublicKey  %% the same form as tauri's pubkey (base64 of the whole key file)
    +SignatureBox::parse(text) SignatureBox  %% Ed (raw) and ED (BLAKE2b-512 prehash)
    +verify(pk, sig, content) Result  %% key id, content and trusted comment (UPD-003)
    +sign(secret, key_id, content, trusted_comment) String  %% app-operator and tests
  }
  class Jws {
    +Header protected  %% alg: ES256, x5c (signing certificate and personal root), sigT (JAdES)
    +Bytes signature  %% detached. The body is the JCS output
    +x5c_der(jws) [Cert]  %% the certificate chain in the header
    +spki_der_of(cert) Bytes  %% the certificate's public key (the source of the notice code)
    +cert_signed_by(cert, issuer) bool  %% whether the signing certificate was issued by the personal root
  }
  class RecordSigner {
    <<trait>>
    +sign(bytes) Jws
    +own_roots() [Cert]
    +device_id() DeviceId
  }
  class ChainRead {
    +[Row] rows
    +Option~u64~ broken_after  %% the "chain broken" mark (seq of the first row whose prev does not match or that was quarantined; later rows are still readable)
    +bool newer  %% there is a row whose body has a newer version than this app (kept unchecked; nothing is appended to that stream)
  }
  class Chain {
    +with_clock(paths, signer, schema, clock: ClockSource) Chain
    +append(stream, body: Json) Row  %% refused after a failed migration (STO-013). Not written if the clock's number cannot be kept
    +read(stream) ChainRead  %% bodies of an older version are converted by the registered migrations when read and checked against the latest form (quarantined if they do not match)
    +head(stream) Hash
    +verify(stream) ChainReport  %% at startup from the heads (Chapter 8, 4; only from the verified row inside Startup). Only bad signatures or forms are quarantined; a prev mismatch is a mark
    +read_merged(streams: [stream]) MergedRead  %% several chains, including copies from other devices, in one sequence by clock and monotonic number; the ordered rows and whether any stream is marked broken (the status rows of a case; core-case)
    +all_streams() [stream]
    +inspect(stream) ChainReport  %% reports only, without quarantining (in the import's temporary place)
    +snapshot_stream(stream, into) [SnapFile]  %% B-035. Copies the pair under the stream's lock
    +own_tip(device) Option~OwnTip~  %% the row of that device with the largest monotonic number (clock.mono) (app-client passes it to Clock::raise_floor)
    +quarantine(stream, seq)
    +merge_rows(stream, rows: [Row]) MergeReport  %% rows of another device go to that device's stream. Rows that do not continue the head are not added
    +sign_embedded(json) Json
    +verify_embedded(json) EmbeddedSigner
  }
  class ClockSource {
    <<enum>>
    Shared(Arc~Clock~)  %% one clock per App (core-common B-006)
    Own(Clock)  %% tests and tools
  }
  class OwnTip {
    +u64 mono  %% the per-device monotonic number (a row's seq is the number within the stream and is a different thing)
    +Rfc3339 wall
  }
  class Row {
    +Hash prev
    +u64 seq
    +DeviceId device
    +ClockStamp clock  %% core-common B-006
    +Json body
    +Jws sig
    +stored_bytes() Bytes  %% the stored bytes (sent by sync)
  }
  class Head {
    +u64 seq
    +Hash last_bytes_sha256
    +Jws sig
  }
  class EmbeddedSigner {
    +Cert signer_root
    +NoticeCode notice_code
  }
  class MergeReport {
    +u32 added
    +[Conflict] conflicts
  }
  class MergePolicy {
    <<trait>>
    +resolve(local: Row, remote: Row) Resolution
  }
  class Schema {
    +read_record(path, name) Option~RecordRead~  %% the record read gateway (Overall Implementation Design 4.2). Older versions are raised to the latest in memory; unreadable records are moved aside to .bad with STO-002
    +write_record(path, schema_id, json) Result  %% the record write gateway. Latest version only, form validation, never over a newer version (STO-005), refused after a failed migration
    +RecordCheck  %% implementation of core-common B-018 (form check, latest version, whether writing is allowed)
    +version_of(json) Version
    +register_migration(name, from, to, f)  %% registered by the owner (Chapter 9, 4.4)
    +missing_migrations() [(name, from)]  %% older versions that do not reach the latest. app-client's test checks it is empty
    +migrate_all(paths, app_version) MigrationReport  %% Chapter 9, 4.4: restore interrupted copies, check registrations, check old forms (non-matching ones to .bad), free space, per-run copy, migrate, verify, completion marker and state/last-version. On failure only that run's copy is restored, and read-only afterwards
    +schema_json(schema_id) bytes
    +list() [SchemaId]
  }
  class RecordRead {
    +Json value
    +u32 from  %% the version when read
    +bool newer  %% newer than this app. Read only
  }
  class SettingEntry {
    +Value value
    +Rfc3339 updated_at
    +DeviceId device
  }
  class Settings {
    +get(key) Value
    +set(key, value)  %% saved with updated_at and device
    +all() Map  %% all saved items (backup, sync and the settings screen)
    +is_device_scoped(key) bool  %% the device. prefix
    +merge_remote(entries: [SettingEntry])  %% device-independent items take the newer one (Chapter 10, 10)
    +adopt_remote(entries: [SettingEntry])  %% device-independent items become the other side's (a new device or a replacing import of a backup)
    +KEYS [key]  %% all keys of the defaults table
    +default_for(key) Value  %% the fixed default of the table in Chapter 10, 10
  }
  class RunMarker {
    +start()
    +clean_exit()
    +last_exit_was_clean() bool
  }
  class SafeArchive {
    +zip_write(entries, limits) Path
    +zip_write_paths(files, limits) Path  %% streams from files without loading them into memory
    +zip_read(path, limits) [Entry]
    +zip_entries(reader: Read+Seek, limits, f)  %% the streaming port. Hands entries one by one to f (not held in memory)
  }
  class Snapshot {
    <<module>>
    +take(chain, into, want, append_only) Snapshot  %% B-035. The list of chain heads, then the chain pairs, then the rest. Hard links, copies when not possible. Append-only logs up to the last newline
    +[SnapFile] files  %% rel, path, size, mtime_ns, linked
  }
  class ZipLimits {
    +u32 max_entries
    +u64 max_total_bytes
  }
  class Retention {
    +sweep() [Removed]  %% at start: logs 90 days, crash reports 10 and 30 days, thumbnails over 1 GB, migration copies (30 days from the completion marker; copies without it are not deleted), leftover temporary files (~$*.tmp; sessions/ and output folders are out of scope)
    +sweep_assets(unreferenced: [Hash]) [Removed]  %% only at backup consolidation (Chapter 1, 8.4). core-backup collects the candidates from core-work
  }
  class WorkIndex {
    +open(chain) WorkIndex  %% on first use, reads the copy into memory and folds in the streams whose size changed from the chain
    +add(entry)  %% called by core-sign after appending work data; changes only memory
    +lookup(work_id) Location  %% the row is the chain row's seq
    +lookup_by_hash(sha256) [WorkId]
    +lookup_by_text_hash(sha256) [WorkId]  %% from the wording files used (listing corrected versions; Chapter 5, 2.4)
    +flush()  %% reads the added streams again from the chain and writes the copy (app-client, at the end of an export batch)
    +invalidate()  %% drops memory (app-client, after a restore and after receiving rows by sync)
    +verify() IndexReport  %% checked against the chains on a full verification (Overall Implementation Design 4.1); does not hold the lock while reading the chains
    +rebuild() u64
  }
  class SessionLock {
    +acquire(dir) Lock  %% released by the OS on drop (Chapter 1, 10.2; no is_stale)
  }
  class Space {
    <<module>>
    +free_space(path) u64
    +low(paths) Option~u64~  %% the free bytes if below the 1 GB of Chapter 8, 6.1 (app-client gives the notice)
  }
  class Startup {
    <<module>>
    +verify_all_on_startup(paths, chain, index) StartupReport  %% index is the caller's index (the backup check passes the temporary copy's). From the heads. Puts the date/time in state/last-verify, at most once a day. On a full run also WorkIndex::verify (Chapter 8, 4; 2026-10-11)
  }
  Chain --> Row
  Chain --> Head
  Chain --> ChainRead
  Chain --> ClockSource
  Chain --> OwnTip
  Chain ..> RecordSigner
  Chain ..> Jcs
  Chain ..> Jws
  Chain ..> MergePolicy
  Chain ..> Schema
  Schema --> RecordRead
  Settings --> SettingEntry
  Settings ..> Schema
  WorkIndex --> Chain
  Startup ..> Chain
  Startup ..> WorkIndex
  Retention ..> Paths
  SafeArchive ..> ZipLimits
  Snapshot ..> Chain
```

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-020|`Paths`|all writers, app-client|Chapter 1, 9.1; Chapter 8, 2.1|
|B-021|`AtomicFile::rename_final` (finalizing outputs; never overwrites an existing file; 2026-12-09). `atomic_write`, which replaces without validating a record, was taken off the bridge: records use the write gateway of B-024, files that are not records use core-common's B-017. The last callers (app-operator, sync) were moved and it was removed on 2026-12-10|sign|Chapter 1, 10.2|
|B-022|`Chain` (append, read, verify, head, quarantine, reconcile, signatures inside JSON, listing all streams `all_streams`, the device's last row `own_tip`, checking without quarantining `inspect`, copying a stream pair up to the last newline under the lock `copy_stream` (evidence package; 2026-12-11); the clock comes through `ClockSource`)|sign, case, identity, sync, backup, rights, app-client (`own_tip` to `Clock::raise_floor`)|Chapter 1, 8.3, 10.2 and 10.7; Chapter 8, 4; Chapter 2, DD-2-10|
|B-023|`RecordSigner` (definition; implemented by core-identity)|identity|Chapter 1, 8.3|
|B-024|`Schema` (the record read and write gateway `read_record` and `write_record`, registering and running migrations, the implementation of `RecordCheck`)|all readers and writers of records, app-client (registration and `migrate_all`)|Chapter 1, 8.3 and 10.9; Chapter 9, 4.4; Overall Implementation Design 4.2 and 4.3|
|B-025|`Settings` (including the keys and defaults of `defaults`. The other side's settings come in by `merge_remote` (synchronization, a backup of the same root) and `adopt_remote` (a new device, a replacing backup))|all readers|Chapter 10, 10; Chapter 1, 10.8|
|B-026|`RunMarker`|app-client|Chapter 8, 2.1|
|B-027|`SafeArchive` (the streaming port `zip_entries` is used by backup to read the ZIP inside the age stream)|work, backup, case, sync, ref, app-client|Chapter 1, 10.2|
|B-028|`Retention::sweep` (at start; the cleanup of leftover temporary files is also in it), `sweep_assets(unreferenced)` (at backup consolidation; core-backup passes the candidates from core-work's `assets_gc_candidates`)|app-client, backup|Chapter 1, 8.4; Chapter 8, 6.1|
|B-033|`Jcs`, `Jws` (the form of record signatures; the `signatures` of authorizations and the WACZ signature have the same form; certificate helpers `x5c_der`, `spki_der_of`, `cert_signed_by`; `root_fingerprint` and `same_root`, which compare personal roots by key; `transition` for verifying and following remaking declarations (`open`, `follow`, `transition_path`, limit 16); 2026-12-10)|identity, case, sign, rights, sync, backup, app-client|Chapter 1, 8.3; Chapter 2, 2.4 and 3.6|
|B-034|`Minisign` (the form of the update signature; verification in app-client, signing in app-operator)|app-client, app-operator|Chapter 9, 4.1 and 4.3; DD-9-4|
|B-035|`snapshot::take`, `Chain::snapshot_stream` (the snapshot that aligns a backup to one point in time; the caller makes and removes the snapshot's place)|backup|Chapter 8, 5.2|
|B-029|`WorkIndex` (`open_with(chain, fold)`: the meaning of work rows comes through the fold `WorkFold` (core-sign's `WorkSummaryFold`; 2026-12-11), `apply` applies appended rows, and `summaries` gives the summaries for the list; `open(chain)` is the default that takes nothing; app-client calls `flush` and `invalidate`)|case, sign, app-client (`lookup_by_text_hash` is used when listing corrected versions; it has no caller now, to be checked in the app-client and core-case audits)|Chapter 8, 2.1; Chapter 5, 2.4|
|B-030|`SessionLock`|work|Chapter 1, 10.2|
|B-031|`Space::free_space`, `Space::low` (the free-space threshold and its check of Chapter 8, 6.1 are here; app-client gives the notice)|backup, app-client|Chapter 8, 6.1|
|B-032|`Startup::verify_all_on_startup(paths, chain, index)` (returns `StartupReport { chains: ChainReport, index: Option<IndexReport> }`; the index check only on a full run)|app-client, backup (the backup check)|Chapter 8, 4|
- Whose root and notice code the ones returned by `verify_embedded` are taken to be is decided by the user (core-identity B-085 and B-089).

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`MergePolicy`|The reconciliation rules of Chapter 1, 8.3|Fixed|Chapter 1, 8.3|

## Data design (records whose form this block holds)
- Locations and writers are the table in Chapter 8, 2.1; the `schema` names and the location of the JSON Schemas are Chapter 1, 8.3. Records whose body another block defines are on that block's page.

|Record|Form|Fields|Origin|
|---|---|---|---|
|Chain rows (all `.jsonl`)|JSON Lines. One row = `Row`|`prev`, `seq`, `device`, `clock` (core-common's `ClockStamp`; the timestamp is in the body or in a `timestamped` row), body, `sig`|Chapter 1, 8.3 and 10.7|
|Head record `<stream>.sig`|JSON|`seq`, `sha256`, `sig` (`Head`)|Chapter 1, 8.3|
|Quarantine `<stream>/quarantine/`|The original row as is|—|Chapter 1, 8.3|
|Conflict `<stream>/conflict/`|A row with the same `device` and `seq` but different content, as received during reconciliation|—|Chapter 1, 8.3 “keep both and show the difference”|
|`settings.json` (`nrsd.settings/1`)|JSON|`category.item` of the table in Chapter 10, 10 → `{value, updated_at, device}`. Per-device items have the `device.` prefix|Chapter 10, 10|
|`works/index.json` (`nrsd.work_index/1`)|JSON|`by_work_id{identification number → file, line (seq)}`, `by_sha256{hash → [identification number]}`, `by_text_sha256{hash of the wording file → [identification number]}`, `streams{stream → size of the .jsonl when it was folded in}`, `summaries{stream → [seq and the summary for the list]}`, `summary_fold` (name and version of the fold)|Chapter 8, 2.1|
|`state/running`, `state/seq`, `state/last-verify.json` (`nrsd.last_verify/1`)|Mark, integer, JSON (the date/time of the full verification and the verified row per stream)|`seq` is written by core-common's `Clock::monotonic_seq` (app-client passes the location via `Clock::open(state_dir, ..)`; one clock per App)|Chapter 8, 2.1|
|`state/last-version`|String|The last app version that completed migration (the `<original version>` in the copy's name)|Chapter 9, 4.4|
|`migration-backup/<original version>/`|Copies of the original files of one migration run (at their relative paths from data) and the completion marker `done`|A copy without the marker is an interrupted migration (restored at the next start)|Chapter 9, 4.4|
|`<record name>.bad`|An unreadable record as it was (in the same folder; `.bad.2`… on collision)|—|Overall Implementation Design 4.2|
|Other files in `state/`|JSON, marks|Fields are on the owner's page (common, net, sign, app-client)|Chapter 8, 2.1|
- Initial values of the limits are in Chapter 1, 8.4 and Chapter 8, 6.1.
- Backups of work session versions (old ones beyond five; Chapter 1, 8.4; Chapter 4, 11.4) are a matter inside `sessions/`, so core-work's `Sessions` deletes them. This block's `sweep` does not touch `sessions/`.
