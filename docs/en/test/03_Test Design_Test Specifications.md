# Test Design Document Chapter 3: Test Specifications

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [03_Test Design_Test Specifications.docx](03_Test%20Design_Test%20Specifications.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of this document

- Bundles the test model specification (8.2), test case specification (8.3) and test procedure specification (8.4) of ISO/IEC/IEEE 29119-3:2021 per level. Test numbers are `T-<level>-<serial>` (L1 to L6), performance `T-P-`, accessibility `T-A-`, trial `T-U-`, operations `T-O-`. Each item has an objective, coverage items (sections of the test basis), inputs, expected results and judgement, environment (numbers in Chapter 4) and dependencies. The link to requirements (R-numbers) is Chapter 2.
- L0 (unit) items are the test code of block step 9 itself and are not written here (the basis is the "received sections" of each block page and the `test` field of the error ledger).

## 1. L1 sequences (app-client `tests/seq_*.rs`; no shell; environments E-1, E-2, E-5, E-6; data D-1, D-3, D-8, D-9)

|No.|Objective|Coverage items (basis)|Inputs|Expected results and judgement|Depends on|
|---|---|---|---|---|---|
|T-L1-01|Start-up sequence and background queue run in the specified order|S-01a to d; Chapter 1 7 (all 8 states), 7.8, 9.3|Empty records; records producing each state (no consent, over 20 years, below minimum version, migration failed, successor)|`get_startup_state` returns each state. The background jobs are called in `JobKind` order (in-memory sink). Clean-up after an unclean exit runs|—|
|T-L1-02|From first-run input to the notice and the backup|S-02; Chapter 2 2, 3, 7.1, 7.5; Chapter 12 4.3; Chapter 8 2.1, 5.1|Inputs (valid and invalid per field), consent and non-consent, kind of keystore (memory, passphrase file)|Identity, certificates and notice code are created with the first row in the chain. Without consent, reference information is not fetched and everything else works. The emergency kit PDF passes PDF/A and UA validation. With the passphrase file, the app starts before unlocking, the device number is the same before and after the passphrase and at the next start, and the backup contains neither the key file nor the device's public key file. When locked without the public key file, settings are not written until unlocking, and unlocking restores the file|T-L1-01|
|T-L1-03|From importing photographs to the 14 export stages|S-03a to e; Chapter 3 8.1, 9, 10; Chapter 4 12, 14; Chapter 5 3, 4|Small and medium photographs of D-1 (10 files), SNS, delivery and both; cancel; resume after interruption|Outputs have final names, one work-data row per output, `00_INDEX.txt` and the Enclosed Documents, read-back verification passes. Verifying an exported image with `inspect_image` shows the notice code (Chapter 1 14.2 item 4). Cancel stops at a photo boundary leaving no temporary files. Resume skips finished items. When only the photographs are chosen, the default destination that the screen sends explicitly (the parent of the photographs' folder; Chapter 10 10) is within scope, and a destination that is neither the default nor chosen is INP-020 (Chapter 1 6.2)|T-L1-02|
|T-L1-04|Verify and clues|S-04a to c; Chapter 3 10.2; Chapter 2 4.1, 4.4; Chapter 5 3.4|Our own outputs, good and bad of D-2, files signed by others, Enclosed Document folders (matching, altered, missing)|Each field of `Inspection` is as expected (notice code, past root, revoked grant mark). Folder verification returns matching, mismatching, missing and extra|T-L1-03|
|T-L1-05|From repost registration to the evidence package|S-05a to c; Chapter 6 2 to 8|Repost pages on the local HTTP server (normal, redirect to login, 404, over 50 MB), `.wacz`, screenshots, paid TSA choice|Case record and status chain, WARC and WACZ, raw RDAP and DNS responses, timestamps (pending and later attached), evidence package (BagIt) verifiable with bagit tools. Withdrawal moves evidence to the trash|T-L1-03|
|T-L1-06|Action guidance|S-06; Chapter 7 3 to 6|A case (T-L1-05), the three standings, venue kinds|Text and translation; no text is returned without confirming the personal-information notice; filing record and deadlines; `.ics`|T-L1-05|
|T-L1-07|Background processing|S-07a to f; Chapter 1 7; Chapter 3 4; Chapter 8 3.4; Chapter 9 4.1; Chapter 7 6.3|Advance `ClockSource`; reference information on the local HTTP server (new version, correction, forged, expired) and update manifests|Attaching pending timestamps, bundled timestamps and ERS, the five verification steps of reference information (table in Chapter 8 3.4), update verification (TUF and minisign), original checks, sweeping, deadline notices|T-L1-03, 05|
|T-L1-08|Backups|S-08a to c; Chapter 8 5.1 to 5.6|Full, differential, consolidation; passphrase and recovery key; corrupted backup; backup from a newer version; backup of a different root|Create and read back; restore and chain verification passes (Chapter 1 14.2 goal 1, "restore from a backup file to another device"). Stops at a missing differential. A newer version prompts an update. A different root returns the choice. Successor mode is read-only|T-L1-03|
|T-L1-09|Devices and contacts|S-09a to d; Chapter 8 5.4; Chapter 2 5.5|Two `App`s in the same process (in-memory lookup and directory)|Linking passes the keys, syncing delivers rows and files, adding a contact yields matching safety numbers, documents arrive and are imported|T-L1-02|
|T-L1-10|Image editing and templates|S-10a to c; Chapter 4 4, 8, 9, 10, 11|Sequences of operations (apply, undo, redo, goto), importing fonts and image layers, `.nrsdtpl` exchange|History steps and coalescing, autosave, exchange round-trips to the same content|T-L1-02|
|T-L1-11|Identity changes, root rotation, grants, errata|S-11a to c; Chapter 2 3.4, 3.6, 5; Chapter 5 2.4|Input changes, the three rotation reasons, issuing, importing, revoking and renewing grants, reference information with correction marks|Notice code unchanged or changed; past-root rows; the five checks of grant documents; errata generation and signing|T-L1-02, 07|
|T-L1-12|Settings, wipe, portable kit, feedback|S-12a to d; Chapter 9 2.3, 5; Chapter 10 9, 10|Each setting, the wipe confirmation word, kit export, import from files|Device-independent settings merge, wipe order and the list of remaining items, kit SHA256SUMS, feedback text with recent error numbers|T-L1-02|
|T-L1-13|Every event of the error ledger|The 125 rows of dev/errors.yaml (D-3)|Per row from its "condition"|Falls into the defined handling (stop, skip, defer, retry, alternative) and the number appears in the log. Fault rows leave no partial writes|Each T-L1|
|T-L1-14|Power loss and crash during a save|Chapter 1 14.2 goal 1 (power loss during export, a crash during a save), 7.8, 10.2|Records left with temporary files and `state/running` during export and save. A chain stream left with a half-written tail while a row was being appended (the append of Chapter 1, 10.2)|Start-up clean-up runs, originals unchanged, records are either the old or the new version with no corruption, export resumes. The half-written tail of the stream is set aside to the quarantine location and is not reported as a broken record|T-L1-03|
|T-L1-15|What leaves the device|Chapter 1 14.2 item 3, 4.2|Run all sequences against the local HTTP server|Requests received by the local server are within the table of Chapter 1 4.2 (only hashes to TSA, only registered URLs for repost pages, no Cookie or Referer)|T-L1-03, 05, 07|
|T-L1-16|Freshness of generated files and fixture coverage|Overall Implementation Design 5|—|`bindings_up_to_date`; a fixture for every command|—|
|T-L1-17|Secrets and personal information do not appear in the logs|Chapter 1 10.4 “not written”, Chapter 13 3.1 T-14|Run all sequences with the markers of D-10 in their inputs|At the end of each sequence, search `logs/` in the record location with core-common's `logging::find_in_logs`; no marker is found. For photo locations only the file name appears|T-L1-02, 03, 05, 08|

## 2. L2 shell commands (app-tauri `tests/ipc.rs`; environments E-1, E-2)

|No.|Objective|Coverage items|Inputs|Expected results and judgement|
|---|---|---|---|---|
|T-L2-01|Command gate|Command groups B-280 to B-293 × 8 states (Overall Implementation Design 3)|An `App` in each state and every command|Allowed or refused as in the ui.md table (INP-019 number)|
|T-L2-02|Failure form|Overall Implementation Design 5.3|Failing commands|Delivered as `{number, args}`|
|T-L2-03|Notifications|The seven kinds of B-294|Operations that raise notifications|Delivered with `kind`|

## 3. L3 screens (ui vitest; environments E-1, E-2; data D-5)

|No.|Objective|Coverage items|Expected results and judgement|
|---|---|---|---|
|T-L3-01|Transitions|Table of Chapter 10 3.2; `screens.json` of 3|Every row of the table agrees with `can_open`. The row "any screen → G-22" is checked by the help mark appearing operable in the navigation even before the first-run input and in the verify-only state (2026-12-15)|
|T-L3-02|Wording|Chapter 10 5; i18n in three languages|Keys are present in all three languages and the plain-language check (P-10) passes|
|T-L3-03|Automated accessibility check|Chapter 10 2.7 (rules judgeable in jsdom. To the default axe rules are added the experimental rules that map to A or AA and work in jsdom: `css-orientation-lock`, `p-as-heading`, `table-fake-caption`. 2.5.3 Label in Name is compared by the definition in the W3C Understanding 2.5.3, because the axe rule does not work in jsdom)|axe reports 0 violations on 25 screens and there are 0 label-in-name misses. That the added rules work in jsdom is confirmed on small documents that violate them on purpose (2026-12-15)|
|T-L3-04|Colour contrast|Chapter 10 2.3, 2.7|All combinations meet 7:1 and 3:1|
|T-L3-05|Screens render with generated types|Overall Implementation Design 5.7|Every screen mounts with fixtures with zero unhandled errors (exit code)|
|T-L3-06|Language attributes|Chapter 10 2.7 (language) and 5 (glyph forms)|In each of the three screen languages, the `lang` of the root element and of html is the BCP 47 value. On 25 screens in three languages, every rendered `lang` is ja, zh-Hans or en, and the language names in their own language (日本語, 简体中文, English) are inside the `lang` of that language (2026-12-15)|
|T-L3-07|Focus order|Chapter 10 2.7 (focus)|The generated per-screen focus order `dev/generated/focus-order.json` is the same as the current rendering of the screens, and there is no positive tabindex (the focus order is the DOM order) (2026-12-15)|
|T-L3-08|How selected states look|Chapter 10 2.7 (not relying on color alone, OS support)|Operable elements that switch a selected-state class carry an ARIA state (pressed, current, selected, checked) on the same element. The forced-colors section shows that state with an outline in the system highlight color (Highlight), and the focus outline comes after it and wins. The selection in the layer list is a left bar and bold text, and the lock toggle shows its state by the shape of the mark (closed lock, open lock). Match levels, case statuses and original-file states are shown with marks whose shapes differ within each family plus text, and the screens that show the marks have a legend (the marks are provisional shapes until the lead developer draws them) (2026-12-15)|
|T-L3-09|CSS sizes of operable elements|Chapter 10 2.7 (target size)|In each screen's source, no style rule that applies to a class or element name used on an operable element sets a width, height, minimum width or minimum height below 44 pixels (pseudo-elements and marks wrapped in labels excepted). This also covers components in states the e2e flows do not draw (2026-12-15)|
|T-L3-10|Containers of status messages|Chapter 10 2.7 (status messages; WCAG 4.1.3)|In the source of the screens, only the two announcers of App carry live region attributes (role=status, role=alert, aria-live), and neither is inside a conditional block. `use:announce` on a message element copies its text (without aria-hidden parts) into the announcer when it appears and when its content changes, and empties the announcer first when the same text repeats (2026-12-15)|

## 4. L4 end to end (ui/e2e; WebdriverIO; environments E-1 (xvfb), E-2, E-5; data D-1, D-6; target is the built distributable)

|No.|Objective (flow of Chapter 10 2.4)|Coverage items|Procedure outline|Expected results and judgement|
|---|---|---|---|---|
|T-L4-01|First-run input and posting the notice|G-01 to G-04; the passphrase prompt on Linux|Language, consent, input, create, copy the notice code|Arrives at G-07; identity and chain exist in the data location|
|T-L4-02|Image editing|G-25 (edit template, edit session)|Add a layer, move, save, history|Save state shows "saved"; the template version increases|
|T-L4-03|Export|G-08 to G-11, G-13|10 photographs, SNS and delivery, timestamps left pending. The output is handed to G-13 as a window drop event (`tauri://drag-drop`) (Chapter 10, 8)|Output folder and identification-number list; G-13 verifies an output showing the notice code and "valid" (Chapter 1 14.2 item 4); pending count|
|T-L4-04|Repost registration|G-14 to G-16, G-17|Repost page on the local HTTP server, screenshot|A case on G-16, evidence list, guidance text on G-17|
|T-L4-05|Tamper detection|Chapter 1 14.2 item 4|An output with one pixel changed into G-13|Verification reports tampering|
|T-L4-06|Hand-off from the extension (Chapter 6 2.2.2)|Deep link in the second start's arguments, the banner notice, G-14|Pass a record placed directly in Downloads (outside the default watch) with `c2pa4cosplayer://import?path=`|“Open” on the banner fills the record and the URL of the recorded page into G-14 (2026-12-11)|
|T-L4-07|Erasing this device's records (Chapter 9 2.3 steps 4 and 5)|G-20, the erase confirmation dialog|Erase after placing a non-writable folder under the data location (Linux; not run as root, which can erase a non-writable folder too)|The shell process stays, and the window shows only the list and the exit button, without the navigation. Everything erasable is gone and only the non-writable folder remains. Pressing the button ends the process, and nothing new is written in the data location (2026-12-13)|
|T-L4-08|Target size (Chapter 10 2.7)|All 25 screens (in three languages; Test Design Document 04 “L4 language”): the screens that T-L4-01 to 07 open, and the screens opened by a flow for the screens no other flow passes (the notices on G-07, the navigation, the buttons in the rows of G-20). G-24 is opened by dropping a generated image carrying a watermark with an unknown number onto G-13. Components in the component list (Chapter 10 2.6) that are drawn only while open are measured while open: the passphrase dialog at start-up, the confirmation dialog for recording the page (G-14), the notice band (G-07), the export progress (G-11), and the erase confirmation dialog (G-20; only on Linux and not as root, like T-L4-07)|Each time a screen is awaited, measure the rectangles of the visible, operable elements in the real WebView (an element wrapped in a label is measured by the label's rectangle; links inside sentences, hidden elements, disabled elements and blocks on the canvas whose shape and size carry meaning (marked `data-target-exception`) are not measured; the exceptions of WCAG 2.5.5)|Nothing is smaller than 44×44 CSS pixels. At the end of each flow, the misses on all screens of that flow are listed together (2026-12-15)|
|T-L4-09|Targets are not covered (Chapter 10 2.7)|In the flow of T-L4-03, the photo tools shown when one photo is selected on G-09, and the “Move the view” row below the enlarged canvas|Bring each target into view and look at the topmost element at its center point (`elementFromPoint`) in the real WebView|The topmost element is the target, something inside it, or the label that wraps it. Misses are listed at the end of the flow together with T-L4-08 (2026-12-15)|
|T-L4-10|Focus of the confirmation dialog (Chapter 10 2.6, 2.7)|The confirmation dialog for erasing on G-20 in the flow of T-L4-07|Click the body text of the dialog (the focus moves to the body), send Shift+Tab with WebDriver key actions, and look at the focused element in the real WebView|The focus is inside the dialog (`role="dialog"`) (2026-12-15)|
|T-L4-11|Lost text (Chapter 10 2.5, 2.7; WCAG 1.4.4, 1.4.12)|The same 25 screens as T-L4-08|Each time a screen is awaited, and at the places where T-L4-08 measures while components are open (including G-16, which is reached without `waitScreen`), set `--scale` on the root to 2 for a moment and measure (one screenshot at 2.0x per screen), then return to 1.0 and apply the text spacing of WCAG 1.4.12 (line height 1.5, 2em after paragraphs, letter spacing 0.12em, word spacing 0.16em) with a temporary style and measure. Text cut by an ellipsis, text cut by a box whose overflow is hidden or clip, and text that overflows a box's height are counted on the innermost element (hidden text for screen readers and the canvas are excluded)|No text is lost. Misses are listed at the end of the flow together with T-L4-08 (2026-12-15)|
|T-L4-12|Reflow in the minimum window (Chapter 10 3.1, 2.7 “Reflow”; WCAG 1.4.10)|The same 25 screens as T-L4-08 (all flows and measurements run in the minimum window)|At startup (flow 1 included), set the inside of the window to 1024×700 with WebDriver and confirm that the measurement catches a box placed on purpose to overflow sideways; then, each time a screen is awaited and at the places where T-L4-08 measures while components are open, measure horizontal overflow (scroll width larger than client width) of the page root and of every box that can move sideways (computed overflow-x is auto or scroll; input fields excluded). Drivers that cannot change the window do not run it and leave a GitHub notice annotation (on Linux, failing to change it stops the run)|There is no horizontal overflow (the photo canvas has overflow hidden, and moving the photo view in two directions happens inside the canvas, so it is not counted; Chapter 13 H-41). Misses are listed at the end of the flow (2026-12-15)|
|T-L4-13|Keyboard reach of boxes that scroll (Chapter 10 2.7 “Keyboard”; WCAG 2.1.1)|All 25 screens and open components as in T-L4-08 (three languages)|Each time a screen is awaited and at the places where T-L4-08 measures while components are open, collect the boxes that scroll (computed overflow-x or overflow-y is auto or scroll) whose content is larger than the box, and check that each has a tabindex attribute of 0 or more or contains an element that receives focus (a with href, an enabled button, input, select or textarea, or an element with tabindex 0 or more). This does not depend on the engine's default (scrollers that Chromium makes focusable). That the measurement works is confirmed at startup with the box placed on purpose to overflow|No box that scrolls is out of keyboard reach. Misses are listed at the end of the flow (2026-12-15)|

## 5. L5 distributables (CI build, dist and pixels jobs; environments E-2, E-3)

|No.|Objective|Inputs|Expected results and judgement|
|---|---|---|---|
|T-L5-01|Contents|Built distributables (three OSes)|Every item of the table in Overall Implementation Design 7.1 is present and its SHA-256 matches the asset inventory|
|T-L5-02|Size|Same|300 MB or less per OS (Chapter 9 2.1)|
|T-L5-03|AppImage start-up|Fresh Ubuntu 22.04 and 24.04 containers (no FUSE)|Starts and shows G-01 (T-L4-01 on this distributable)|
|T-L5-04|macOS minimum|Dynamic libraries inside the DMG|`minos` is at or below the application minimum (Chapter 11 8.2)|
|T-L5-05|Signing|Distributables|Windows signature and macOS notarization present (listed red while credentials are missing)|
|T-L5-06|Pixel differences across three OSes|The same session exported on three OSes (identification numbers aligned by the test seed)|The tolerance of Chapter 1 14.2 item 5 (maximum channel difference 2, pixels differing by more than 1 at most 0.1%). The maximum difference and the number of pixels over it are recorded. The watermark of the delivery output is readable on each OS and equals the number in the manifest|
|T-L5-07|Reproducible build|Two builds in separate environments|SHA-256 of the contents with signatures removed matches (Chapter 9 3.2)|
|T-L5-08|SBOM, attestation, licence list|Release artefacts|SBOM, cargo-auditable embedding, attestations and the licence list are present and linked to the asset inventory (Chapter 11 6, Chapter 9 6.2)|

## 6. L6 acceptance and performance (real machines; environments E-4, E-7; records in Chapter 5)

|No.|Objective|Procedure outline|Judgement|Basis|
|---|---|---|---|---|
|T-L6-01|Fresh install|Install the distributable on a fresh minimum-OS environment|Starts and shows G-01. Warnings look as in the README images|Chapter 9 6.1 item 5 ①, 2.1|
|T-L6-02|Update from the previous version|Install the previous version; replace on close|Starts with the new version and reads the records|Same ②, 4.1|
|T-L6-03|Record format migration|A version whose `schema` version increased|`migration-backup/` is created and verification passes; failure opens read-only|Same ③, 4.4|
|T-L6-04|Start-up and export|Start, export one photograph, verify on G-13|Operable within 10 seconds (T-P-01); verification passes|Same ④; Chapter 1 14.1|
|T-L6-05|Screen readers|All operations on all screens with the standard screen reader of each of the three OSes|Success criteria of Chapter 10 2.7 (T-A-01)|Chapter 10 2.4|
|T-L6-06|Items to confirm at the first build|The 7 rows of Chapter 13 5.2|Judgement per row (distributable size, licences, `minos`, start-up without FUSE, detection of launching from the DMG, size of bundled components, WKWebView data location)|Chapter 13 5.2|
|T-L6-07|Items to confirm before publishing|The 6 rows of Chapter 13 5.4 (survival on posting sites and Cloud, recompression, reachability from mainland China, Weibo limit, pixiv venue)|Claude prepares test images and procedures; NRSD posts and fetches and compares SHA-256 and verification. Results are written into Chapter 3 10.3 and Chapter 8 6.2|Chapter 13 5.4|
|T-L6-08|Real-machine-only checks|Rows marked “To be confirmed on real machines” in the “Results” after Chapter 13 5.1|Judgement per row|Chapter 13 5.1|
|T-L6-09|Keyboard-only operation|On 3 OSes, for each screen, move with Tab and Shift+Tab in the order of the generated focus order (`dev/generated/focus-order.json`), operate each element with Enter or Space (arrow keys for radio groups), and open each confirmation dialog and close it with Esc|Every operation of every screen can be done with the keyboard alone. The focus ring is always visible (2.4.7, 2.4.11, 2.4.13), focus never gets stuck (2.1.2), single-character keys work only while the element has focus (2.1.4), and the editing screen accepts position, size and rotation in number fields (Chapter 4 9.1) (2026-12-15)|Chapter 10 2.7 (focus, keyboard)|
|T-L6-10|Appearance without relying on color|With the color filters of Windows and macOS, go through all screens in grayscale and in the appearance of protanopia, deuteranopia and tritanopia|States, stages, success or failure, selected states and locks can be told apart by marks of different shapes and by text besides color (1.4.1). The presence of the marks and the legend is also checked by the screen test T-L3-08 (2026-12-15)|Chapter 10 2.7 (not relying on color alone)|
|T-L6-11|OS display settings|Go through all screens with the contrast themes of Windows (forced colors), “Increase contrast” of macOS, high contrast of Linux, and the text enlargement of each OS|Text, borders, the focus ring, marks and selected states are visible, and no content or function is lost (2026-12-15)|Chapter 10 2.7 (OS support)|
|T-L6-12|Settings that stop motion|Switch the app's setting for reducing motion and the setting of each OS for reducing motion (animation effects of Windows, “Reduce motion” of macOS, animations of Linux) and go through all screens|The color transition of buttons stops. Nothing moves or blinks by itself (2.3.3, 2.2.2) (2026-12-15)|Chapter 10 2.7 (motion)|
|T-L6-13|Walk-through for error prevention|Open every row of the list of confirmation dialogs (Chapter 10 3.6) by bringing about its situation, and compare the dialog text, the button names and the default button with the table. On every screen with input fields, enter a wrong value in each field and look at the text next to the field. CI (`tools/tests/test_errors.py`) checks that every entry of the error ledger has the “what, safe, next” texts in 3 languages|The dialog texts and buttons match the table, and the default button is not the irreversible side (3.3.4, 3.3.6). Input errors are shown in text next to the field, with how to fix them (3.3.1, 3.3.3) (2026-12-15)|Chapter 10 2.7 (error prevention)|
|T-P-01|Start-up|Up to `Startup::run` (measured at L1) and perceived on real machines (L6)|Within 10 seconds (Chapter 1 14.1). CI red at 15 seconds (DT-1-6)|Chapter 1 14.1|
|T-P-02|SNS export of 500 photographs|D-7|Within 30 minutes. CI red at 45 minutes. Record parallelism and variant|Chapter 1 14.1|
|T-P-03|One photograph|Medium of D-1 (24 megapixels)|Within 10 seconds (Chapter 3 5)|Chapter 3 5; Chapter 1 14.1|
|T-P-04|Thumbnails and auto-placement of 500 photographs|D-7|Estimate of Chapter 4 12.4. Record the time|Chapter 13 5.3|
|T-P-05|Lists and grid|10,000 works; grid of 500 photographs|First display within 2 seconds; scrolling without stutter (real machine)|Chapter 10 3.4|
|T-P-06|5 GB backup|Large D-8|Within 15 minutes|Chapter 8 5.2|
|T-P-07|Session save|Session of 5,000 photographs|Autosave within 2 seconds; load within 2 seconds|Chapter 4 11.3|

- Form of measures (ISO/IEC 25023): name, formula (time = end − start), measured object (count, pixels, size), environment (number in Chapter 4), judgement (guideline and environment multiplier).

## 7. Accessibility (five steps of WCAG-EM 2; Chapter 10 2.7)

|No.|Step|Content|
|---|---|---|
|T-A-01|Scope|WCAG 2.2 level AA (the success criteria in the table of Chapter 10 2.7). Objects are the 25 screens plus confirmation dialogs and notifications (Chapter 10 3.6, 3.7). The public page is P-6's OpenACR|
|T-A-02|Explore and sample|The sample is all screens (25), including states (empty, processing, error)|
|T-A-03|Evaluate|Per success criterion, apply automated (axe; T-L3-03), formula (contrast; T-L3-04), measurement in the real WebView (target size; T-L4-08), manual (keyboard order, name and role, plain language) or screen reader (T-L6-05) according to the "how measured" column of the table in Chapter 10 2.7|
|T-A-04|Report|Results per success criterion are copied into OpenACR (site/src/openacr.yaml). Only confirmed items are marked supports (P-6)|

## 8. Trial (Chapter 10 2.4; preview version; environment E-8; data D-6)

|No.|Judgement|Record|
|---|---|---|
|T-U-01|At least 80% of participants (4 of 5) complete the first-run input and posting the notice without explanation|Number completed, number of participants|
|T-U-02|At least 80% of those who read the Permitted Scope explanation answer correctly "whether a buyer may post it on SNS under the chosen scope"|Number correct, number of participants|
|T-U-03|At least 80% complete a batch export of one folder and one repost registration without explanation|Same|
|T-U-04|At least one participant uses assistive technology|Yes or no|
|T-U-05|Hit rate of auto-placement (Chapter 13 5.5)|Record the rate and compare with the estimate of Chapter 4 7.2|

- Screens and flows outside the judgement are received as revisions of the specification, and the owning block's steps are rolled back (Chapter 1 5). No personal information of participants is recorded.

## 9. Operations (S-13 to S-15; app-operator tests, tools/tests, real machines)

|No.|Objective|Expected results and judgement|
|---|---|---|
|T-O-01|Publishing reference information (S-13)|Each stage from sources to package to signing to publication passes with the tools, and the application's `refresh` fetches the new version (linked with T-L1-07). Hardware-token signing and attestation on a real machine|
|T-O-02|Release (S-14)|Each stage from CI artefacts to signing on the operator PC to USB to publication to mirror to README. `verify-hashes`, `usb-verify` and `readme_dist.py --verify-sums` pass|
|T-O-03|Faulty version and key incidents (S-15)|Each of the four stages of Chapter 9 6.5 and each branch of Chapter 1 18.3 is run once with subcommands, and the application does not fetch old versions or forged packages|
