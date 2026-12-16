# S-01 Start-up

Origin: Chapter 1, 7 (start-up order, the eight states), 7.8, 9.3; Chapter 8, 4; Chapter 9, 4.1 and 4.4; Chapter 11, 3.1; Chapter 12, 4.3.

## S-01a Normal start-up (until the screen is shown; serial)
```mermaid
sequenceDiagram
  participant OS
  participant AC as app-client
  participant ST as core-store
  participant ID as core-identity
  participant RF as core-ref
  participant MK as core-mark
  participant UI as ui
  OS->>AC: launch
  AC->>AC: CPU check (x86-64-v2; Chapter 11, 3.1)
  alt not supported
    AC->>OS: dialog "This PC's CPU is not supported", then exit
  end
  AC->>AC: tauri-plugin-single-instance (9.3)
  alt second launch
    AC-->>AC: passes the arguments (photos, folders) to the first and exits (S-01c)
  end
  AC->>AC: launches itself as a child process with --crash-handler, then core-common CrashReport::init (Chapter 1, 10.3)
  AC->>ST: Paths::ensure_layout (B-020)
  AC->>AC: Updater::pending (if the update-pending marker and a staged update exist, the shell swaps them and restarts before creating the window; a failure is notified; Chapter 9, 4.1)
  AC->>AC: core-common Logging::init_logging(log_dir), Clock::init(state_dir) (the locations are passed from Paths; if clock.json is a newer, unknown version, it is only read and a notice is shown)
  AC->>ST: RunMarker::last_exit_was_clean (B-026)
  AC->>ST: RunMarker::start
  AC->>ST: Settings::get (B-025; language, display)
  AC->>RF: Consent::consent_state (B-223)
  AC->>RF: Consent::terms_changed_since (Terms changed, then re-consent)
  AC->>ST: Schema::read_last_version (the version that last started; before the migration rewrites it)
  AC->>ST: Schema::version_of / migrate (B-024; Chapter 9, 4.4)
  AC->>AC: state/updated-from if the previous version is older (the changes row of G-21; step 6 of Chapter 9, 4.1)
  alt migration failed
    AC->>AC: state = migration failed (read-only)
  else migration passed
    AC->>ST: Chain::own_tip, then Clock::raise_floor (the clock floor from the last row of the own chain; Chapter 1, 10.7)
    AC->>AC: default templates and the backup settings migration (records are written only after the migration)
  end
  AC->>RF: Store::minimum_version (B-224)
  alt version below
    AC->>AC: state = below the minimum version
  end
  AC->>MK: Onnx::verify_runtime (a notice if the check fails; the watermark is opened only when needed)
  AC->>AC: Guard::allow (the default export destination and the watch folder; Chapter 1, 6.2)
  AC->>ID: IdentityStore::current (B-080)
  alt none
    AC->>AC: state = before first run (S-02)
  else present
    AC->>ID: Keystore::status (B-090)
    alt Linux using the key file (Chapter 2, 7.5)
      AC->>UI: startup_prompt (the passphrase dialog; Chapter 10, 3.6)
      UI->>AC: unlock_keystore (B-281)
      AC->>ID: Keystore::unlock
    end
    AC->>ID: IdentityStore::expiry_status (B-087)
    alt Stop20
      AC->>AC: state = over 20 years
    end
  end
  AC->>AC: state = normal / no consent
  AC->>UI: screen (receives B-295 webview_info; get_startup_state B-280)
  Note over AC: up to here is the "10 seconds" (Chapter 1, 14.1)
```

