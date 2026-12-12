# S-08 Backup (create, restore, open as a successor, monthly check)

Origin: Chapter 8, 5.1–5.3, 5.5, 5.6, and 8; Chapter 1, 7.7; Chapter 10, G-05 and G-06.

## S-08a Create (manual B-240 create, automatic run_due, on close run_all)
```mermaid
sequenceDiagram
  participant UI as ui
  participant AC as app-client
  participant BK as core-backup
  participant ID as core-identity
  participant ST as core-store
  participant SG as core-sign
  participant CM as core-common
  UI->>AC: create_backup(dest, passphrase) (B-282; the shell uses spawn_blocking; G-05 sets busy = backup)
  AC->>AC: the user flag, the token that stops background backups, a new cancel token (decision 43)
  AC->>AC: the gate's read lock once; waits for export, registration and background backups to end (Chapter 8, 5.2 step 2; cancellable while waiting)
  AC->>BK: Writer::with_job(progress, cancel, wait for the lock).create(dest, Diff) (B-240; automatic is run_due, on close run_all)
  BK->>ST: the creation lock state/backup-create/lock (B-030; a background creation that cannot take it is Skipped)
  BK->>BK: RecoveryKey::ready (B-247; if missing, BAK-013, then enter the passphrase once in G-05)
  BK->>ID: Keystore::export_keys (B-091; keys/ only in memory)
  BK->>BK: compares size and modification time with known in the location's state.json; UpToDate if nothing changed
  BK->>ST: snapshot::take (B-035; the list of chain heads, then the chain pairs under the stream lock, then the rest)
  BK->>SG: Works (the Original diff; Cloud locations exclude Originals)
  loop each entry of the inner ZIP
    BK->>BK: checks cancelling (BAK-015), then writes into the age stream (CM's Sha256Stream B-003), then progress (MB)
  end
  BK->>BK: reads back and checks against the manifest (cancelling and progress per entry)
  BK->>ST: AtomicFile::rename_final (B-021; never overwrites; one second later for the same name; the name's date/time from CM's local_offset)
  BK->>ST: state.json (B-024), Settings device.backup.last_backup_at and last_error (B-025)
  AC-->>UI: progress (op backup; MB, time remaining, cancel button to cancel_backup), "up to date", cancelled (BAK-015; not an error view)
  alt not up to date for 7 days (no location, none reachable, failures continue)
    AC->>BK: Scheduler::status (B-240), then a notice with the reason backup_stale (G-07, G-21)
  end
```

## S-08b Restore (G-06)
```mermaid
sequenceDiagram
  participant UI as ui
  participant AC as app-client
  participant BK as core-backup
  participant CM as core-common
  participant ST as core-store
  participant ID as core-identity
  participant WK as core-work
  UI->>AC: restore_backup(path, secret, merge, stop_at_gap) (B-282; the shell uses spawn_blocking; G-06 sets busy = restore)
  alt recovery key QR
    UI->>AC: decode_recovery_qr(image), then core-image Decoder::validate_image (20 MB, 8,000 pixels; Chapter 1, 10.10), then decode, then CM Qr::decode(pixels) (B-013)
  end
  AC->>ID: OsAuth::os_user_verify (B-092; Chapter 2, 7.4)
  AC->>AC: the user flag, stops background backups, the gate's write lock (cancellable while waiting), stops synchronization (decisions 41 and 43)
  AC->>BK: Reader::with_job(progress, cancel).restore(picked, secret, merge, stop_at_gap) (B-241)
  BK->>BK: plan_chain (scrypt once on the picked file; refuses above 2^22; the same chain in the same place in seq order; a gap is BAK-010)
  BK->>ID: IdentityStore::current (B-080; a different personal root is BAK-007, then the replace confirmation)
  opt replacing
    BK->>BK: one full backup of the current records at a reachable location (S-08a; cancellable; BAK-009 if none can be made)
  end
  BK->>ST: checks free space (the chain's total; BAK-008 if short)
  loop each entry of each backup in the chain
    BK->>ST: checks cancelling (BAK-015), then into restore-stage while checking through the streaming port zip_entries (B-027; keys into memory), then progress (MB)
  end
  BK->>ST: Chain::inspect (B-022; reports only, without quarantining; streams that fail are not placed)
  Note over BK: from here on, cancelling is not accepted (the current records are touched)
  alt no records, or replacing
    BK->>ST: moves the current records aside to state/replaced-<work>, then places the records through B-024, settings by Settings::adopt_remote (B-025)
    BK->>ID: Keystore::import_keys (B-091; last), then RecoveryKey::adopt (B-247)
  else same personal root
    BK->>ST: Chain::merge_rows (B-022; reconciliation per Chapter 1, 8.3), Settings::merge_remote
    BK->>WK: Merge::merge_remote(templates, sessions) (B-151; Chapter 4, 8.2)
  end
  AC->>AC: drops the index, history and open work sessions, reloads the identity, decides the state, starts synchronization
  AC-->>UI: RestoreReport (counts, records that did not pass), cancelled (BAK-015; the current records are unchanged)
```

## S-08c Open as a successor, monthly check, consolidation
```mermaid
sequenceDiagram
  participant UI as ui
  participant AC as app-client
  participant BK as core-backup
  participant ST as core-store
  UI->>AC: open_successor_window(name) (B-282; the OS user check, then starts the shell with --successor name)
  Note over AC: the handover window (another identifier, location and key store; background jobs only verify)
  UI->>AC: open_as_successor(path, recovery_key) (B-282; the shell uses spawn_blocking)
  AC->>BK: Reader::with_job(progress, cancel).open_as_successor (B-242; the keys are not put into the keystore)
  AC->>AC: state = handover (read-only; viewing, evidence package, regenerating the Enclosed Document only)
  Note over AC: from here, the owner's app's background jobs (monthly)
  AC->>BK: Scheduler::with_job(background token).verify_monthly (B-246; only with twice the free space; actually restores to a temporary place and checks)
  AC->>BK: Scheduler::consolidate (B-246; holds the creation lock, makes a full one and deletes its own diffs from before the last full one)
  BK->>ST: Settings::set(device.backup.last_verified and last_consolidated_at)
```

## Gaps (found later and fixed)
- The state “opened as a successor” was not among the seven states of Chapter 1, 7 (it is in Chapter 1, 13 and Chapter 8, 5.3), so “successor (read-only; Chapter 8, 5.3)” was added to the states of Chapter 1, 7, making eight. `Successor` was added to `AppState` in app-client.md.
- The judgment of “a backup made by a newer app than its own” when restoring uses the `record_versions` and `app_version` of manifest.json, so it is compared by core-backup, not by core-store's `Schema::validate` (as in the diagram). Added to the note of `Reader::open` in core-backup.md.
