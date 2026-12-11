# core-backup (business; creating and restoring backups, locations, automatic backups, emergency kit)

## Sections taken
- [Chapter 2, 7.3 Multiple devices](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#73-multiple-devices)
- Chapter 8: [5.1 Format](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#51-format), [5.2 How to create](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#52-how-it-is-made), [5.3 How to restore (import)](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#53-how-it-is-restored-import), [5.5 Backup locations and automatic backups](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#55-backup-locations-and-automatic-backups), [5.6 Guidance on where to keep backups](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#56-guidance-on-where-to-keep-backups), [8 Handling of failures](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#8-handling-failures)
- Read-only: the “included in backups” column of Chapter 8, 2.1 “Arrangement” (what goes in), the reconciliation of 5.4 (merging is by core-work's `Merge` and core-store's `Chain`).

## Dependencies
- Below: [core-common](core-common.md) (`Qr`, `AppUrl::Recovery`, `Clock` (local time for names, `local_offset`), error numbers, B-003 for SHA-256 (streaming `Sha256Stream`), texts `text`), [core-store](core-store.md) (`Chain` (reconciliation, verification, report-only `inspect`), the snapshot port B-035, the ZIP streaming port `zip_entries` (B-027), the record read and write ports B-024, `Space`, `Settings` (`merge_remote`, `adopt_remote`), `Retention::sweep_assets`), [core-identity](core-identity.md) (`current`, `export_keys` / `import_keys`, `reload`), [core-render](core-render.md) (the emergency kit's PDF/A-2u + PDF/UA-1), [core-work](core-work.md) (`Merge::merge_remote` (merging templates and work sessions), `Templates::assets_gc_candidates`, `Sessions::referenced_assets`, the append-only log's name `history::LOG_FILE`), [core-sign](core-sign.md) (`Works`: estimating the Original diff).
- Above: [app-client](app-client.md) (G-05, G-06, G-07 Home's “Last backup” and the notice that backups have stopped, G-20 Settings, `run_due` at start, `run_all` on close, the OS user check before importing `os_user_verify`, the handover window). The location of `Device` is wired by app-client from [core-sync](core-sync.md)'s `backup_folder` (this block does not depend on core-sync).
- Outside: detection of the OS's removable media and the default locations of Cloud sync folders (Chapter 8, 5.5; this block calls the OS APIs directly).

## Class diagram
```mermaid
classDiagram
  class BackupOutcome {
    <<enumeration>>
    Written(BackupFile)
    UpToDate  %% nothing changed (nothing is written)
    Skipped  %% another creation holds the creation lock, so a background creation skipped this time
  }
  class Job {
    +Option~ProgressSink~ progress  %% progress in MB, per entry of the inner ZIP
    +Option~Cancel~ cancel  %% checked per entry. An import accepts it only before touching the current records (BAK-015)
    +bool wait_for_lock  %% whether to wait for the creation lock state/backup-create/lock (background creations do not wait)
  }
  class BackupFile {
    +Path path  %% backup-<YYYYMMDD-HHMMSS>-<seq>.nrsdbak (date/time in the device's local time)
    +Manifest manifest
    +[WorkId] originals_skipped  %% Originals that differ from the work data's value (not included)
  }
  class Manifest {
    +String schema  %% nrsd.backup/1. The last entry of the inner ZIP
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
    +AgePublicKey public  %% the public key and the passphrase-wrapped secret key are device-independent settings. The secret key is in each device's OS key store and the emergency kit
    +generate() (RecoveryKey, AgeSecretKey)
    +setup(env) (RecoveryKey, AgeSecretKey)
    +ready(env) (RecoveryKey, AgeSecretKey)  %% BAK-013 if the key store's secret key does not match the public key in the settings
    +unlock(env, passphrase)  %% opens the wrapped key in the settings into the key store
    +recreate(env, passphrase) AgeSecretKey  %% remaking. The next backup at each location is full
    +adopt(env, secret, recovery_blob) bool  %% takes over the key opened during a restore
    +set_passphrase(env, passphrase)
  }
  class Writer {
    +with_job(job) Writer
    +create(dest, kind) BackupOutcome  %% steps 1 to 5 of 5.2. Writes from the snapshot (B-035) straight into the age stream with no plaintext on disk. Writes nothing if nothing changed
    +cleanup_after_crash(env) [Path]  %% rolls back or finishes an interrupted creation or import according to its phase
  }
  class Reader {
    +with_job(job) Reader
    +open(path, secret: Passphrase | RecoveryKey) Opened  %% the manifest only. scrypt limit of 2^22; a newer version is BAK-005
    +plan_chain(picked, secret) (ChainPlan, AgeSecretKey)  %% the same chain in the same place up to the picked file. The first gap
    +restore(picked, secret, chosen: Option~MergePolicy~, stop_at_gap) RestoreReport  %% steps 1 to 7 of 5.3. Extracts and checks, verifies the chains before applying, keys last
    +open_as_successor(picked, recovery_key) RestoreReport  %% inside the handover window. Puts no keys in the key store
  }
  class MergePolicy {
    <<enumeration>>
    Fresh
    SameRoot
    ReplaceAfterBackup
    Cancel
  }
  class Destinations {
    +detect() [Dest]  %% Removable (UDisks2, sysfs if unreachable; GetDriveType / DiskArbitration are not implemented: BAK-012) | CloudFolder (Dropbox's info.json, the OneDrive environment variable, Google Drive's name, iCloud's location) (first time), Device (after linking)
    +add(kind, path) (Dest, Option~AgeSecretKey~)
    +remove(id)
    +verified() [DestVerified]  %% only the destinations and the last time verification passed (does not read the backup folders; the top of the home screen)
    +list() [DestStatus]  %% reachable, last_verified, backups, prunable (the oldest full backup when the same root has three or more)
  }
  class Scheduler {
    +with_job(job) Scheduler  %% the background token (stops when a user's backup task starts)
    +schedule(on)  %% automatic backups cannot be turned off
    +run_due(now) [(DestId, BackupOutcome)]  %% hourly
    +run_all() [(DestId, BackupOutcome)]  %% on close (ignores the interval)
    +status(now) BackupHealth  %% stale with a reason when backups have not been up to date for 7 days or there is no location
    +verify_monthly(now) [VerifyReport]  %% actually restores to a temporary place (twice the free space; writes no keys)
    +consolidate() [BackupFile]  %% monthly. Makes a full one and deletes its own diffs from before the last full one. Collects the asset-cleanup candidates from core-work for core-store's Retention::sweep_assets (Chapter 1, 8.4)
  }
  class PassphrasePolicy {
    <<trait>>
    +check(p, has_kit) Strength  %% too_short, common, zxcvbn, crack_time
  }
  class EmergencyKit {
    +emergency_kit(recovery_secret, dests, fonts, app_version) Pdf  %% PDF/A-2u + PDF/UA-1, QR recovery, three languages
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

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-240|`Writer::create` (`BackupOutcome`; `with_job` for progress, cancelling and how to wait for the creation lock; Chapter 1, 10.5), `Scheduler::schedule`, `run_due`, `run_all` (on close), `status` (the notice that backups have stopped), and at start `Writer::cleanup_after_crash` and the settings renaming `migrate_settings`|app-client|Chapter 8, 5.2, 5.5 and 8|
|B-241|`Reader::plan_chain`, `restore` (`stop_at_gap`; `with_job` for progress and cancelling)|app-client|Chapter 8, 5.3; Chapter 1, 10.5|
|B-242|`Reader::open_as_successor` (only inside the handover window)|app-client|Chapter 8, 5.3; Chapter 1, 13|
|B-243|`EmergencyKit::emergency_kit`|app-client|Chapter 8, 5.1|
|B-244|`Destinations` (`detect`, `add`, `remove`, `list` (`prunable`), `verified` (home). The first `add` calls `RecoveryKey::setup`)|app-client|Chapter 8, 5.5, 5.1 and 5.6|
|B-245|`PassphrasePolicy::check`|app-client|Chapter 8, 5.2|
|B-246|`Scheduler::verify_monthly`, `consolidate`|app-client|Chapter 8, 5.5 and 5.6|
|B-247|`RecoveryKey` (`ready`, `unlock`, `recreate`, `secret` (printing the emergency kit), `set_passphrase`; `adopt` is inside `restore`)|app-client|Chapter 8, 5.1|

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`PassphrasePolicy`|The zxcvbn method, the bundled list (100,000 entries), length (15 characters; 8 for those who printed the emergency kit)|Constants of the initial values|Chapter 8, 5.2|
|Backup encryption|age (scrypt 2^18, encryption to the recovery key's X25519, and an attachment of the secret key wrapped with the passphrase)|Fixed|Chapter 8, 5.1|
|Choosing the diff|Compares size and modification time with `known` (what the chain holds) in the location's `state.json`, and reads only what differs. `settings.json` is compared by a hash that leaves out the backup bookkeeping (`device.backup.*`). Originals whose names are already in `known` are not reread. Cloud locations exclude Originals|`Dest.kind`|Chapter 8, 5.2 and 5.5|

## Data design
|Record or output|Form|Fields|Origin|
|---|---|---|---|
|`backup-<date/time>-<seq>.nrsdbak` (date/time in the device's local time)|ZIP (stored): `README.txt`, `recovery.age` (the recovery key's secret key wrapped with the passphrase), `payload.age` (age to the recovery key; inside a streamed ZIP with `keys/` (`root.pkcs8`, `signing.pkcs8`, `tsa/<number>`), `data/` (Originals at `data/originals/<SHA-256>.<extension>`), and `manifest.json` as the last entry)|The fields of `Manifest`|Chapter 8, 5.1 and 5.6|
|Emergency kit|PDF/A-2u + PDF/UA-1, one page, three languages|The content of the emergency kit in Chapter 8, 5.1|Chapter 8, 5.1|
|Settings (core-store's `Settings`; device-independent `backup.*`)|—|The recovery key's public key `recovery_public_key`, the passphrase-wrapped secret key `recovery_wrapped`, whether Originals are included `include_originals`, whether the emergency kit was printed `has_kit`|Chapter 8, 5.1 and 5.5; Chapter 10, 10|
|Settings (per-device `device.backup.*`; backup bookkeeping, left out of the diff decision)|—|The list of locations `destinations`, the date/time backups were last up to date `last_backup_at`, the last failure `last_error`, the last check per location `last_verified`, the date/time of consolidation `last_consolidated_at`. Older names are moved by `migrate_settings` at start|Chapter 8, 5.5; Chapter 10, 10|
|OS key store item `backup-recovery-key`|—|The recovery key's secret key (per device; the service comes from the key store's configuration; the handover window uses a separate service)|Chapter 8, 5.1; Chapter 2, 7.5|
|`state/backup-progress.json` (`nrsd.backup_progress/1`)|JSON|While creating: the temporary name and the snapshot place. While importing: the temporary place, the phase (`staged`, `moved_aside`, `applied`, `keys_imported`), the policy, and the place moved aside `state/replaced-<work>` (after an interruption, rolled back or finished according to the phase)|Chapter 8, 5.3 and 8; Chapter 1, 7.8|
|`state/backup/<location id>/state.json` (`nrsd.backup_dest_state/1`)|JSON|The recovery key's public key when the chain began `chain_public` (if it differs from the one in the settings, the next backup is full), the last manifest and its SHA-256, the list of backups this device wrote (removed at consolidation), what the chain holds `known` (name to size, modification time and SHA-256; used to decide the difference, rebuilt when a full backup is written), the gist of manifests opened `seen` (name and size; used for `prunable`)|Chapter 8, 5.5 and 5.6|
|`state/backup-create/lock`|An OS file lock (core-store's B-030)|Keeps creation to one at a time (empty; the OS releases it if the app stops)|Chapter 1, 10.5|
|`state/backup-snap/<work>/`, `state/restore-stage/`|Folders|The snapshot at the time of backup (core-store's B-035), the place where an import is extracted. Removed when done|Chapter 8, 5.2 and 5.3|
