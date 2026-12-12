# core-common (base)

## Sections taken
- [Chapter 1, 8.2 System of identifiers](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#82-identifier-scheme), [8.6 Multilingual file names and characters](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#86-multilingual-file-names-and-characters), [10.2 Storage](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#102-storage) steps 1–4 (the replacement procedure; the rest of 10.2 is core-store's), [10.3 Errors](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#103-errors), [10.4 Operation log](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#104-operation-log), [10.5 Concurrency](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#105-concurrency), [10.7 Time](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#107-time), [10.10 Form of URLs and QR codes](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#1010-forms-of-urls-and-qr-codes)
- [Chapter 2, 2.4 How the notice code is made](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#24-how-the-notice-code-is-made)
- Roles and external components: [Chapter 11, 7.1](../../../../docs/en/design/11_Basic Design_Development Base.md#71-how-the-rust-components-are-divided)

## Dependencies
- Below: none. Above: every block depends on it. It does not depend on tauri.

## Class diagram
```mermaid
classDiagram
  class WorkId {
    +u64 bits61
    +from_bits(u64) WorkId
    +parse(text) Result~WorkId, Event~  %% form and check errors are normal-path (INP)
    +display() String  %% 13 characters as 5-5-3. CRC-4 in the low bits
    +to_bits() u64
  }
  class NoticeCode {
    +from_spki_der(bytes) NoticeCode  %% Chapter 2, 2.4
    +parse(text) Result~NoticeCode, Event~
    +display() String  %% NRSD-XXXXX-XXXXX-XXXXX-XXXXX
  }
  class DeviceId {
    +from_pubkey(Ed25519) DeviceId  %% first 40 bits of SHA-256, 8 Base32 characters
    +display() String  %% the reader uses a parse of the same form as WorkId (INP-004)
  }
  class Base32 {
    <<module>>
    +encode(bits) String
    +decode(text) Result~bits, Event~  %% I and L to 1, O to 0, lower case to upper case
  }
  class Crc4 {
    <<module>>
    +check61(bits61) u4  %% the CRC-4 of Chapter 1, 8.2 (not reflected). Not the same as reveng's CRC-4/G-704
  }
  class Category {
    <<enumeration>>
    IMG SIG TSA NET STO REF UPD CAS BAK INP SYN AUT
  }
  class Event {
    +Category category
    +u16 number  %% normal-path event (the "normal path" rows of the ledger)
    +Vec~Arg~ args  %% values inserted into the text. The screen applies the text
    +key() String  %% err.NNN.what / .safe / .next
  }
  class Fault {
    +Category category
    +u16 number  %% anomaly detection (the "anomaly detection" rows of the ledger; unregistered is NNN-000 plus the place detected)
    +String detail  %% written only to the log
    +raise() Fault  %% writes to the log and CrashReport::request (asks the child process for a minidump). Erring on the side of protecting the Original and records is the caller's job
  }
  class ClockStamp {
    +Rfc3339 wall
    +Option~Duration~ skew
    +u64 mono
    +bool estimated
    +bool jumped  %% the "clock changed" mark
    +estimated_at() Option~Rfc3339~  %% wall clock plus the learned offset (the estimated time of Chapter 1, 10.7; the marks on screens are in ui)
  }
  class Clock {
    +open(state_dir, check: RecordCheck, mono: MonotonicSource) Clock  %% one per App (Arc). app-client opens it and hands the same one to identity, the chains, timestamping, and startup. No process-global
    +report() InitReport  %% reports a clock.json of an unknown newer version; app-client prompts an update (Chapter 1, 8.3). Also reports an older version not yet migrated
    +migrate_clock_1_to_2(json) Result~Json, Event~  %% migration function (pure; used by the registration of Chapter 9, 4.4)
    +now_utc() Rfc3339
    +now() Rfc3339  %% wall clock plus the test advance; every crate's now() reads this (17th draft 2.5)
    +advance_for_test(by)  %% only under feature test-support; moves 24-hour checks and deadline notices forward
    +now_estimated() Estimated  %% corrected by the skew. Marked
    +stamp() Result~ClockStamp, Event~  %% the value put in a record row (core-store's Row, the clock of Chapter 6, 2.4). If the number cannot be kept, Event, and the caller does not write that row
    +record_round(round: Round)  %% all responses of one timestamping round. core-sign passes it. The last 10 rounds in state/clock.json
    +raise_floor(seq, last_wall)  %% at every startup, before writing chain rows, app-client passes the maxima from the chains (state/ is not in backups)
    +monotonic_seq() Result~u64, Event~  %% Event if state/seq cannot be kept. The caller does not write that row
    +detect_jump() Option~Jump~  %% going back or jumping, compared with a monotonic clock that includes suspend
    -check_wall() Option~WallAnomaly~  %% inside stamp. Before the build date, or before the last record (the newest of the chains received through raise_floor)
  }
  class Round {
    +Rfc3339 requested_at
    +Rfc3339 received_at
    +[TsaTime] responses  %% tsa, gen_time, accuracy (1 second if absent; RFC 3628)
  }
  class SkewEstimator {
    <<trait>>
    +estimate(round: Round) Option~Duration~  %% median genTime of the responses left after discarding outliers, minus the request time
  }
  class RecordCheck {
    <<trait>>
    +validate(schema_id, json) Result~(), Event~  %% Chapter 1, 8.3. Implemented by core-store's Schema
    +latest(name) Option~u32~  %% the newest version known. Records of a newer version are not rewritten
    +writable() bool  %% false means read-only after a failed migration. The clock writes neither clock.json nor seq
  }
  class LowerRecords {
    <<module>>
    +read_lower(path, name, current, check) LowerRead  %% read gateway for records below core-store (the clock, core-net's fetch state)
    +write_lower(path, schema_id, json, check) Result  %% the matching write gateway
  }
  class Hashing {
    <<module>>
    +sha256(bytes) Hash  %% module hash
    +sha256_file(path) Result~Hash~  %% streamed (large evidence is not loaded into memory)
    +Sha256Stream  %% new, update, finish. Counts while reading or writing (backup entries)
    +hex(bytes) String  %% lowercase hexadecimal
  }
  class Atomic {
    <<module>>
    +replace_file(path, bytes) Result  %% Chapter 1, 10.2 steps 1 to 4. On Windows the write-through flag is also given
    +rename_noreplace(from, to) Result  %% AlreadyExists if it exists (core-store's rename_final also uses this)
    +set_aside(path) Result~Path~  %% the .bad of Chapter 1, 8.3 (.bad.2… on collision)
    +take_set_aside_under(root) [Path]  %% takes the set-aside paths per data folder (app-client gives the notice)
    +temp_path(path) Path  %% the temporary name of Chapter 1, 10.2 step 1 (with the writer number)
  }
  class UrlKind {
    <<enumeration>>
    Account  %% query and fragment removed
    Repost  %% kept as entered, canonical form by the ClearURLs rules
    Venue  %% URL of a contact point
  }
  class UrlNormalizer {
    <<trait>>
    +normalize(input, kind: UrlKind, rules: TrackingRules) Result~NormalizedUrl, Event~  %% shortened URLs are not expanded
  }
  class NormalizedUrl {
    +String canonical
    +String as_entered
    +String host_punycode
    +String host_unicode
    +String path
    +bool mixed_script  %% UTS #39. A caution is added to the display
  }
  class PlatformRule {
    +PlatformId id
    +[HostPattern] hosts
    +[PathPattern] paths  %% path patterns of posts and profiles (the rows of Chapter 7, 2.1)
  }
  class Platforms {
    <<module>>
    +detect(url: NormalizedUrl, table: [PlatformRule]) Option~(PlatformId, Option~PathKind~)~  %% the path kind is None when only the host matches. No match means a general site. The caller passes the table
  }
  class AppUrl {
    <<enumeration>>
    Import(path)  %% OS URL scheme only. Not put in QR codes
    Contact(code, root_hash, dev_pub)
    Link(dev_pub, nonce16)
    Recovery(age_key)
    +parse(text) Result~AppUrl, Event~  %% checks the scheme, kind, and form of the values
    +to_url() String  %% c2pa4cosplayer://<kind>?<name>=<value>
  }
  class Qr {
    <<module>>
    +encode(AppUrl) Result~QrCode, Event~  %% ISO/IEC 18004, error correction M, byte mode. Import is INP-009
    +decode(pixels: Pixels8) Result~AppUrl, Event~  %% loading the image and its limits (10.6) are the caller's job via core-image
  }
  class QrCode {
    +u32 width
    +[bool] modules  %% returned as a matrix because this block has no image components. The caller makes the PNG
    +to_svg() String
  }
  class Pixels8 {
    +u32 width
    +u32 height
    +Bytes rgb  %% RGB 8-bit, row order. The common pixel-plane type (received by core-hash and core-mark; made by core-image's Image)
  }
  class Progress {
    +u32 done
    +u32 total
    +Option~Seconds~ eta
  }
  class Cancel {
    +is_requested() bool
    +request()
  }
  class CrashReport {
    +init(handler: ChildProcess)  %% app-client launches the --crash-handler child process and passes it
    +request(extra: CrashExtra) Path  %% asks the child process on an anomaly detection
    +on_crash(extra)  %% OS exception. The child process writes it
    +pending() [Report]
    +discard(id)
    +keep(id)
    +set_last_operation(kind)  %% kind of the last operation
  }
  class CrashExtra {
    +String app_version
    +String os
    +Option~String~ error_number  %% unregistered is NNN-000 plus the place detected
    +String last_operation_kind
  }
  class Secret~T~ {
    +expose() &T  %% zeroize. Not shown in Debug or logs
  }
  class Logging {
    <<module>>
    +init_logging(dir)  %% tracing JSON Lines, English, info. NRSD_LOG=debug. Rotated at 10 MB, 50 MB total
    +recent_errors(n) [String]  %% newest first, n items (the feedback text uses RECENT_ERRORS, 10; Chapter 1, 10.4). Logging starts once per process; a second call does nothing
    +path_for_log(path) String  %% file name only
    +url_for_log(url) String  %% drops the query part
    +find_in_logs(dir, needles) [Hit]  %% the check of T-14 (test design document T-L1-17)
  }
  class Wire {
    <<module>>
    +U64  %% 64-bit command arguments
    +Num64  %% 64-bit return values (feature specta)
    +Unknown  %% fields holding a serde_json Value (feature specta)
    +gen  %% the rendering part of type generation (feature bindgen; used by the generators of both shells)
  }
  class Text {
    <<module>>
    +text(key, args, lang) String  %% core.<block>.<name> of the message files (Chapter 10, 5). formatjs_icu_messageformat
  }
  class Ids {
    <<module>>
    +case_id() String
    +sanitize_filename(name) String
  }
  WorkId ..> Base32
  WorkId ..> Crc4
  NoticeCode ..> Base32
  DeviceId ..> Base32
  Clock ..> SkewEstimator
  Clock --> ClockStamp
  Qr ..> AppUrl
  Platforms ..> PlatformRule
  UrlNormalizer ..> UrlKind
  Event ..> Category
  Fault ..> Category
  Fault ..> CrashReport
  Clock ..> RecordCheck
  Clock ..> Atomic
  SkewEstimator ..> Round
  Qr --> QrCode
```

## Bridges (operations owned by this block; the numbers are the running numbers of the boundaries)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-001|`Event`, `Fault`, `Category`|all|Chapter 1, 10.3|
|B-002|`Logging`, `Secret<T>`|all|Chapter 1, 10.4|
|B-003|`Hash` (the 32 bytes of SHA-256) and `hash::sha256`, `sha256_file`, the streaming `Sha256Stream`, `hex` (2026-12-09; Chapter 11, 7.1; each crate's own hex functions are moved here in that crate's audit), `Rfc3339` (`time::OffsetDateTime`)|all|Chapter 1, 8.3 and 10.7; Chapter 11, 7.1|
|B-004|`WorkId`, `DeviceId` (form and display; the value is made by core-identity in B-023), `Base32`|sign, work, case, mark, rights, store, identity, sync, app-client|Chapter 1, 8.2; Chapter 2, 2.4|
|B-005|`NoticeCode`|identity, sign, sync, rights, store, app-client|Chapter 2, 2.4|
|B-006|`Clock`, `ClockStamp` (the `clock` of a record row; core-store writes it), `record_round` (core-sign passes it for each timestamping round), `raise_floor` (app-client at startup), `clock::now()` (all), `clock::local_date` and `local_today` (calendar days in the local time of the device; app-client for deadlines and reminders; 2026-12-10), the local time offset `clock::local_offset` (names of core-backup's backups)|all|Chapter 1, 10.7 and 8.3|
|B-007|`UrlNormalizer` (the caller passes `UrlKind` and the rules), `Platforms::detect`, `PlatformRule` (the row form of `platforms.json`; core-ref reads it into this type)|identity, case, ref, app-client|Chapter 1, 10.10; Chapter 7, 2.1|
|B-008|`Ids::case_id` (`C` plus a UUID v7). UUID v7 itself is used directly by each crate through `Uuid::now_v7` of the uuid crate (RFC 9562) (`new_id_v7` had no callers and was removed; 2026-12-09)|case, guidance, app-client|Chapter 1, 8.2 and 8.3|
|B-009|`Lang` (language), `fill` (the insertion rules `{name}` and `{{ }}`; rows without values are dropped), `Text::init` and `Text::text` (fixed texts the core writes into files are taken from the message files by the keys `core.<block>.<name>`; Chapter 10, 5)|Lang and fill: rights, case, backup, sign, guidance, work, render, sync, app-client. text: sign (headings of `00_INDEX.txt`), case (reports and verification procedures), backup (the emergency kit), rights (headings of the enclosed documents of corrected versions). init: app-client (as of 2026-12-09, text and init have no callers; handled in each block's audit)|Chapter 1, 10.3; Chapter 10, 5|
|B-010|`CrashReport`|app-client, app-tauri|Chapter 1, 10.3; Chapter 10, 9|
|B-011|`Ids::sanitize_filename`|work, sync (core-sign's `OsNameSanitizer` holds the same rule separately, with a different range of control characters; it is brought onto this bridge in core-sign's audit)|Chapter 1, 8.6|
|B-012|`Progress`, `Cancel`|app-client, backup, case (Chapter 1, 10.5 makes them common to all blocks; who holds the boundaries and cancellation of exporting and automatic placement is checked in the audits of core-sign and core-work)|Chapter 1, 10.5|
|B-013|`Qr`, `AppUrl` (the content of QR codes and the four kinds of the OS URL scheme)|backup, sync, app-client|Chapter 1, 10.10|
|B-014|`Pixels8` (the common pixel-plane type. core-hash and core-mark receive this without depending on core-image)|hash, mark, image, render, work|Chapter 3, 5 and 6|
|B-017|`Atomic::replace_file`, `temp_path` (the replacement procedure itself), `rename_noreplace` (no-replace rename), `set_aside` (moving an unreadable record aside; 2026-12-09)|every writer (core-store's B-021 is also layered on this)|Chapter 1, 10.2 steps 1 to 4|
|B-018|`RecordCheck` (definition. Form, latest version, and whether writing is allowed. Implemented by core-store's `Schema`; app-client passes it to `Clock::open`). The read and write gateway for records below core-store `read_lower`, `write_lower` (2026-12-09)|store (implements), net (uses)|Chapter 1, 8.3; Chapter 9, 4.4; Overall Implementation Design 4.2|
|B-019|Boundary-type mappings: `num::U64`, `Num64` and `Unknown` of feature `specta`, `specta::Type` of `Event`, `Category`, `Arg`, `ClockStamp`, and the ids (`Fault` does not cross the boundary. On the wire it takes the form of Overall Implementation Design 5.3, and `detail` and `location` are written only to the log and crash reports). `specta::gen` under the feature `bindgen` (how TypeScript is written from command functions; 2026-12-10)|app-client, app-tauri (U64), every core crate with the derive, app-operator (`gen`)|Overall Implementation Design 5.1 and 5.5|
- `Ids::sanitize_filename` normalizes to NFC and then replaces characters unusable on the OS with `_` (Chapter 1, 8.6). The rules for output names (Chapter 3, 10.1) are layered on top by core-sign's `NameSanitizer`.
- The `CrashReport` child process (`--crash-handler`) is launched by app-client at the very start and passed to `init` (Chapter 1, 10.3).
- This block does not know the locations (Chapter 1, 9.1) (core-store is above it). The locations for `Logging::init_logging(dir)`, `CrashReport::init`, and `Clock::open(state_dir, check, mono)` (`state/clock.json`, `state/seq`) are passed by app-client from core-store's `Paths`.
- Deletion of crash reports beyond 10 or 30 days (Chapter 1, 8.4) is core-store's `Retention::sweep`.
- The check of the location of the `import` value of Chapter 1, 10.10 (under Downloads or a watched folder) is app-client's (the side that knows the locations). `AppUrl::parse` checks only the form.

## Algorithms (behind traits; the choice is in one place, `algo.rs`)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`SkewEstimator`|To the interval of each response of one request (genTime ± accuracy, and the request and receive times; RFC 3161 2.4.2, 1 second of RFC 3628 when accuracy is absent), apply the selection of RFC 5905 11.2.1 to discard outliers, and subtract the request time from the median genTime of the rest. A round without a majority intersection has no skew|Fixed|Chapter 1, 10.7|
|`MonotonicSource`|A jump is when the difference between the wall clock and a monotonic clock that includes suspend (Linux CLOCK_BOOTTIME, macOS CLOCK_MONOTONIC, Windows QueryInterruptTime; `Instant` is not used because it does not specify whether suspend is counted) changes since the previous check by more than STEPT (125 ms) plus PHI (15 ppm) times the elapsed time (constants of RFC 5905)|Per OS. Injected in tests|Chapter 1, 10.7|
|`UrlNormalizer`|WHATWG URL, UTS #46, the ClearURLs rules|The rules are reference information|Chapter 1, 10.10|

## Data design (records this block writes)
|Record|Location|Form|Field definitions|
|---|---|---|---|
|Operation log|`logs/` in the record location (rotated at 10 MB, 50 MB total. Deletion after 90 days is core-store's `Retention::sweep`)|JSON Lines (tracing)|[Chapter 1, 10.4](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#104-operation-log)|
|Crash report|`crashes/<UUID v7>/`: `minidump.dmp`, `extra.json` (the four fields of `CrashExtra`)|The same form as Breakpad|[Chapter 1, 10.3](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#103-errors)|
|Clock skew samples|`state/clock.json` (`nrsd.clock/2`): `rounds[]` (`requested_at`, `received_at`, `responses[]` (`tsa`, `gen_time`, `accuracy_ms`), `skew_ms`; the last 10 rounds). Checked with `RecordCheck` when read and before writing; not rewritten when it is a newer version than known. `nrsd.clock/1` is migrated with `migrate_clock_1_to_2` (version 1 samples have no receive time and cannot form intervals, so they are not carried into rounds; 2026-12-09). A version 2 file that does not match its form is moved aside to `.bad` with `set_aside` and learning starts from empty (Chapter 1, 8.3)|JSON|[Chapter 1, 10.7](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#107-time), [Chapter 8, 2.1](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#21-arrangement)|
|Monotonic number|`state/seq`|One decimal number (not JSON; the `state/` row of Chapter 8, 2.1). Replaced through B-017 each time a number is issued; if it cannot be kept, no number is issued|[Chapter 1, 8.3](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#83-formats-and-versions), [10.7](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#107-time)|
|Error ledger (source of the generated types)|`dev/errors.yaml` (P-13). `Category` and the numbers are generated from here at build time|YAML|Chapter 1, 10.3 (the same section as the row above)|
- Form of values inside records: identification numbers as the 13-character display, notice codes as 28 characters, device numbers as 8 characters, times as RFC 3339 UTC (estimated times carry the mark `estimated: true`).
