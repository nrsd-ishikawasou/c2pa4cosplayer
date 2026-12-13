# Test Design Document Chapter 4: Environment and Data

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [04_Test Design_Environment and Data.docx](04_Test%20Design_Environment%20and%20Data.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of this document

- Bundles the test data requirements (8.5) and the test environment requirements (8.6) of ISO/IEC/IEEE 29119-3:2021. For each environment item it states what it is used for, who provides it, and what happens when it is absent.

## 1. Test environments

|No.|Environment|Levels|Provided by|When absent|
|---|---|---|---|---|
|E-1|Development machine (Linux, x86-64-v3, webkit2gtk-4.1, gtk3, WebKitWebDriver, xvfb; installed 2026-10-11. Upgraded to Ubuntu 26.04.1 on 2026-12-12, where the package for WebKitWebDriver changed from webkit2gtk-driver (24.04) to webkitgtk-webdriver)|L0 to L5 (Linux part)|NRSD (installation), Claude (cargo and npm tools)|The CI Linux (E-2) substitutes|
|E-2|CI Linux (the jobs test, pdf, and pixels on the ubuntu-latest runner; shell, e2e, build, reproducible, and dist in the Ubuntu 22.04 container; the container follows Chapter 11 8.2 "build on the minimum OS")|L0 to L5|P-10 workflows|—|
|E-3|CI Windows and macOS runners|L5 (distributables, pixel differences)|P-10|Cannot be built on this machine; CI only|
|E-4|Fresh virtual machines with the minimum OS (the OSes are listed in Chapter 9 6.1 item 5)|L6|NRSD (estimate in Chapter 13 5.6)|L6 cannot run. Plan WP-12|
|E-5|Local HTTP server inside the tests (stands in for repost pages, RDAP and TSA)|L1, L4|Test code (the existing form in core-case and core-sign)|—|
|E-6|Bundled models (TrustMark Q, u2netp) and the ONNX runtime (`tools/fetch_onnxruntime.sh`)|L0 (core-mark, core-work), L1, L4|Claude (tool)|Tests without models are separated with `with_models: false`|
|E-7|Screen readers on the three OSes (Narrator, VoiceOver, Orca)|L6 accessibility|NRSD|Automated checks (axe) alone see only part of the success criteria (Chapter 3 7)|
|E-8|Trial participants (Chapter 10 2.4; five or more, at least one using assistive technology)|L6 trial|NRSD|The official version is not released (order of Chapter 9 5.1)|
|E-9|Network (TSA, public page, mirror, DHT, relay)|L6 only (reachability of iroh in Chapter 13 5.1; mainland China in 5.4)|NRSD (real machines)|L0 to L5 never go to the network (E-5 substitutes)|
|E-10|General tools (`openssl` of OpenSSL 3, Node's WebCrypto and odrl-validator and jsonld (the tools/odrl-check package; versions pinned), Python 3 with PyJWT (including `cryptography`), py-wacz (`wacz`), warcio, bagit, and Pillow (ImageCms, that is, LittleCMS 2), reuse)|L1 (the timestamp and ERS steps of the verification guide in the evidence bundle, the JWS of records, the two signatures and the package of a WACZ, the WARC, the BagIt of the evidence bundle, the ODRL of `00_RIGHTS.json`, the color conversion to a display's ICC, the REUSE check)|CI: the pip of the test job (versions pinned), `npm --prefix tools/odrl-check ci`, and the OpenSSL and Node of the runner (P-10); development machine: NRSD (installation; the Python tools go in one venv, whose Python is given with `NRSD_TOOLS_PYTHON`, and the location of reuse is given with `REUSE_BIN`)|Those tests turn red (not skipped, so that the tests keep the “check with general tools” of Chapter 13 5.1)|

- Environment record: the L6 records (Chapter 5) state the machine name, OS version and application version of E-4 and E-7.
- Isolation of L4: the end-to-end tests move the record locations (the XDG folders and the runtime directory `XDG_RUNTIME_DIR` on Linux) and the User's Downloads to a per-test location, and on Linux run the shell on a private session D-Bus (`dbus-daemon --session`), so that they do not touch the development machine user's keystore (Secret Service), file associations or single-instance peer (2026-12-11. The end-to-end tests of 2026-10-12 left keys in the development machine's keystore, and later tests stopped at “previous keys remain” (AUT-012)). Since the OS user verification (Chapter 2 7.4) needs the User's password and is checked on real machines in L6 (T-L6-08), L4 places `device.identity.os_auth` as false in the settings record (`settings.json`) of the test location before the first start (the same value as the L1 build; turning it off from the screen requires the verification). The same record sets the screen language (`device.display.language`) to `ja`, because the tests use Japanese text (the notice bar text and the confirmation word for wiping) and the screens must be the same regardless of the machine's language (the CI machines use English) (2026-12-13; on an English machine flow 5 could not find the notice bar; L3 checks the English texts). The Windows shell decides its record location by the Known Folder and does not read environment variables, so it cannot be moved to a test location. L4 on Windows runs only on disposable CI machines: it first empties the real location the shell reads (the identifier's folder under LOCALAPPDATA) and places the same settings record there. On Windows machines that are not CI it does not start (so as not to touch the development machine user's records; 2026-12-13).
- Cleanup of L1 working locations: the tests of each block and of the refbuild tool create their working locations in the OS temporary location with the prefix `c2pa4cosplayer-<name>`, and when the process first creates one, they remove the folders with the same prefix that are older than one hour (the previous run's are kept so that failed tests can be examined; the same idea as pytest's `tmp_path`, which keeps the last 3 runs). Files and symbolic links are not removed (their names may coincide with files that the product puts in the temporary location, for example the zip of imported reference information).
- The L1 trash: the path that moves the evidence of a withdrawn case to the OS trash (Chapter 6, 7) moves it, in tests, to a folder inside the test location (by replacing `TrashBin` in core-case; app-client through `trash` of `OsBridge`). It does not rely on rewriting the environment variable `XDG_DATA_HOME` (a process-wide value that races with tests running in parallel). Until 2026-12-12, the L1 tests of app-client put evidence folders into the user's real trash.

## 2. Test data

|No.|Data|How made or sourced|Levels|Limits and notes|
|---|---|---|---|---|
|D-1|Test photographs (JPEG, PNG, TIFF, WebP; small (hundreds of pixels), medium (24 megapixels), large (100 megapixels, 200 MB), 16-bit, CMYK, corrupted, with an existing C2PA signature)|Generated by test code (the image crate). Those with an existing C2PA signature come from D-2 and from our own outputs (the four formats of the core-identity tests)|L0, L1, L4, L5, performance|One file each inside and outside the limits of Chapter 3 2. Generated files are not committed (large)|
|D-2|C2PA public test files (good and bad from c2pa-org/public-testfiles)|A fetch tool (`tools/`) places the files of the matching version (the version that corresponds to the c2pa-rs version in use, per Chapter 11, 4.1 “Rust components”) with SHA-256. Not committed|L0 (core-sign verification), L4 (G-13), P-6 (the verify page)|Follow the context in the README of each version. Names follow `<supplier>-<YYYYMMDD>-<description>.<extension>`|
|D-3|Inputs that trigger each event of the error ledger dev/errors.yaml (125 rows as of 2026-10-11)|Made per row from its "condition". The `test` field of the row is that test|L0, L1|Ledger-to-test-name agreement is `tools/tests/test_errors.py` (P-13)|
|D-4|Test vectors of the record JSON Schemas and of notice codes (dev/schemas/vectors; notice codes are in `notice-code.json`, including the row of the sample value of Chapter 2 2.4)|P-13|L0 (core-store; core-common for every notice-code entry), P-6|Also published on the public page (Chapter 1 8.3)|
|D-5|Fixtures (sample returns per command, dev/generated/fixtures)|Written by the L1 tests. Volatile fields are fixed values|L3|Samples of shape. Meaning of values is checked by L1 and L4|
|D-6|Trial work set (50 photographs, 3 templates, one local repost page as an example)|Prepared by Claude and handed over with the preview version|L6 trial|Participants' own photographs are not used (personal information)|
|D-7|Export set of 500 photographs (24-megapixel JPEG × 500)|Generated by the performance test code|Performance|CI checks the time limit (Chapter 3 6)|
|D-8|Backups (full, differential, corrupted, made by a newer version)|core-backup tests and L1 (S-08)|L0, L1, L6 (migration)|—|
|D-9|Reference information packages (bundled initial version, newer version, with corrections, expired, forged signature)|core-ref tests and app-operator `build`|L0, L1, L6|The genuine initial version needs NRSD's key (P-8)|
|D-10|Log markers (fixed strings, distinct from everything else, put into the passphrase, the recovery key, the handle name, the query part of notice account URLs, the content of evidence, and the folder name of photo locations)|Common input of L1 (app-client `tests/`)|L1 (T-L1-17)|The markers are kept in the test code; no real secrets are used|

- Retention: generated data is created and discarded per run. Only small samples (D-4, D-5, public test vectors) are kept in Git. No data containing personal information is held.