## S-01b Background after the screen is shown (a single queue; Chapter 1, 7)
```mermaid
sequenceDiagram
  participant AC as app-client
  participant Q as core-net Scheduler (B-044)
  participant SG as core-sign
  participant ST as core-store
  participant WK as core-work
  participant CS as core-case
  participant RF as core-ref
  participant BK as core-backup
  participant SY as core-sync
  participant UI as ui
  AC->>Q: schedule (the background order of Chapter 1, 7; a single queue; the handover window only verifies)
  Q->>ST: RunMarker (if the previous run exited abnormally)
  alt previous run not closed properly
    Q->>SG: Exporter::cleanup_after_crash (B-168; deletes only the temporary names in export-queue.json)
    Q->>BK: cleanup after an interrupted backup (B-240; deletes the creation's temporary files, and rolls back or finishes an import according to its phase)
    Q->>WK: Sessions::recover (B-141; Chapter 4, 11.5)
    Q->>CS: Registrar::resume_pending (B-194; continues from the step marks)
    Q->>UI: notice "The previous run did not end properly" (open from where it left off)
  end
  Q->>ST: Startup::verify_all_on_startup (B-032; from the heads; at most once a day)
  alt mismatching rows
    Q->>UI: notice STO (guides restoring from a backup)
  end
  Q->>SG: Timestamps::attach_pending_timestamps (B-163)
  Q->>SG: Timestamps::timestamp_chain_head / ers_update (B-164)
  Q->>RF: Fetcher::verify_update_manifest (B-222; regardless of consent)
  Q->>AC: Updater::download / verify, then update_ready (S-07c)
  Q->>RF: Fetcher::refresh (B-220; only with consent; skipped if within 24 hours)
  Q->>SG: Works::verify_originals (B-169)
  Q->>CS: Cases::verify_evidence_files (B-195)
  Q->>ST: Retention::sweep (B-028)
  Q->>BK: the hourly automatic backup (B-240; skipped during a user's backup task, and stops at an entry boundary when one starts)
  Q->>SY: Sync::sync_now (B-264)
  Q->>AC: Alarms (core-guidance B-202 alarms, then notice and OS notification; including unread ones from days not running)
```

## S-01c Second launch, dropped files, deep-link
```mermaid
sequenceDiagram
  participant OS
  participant AC as app-client
  participant CS as core-case
  participant UI as ui
  OS->>AC: arguments of a second launch (no screen number)
  OS->>UI: drop onto the window (the Tauri event tauri://drag-drop)
  UI->>AC: dropped(paths, the current screen) (B-293; only when the current screen receives drops)
  AC->>UI: dropped_files [path] (B-294; the receiving screen per screen is Chapter 10, 8)
  OS->>AC: c2pa4cosplayer://import?path=… (B-340; an event on macOS, a start argument or a second start's argument on Linux and Windows; the shell hands it over on a background thread)
  AC->>AC: is the path under Downloads or the watched location, and free of `..` (Chapter 6, 2.2.2)
  alt outside, or the check fails
    AC->>UI: notice (capture_failed, numbered). Opening it lets the User choose the record file in G-14
  else the same record (SHA-256 of the original file) has already arrived
    AC->>UI: notice (capture_arrived)
  else
    AC->>CS: wacz::import (B-182)
    AC->>AC: adds the arrived-record row and the watch's seen name
    AC->>UI: notice (capture_arrived). Opening it fills the record and the page URL into G-14
  end
  OS->>AC: .wacz in the watched location (the chosen folder and c2pa4cosplayer under it, or c2pa4cosplayer under Downloads when none is chosen; every 5 seconds while running, unimported ones are picked up at start)
  AC->>CS: wacz::import
  AC->>UI: notice (capture_arrived)
```

## S-01d Closing and OS shutdown (Chapter 9, 4.1)
```mermaid
sequenceDiagram
  participant OS
  participant UI as ui
  participant AC as app-client
  participant WK as core-work
  participant BK as core-backup
  participant ST as core-store
  UI->>AC: close (the User's operation)
  AC->>AC: "Restart and update now" cannot be pressed during a batch, registration, or backup
  AC->>WK: Sessions::autosave (B-141)
  AC->>BK: Scheduler::run_all (the automatic backup on close; ignores the interval; not in the handover window)
  AC->>ST: RunMarker::clean_exit
  alt update ready
    AC->>AC: Updater::apply_on(Close)
  end
  OS->>AC: WM_QUERYENDSESSION / applicationShouldTerminate / ExitRequested
  AC->>WK: Sessions::autosave
  AC->>ST: the state/update-pending mark (swapped in before the screen at the next start)
  AC->>ST: RunMarker::clean_exit
```

## Gaps (found later and fixed)
- The serial start-up step “check for Terms changes” (Chapter 12, 4.3) was not in the note of `Startup::run` on app-client's page, so `terms_changed_since` was added to `Startup` in app-client.md (in line with S-01a of this file).
- When `state/update-pending` is placed and read existed only in app-client's data design, and the serial start-up (Chapter 1, 7) had no position for “swap in before showing the screen”, so, since the OS shutdown item of Chapter 9, 4.1 says “at the next start, before showing the screen”, “if `state/update-pending` exists, swap in the verified distributable (Chapter 9, 4.1)” was added at the head of the start-up order in Chapter 1, 7.
- The last item of the background queue, “deadline notices” (those missed while not running, Chapter 7, 6.3), was not in the background order of Chapter 1, 7, so it was added at the end of the background order in Chapter 1, 7.
