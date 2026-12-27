# Basic Design Document Chapter 11: Development Base

Anti-Repost Tool for Cosplay Photos  Edition 1 (Draft)  2026-09-29 · Ishikawa Sou  
Nagareyama Software Development Co., Ltd. (NRSD)  
Word version: [11_Basic Design_Development Base.docx](11_Basic%20Design_Development%20Base.docx)

<sub>© 2026 Nagareyama Software Development Co., Ltd. (NRSD), Lead Developer: Ishikawa Sou (石川宗). Copyright in this document belongs to Nagareyama Software Development Co., Ltd. (NRSD). Rights in the third-party standards, software, commentaries on laws, and other materials referred to in this document belong to their respective holders. This is a translation of the Japanese original; where they differ, the Japanese original prevails.</sub>

---

## Position of This Document

- Details Chapter 11 of the Outline Design Document. This chapter sets the framework for screens and processing, the list of components (dependencies) and the policy on them, the repository structure, build and continuous integration (CI), the software bill of materials (SBOM) and provenance attestations, coding conventions, versioning, preparation for when a component's maintenance stops, and NRSD's license (decided as Apache-2.0).
- This chapter is based on the study memo “Study of Chapter 11 Development Base” (NRSD's internal record of study, not distributed with this document; the facts underlying the design are written with their sources in each section of this document). The third draft revised the minimum OS and CPU supported by the ONNX runtime, how the ONNX runtime is obtained, and how c2pa-rs's cryptography implementation is chosen, to fit the facts researched (the second-round section of the study memo).
- The decisions received are as in the following table. The texts of the Design Plan's decisions, items to be investigated, and open items are per Chapter 13, 1.2 “Mapping from Design Plan decisions to the Outline Design Document and basic design” and the destination table of the Outline Design Document (not reproduced in this chapter; only the numbers and the omissions found in the item breakdown are listed).

|Number|Type|Content|
|---|---|---|
|A-11|Omission found in the item breakdown|Font licenses|
|A-18|Omission found in the item breakdown|Export controls on software containing cryptography (handled by Legal)|

## 1. List of Design Decisions

|Number|Decision|Reason|Rejected alternatives|
|---|---|---|---|
|DD-11-1|The Client App and operator tool are built with Tauri 2. Screens in HTML, CSS, and TypeScript; processing in Rust|Meets the conditions of Design Plan 6.2 “Development Base” (three OSes, freedom of look, image processing, C2PA, watermark, and hash, self-update) (2). Uses the OS's WebView, so distributables are small|Electron (bundles Chromium and Node.js; large distributables). Qt (requires judgment on freedom of look and on LGPL/commercial licensing). Flutter (C2PA and watermark components would need to be called separately from Rust)|
|DD-11-2|C2PA uses c2pa-rs (crate name c2pa)|The public SDK of the Content Authenticity Initiative (CAI) (c2pa-rs README: “part of the Content Authenticity Initiative open-source SDK”). The core of c2pa-python|Calling c2pa-python as a separate process (requires bundling Python)|
|DD-11-3|The invisible watermark uses TrustMark's Rust crate (trustmark) and the ONNX runtime (ort). Variant Q is the default, with P or C as candidates decided by measurement (Chapter 3, DD-3-2“The watermark is TrustMark and carries the identification number”)|A C2PA-approved watermark (Q, C, P). MIT. The Rust version supports embedding and reading|Bundling the Python version (large distributables with PyTorch)|
|DD-11-4|PDQ uses pdqhash (pure Rust, Apache-2.0), adopted after confirming agreement with the test values of the original reference implementation. If they do not agree, switch to pdq-rs (wrapping the original C++). Result of the check on 2026-10-02: the hash follows the same algorithm as the original, but the quality value does not agree (1 versus 100), so pdq-rs was adopted (building needs a C++ compiler and libclang)|Pure Rust is easy to build|Wrapping C++ from the start (build effort on three OSes)|
|DD-11-5|Images are read and written with the image crate. Supported formats: JPEG, PNG, TIFF, WebP. Pixels of HEIC and RAW are not read (for Originals such as RAW, only the SHA-256 fingerprint is recorded)|Decoding HEIC carries a heavy burden of patents and components. Pixels are not needed to prove possession of the Original (the file's fingerprint suffices)|Bundling libheif and libraw|
|DD-11-6|Keys are kept in the OS keystore (Credential Manager / DPAPI on Windows, Keychain on macOS, Secret Service on Linux) via the keyring crate|Fits C2PA's Level 1 requirements (stored encrypted, using the OS keystore) (Research Materials “C2PA Certificates and Identity”)|App-specific encrypted files|
|DD-11-7|Communication uses reqwest (TLS by rustls), limited to the parties and limits of Chapter 1, 4.2 “Communication with the outside”|Limits outbound sending (quality goal 3 of Chapter 1). rustls avoids differences between OS TLS implementations|Using the OS's TLS (behavior differs across three OSes)|
|DD-11-8|Internationalization uses screen text files (JSON in ICU MessageFormat)|Languages can be added later to Japanese, Chinese, and English (Design Plan D-9-8“The display languages are Japanese, Chinese, and English, with others added on request”)|—|
|DD-11-9|Licenses of third-party components are listed, collected automatically per release, and bundled (cargo-about for Rust, from the dependencies of the shell (`app-tauri`) that builds the distributed executable; npm dependencies for screens)|Design Plan Chapter 17 “Third-Party Rights and Licenses”, R-9-5-1|A manual list|
|DD-11-10|The screen framework is Vite, TypeScript, and Svelte 5|The screen is one window and state management is simple. Svelte converts screen components to JavaScript at build time, and the runtime is small|React (many components; heavy for this scale). Vue (comparable; no deciding factor). Fitting a commissioned designer (there is no designer to commission; Chapter 10, DD-10-2“Design is done and judged by NRSD's Lead Developer”)|
|DD-11-11|Dependencies are limited to permitted licenses and official registries (crates.io, npm), and checked every time in CI with cargo-deny and npm audit|Keeps room for NRSD's licensing decision (no GPL family). Limiting sources prevents tampered components from getting in|Checking by hand|
|DD-11-12|For each release, an SBOM (CycloneDX) accompanies the distributables, the dependency list is embedded in executables (cargo-auditable), and provenance attestations (GitHub artifact attestations) are attached|When a vulnerability is published, anyone can check which versions contain it. It can be confirmed that distributables were built from the public source|Not making an SBOM|
|DD-11-13|The update signing key and the reference-information signing key are not placed in CI. Only code signing credentials (only when used) are placed in CI secrets. Of the TUF role keys, root and targets are in the same location as these two keys (offline); snapshot and timestamp, as keys that cannot forge content, are placed in a CI environment `tuf-online` separate from the release environment (usable only by the periodic run and the snapshot update after a release), and the re-signing of timestamp and snapshot (every 3 days; half of the 7-day expiry; Chapter 9, 4.3) and their placement in `tuf/` on the public page and the mirror are done by that periodic run (the division recommended by TUF specification 5.1 “Key management and migration”: timestamp and snapshot as online keys, root and targets as offline keys. The same as the TUF operation of PyPI (Warehouse) and Sigstore. Chapter 9, 4.3)|Even if CI is taken over, fake updates and reference information cannot be distributed (threat T-8“Stealing NRSD's keys” of Chapter 1, 18.3)|Doing all signing in CI|
|DD-11-14|The ONNX runtime shared library is extracted from the archive of the official release of microsoft/onnxruntime (GitHub Releases). The version is the last release of the 1.23 series among the versions that the ort pinned by trustmark can load (its matching version or later): 1.23 or later, which does not destroy the environment at process exit; up to 1.28, which has no POSIX telemetry; and the series that does not raise the macOS minimum to 14. It is now 1.23.2 (changed from 1.22.0 on 2026-12-13; the reasons are in the bullets under 3.1). The SHA-256 of the archive and of the library are recorded in the asset inventory (the asset annotations in `REUSE.toml`; 6), and `tools/fetch_onnxruntime.sh` verifies against those values and places it under `assets/runtime/<target triple>/` (not in Git) (2026-10-03; checked in the archive contents that pyke's prebuilt components, ort-sys's default source, contain only a static library and no shared library for dynamic loading). The SHA-256 of the obtained components is kept in the release record and SBOM, and the minimum OS version of the bundled components (`minos` on macOS) is checked in CI. At every start the app checks the SHA-256 of the bundled ONNX runtime and models against embedded values, and if they do not match it stops as an anomaly detection (2026-09-30, NRSD's requirement). The macOS distributable re-signs the runtime with the same identity as the main executable (Developer ID, the self-signed certificate, or ad hoc; Chapter 9, 3.1), so its SHA-256 differs from the original. Therefore, for the runtime only, when the SHA-256 does not match, the app checks the SHA-256 of the content without the signature area against the value in the asset inventory (`nrsd-sha256-content`) and passes it if they match. The content is the Mach-O file with the dataoff and datasize of LC_CODE_SIGNATURE and the vmsize and filesize of __LINKEDIT set to 0, cut before the signature area, without the trailing zeros (the padding before the signature); it leaves out only what re-signing (cctools' codesign_allocate) changes. For the Developer ID build, the OS's library validation checks the signature itself at loading (revised on 2026-12-27; before, the check required the main executable's Hardened Runtime and Team ID, so macOS builds without credentials failed it and the watermark did not work)|Building the ONNX runtime from source is a lot of effort on three OSes. The official release is distributed at a fixed URL per version, and later fetches can be checked against the SHA-256 recorded at first fetch|Building the ONNX runtime from source every time (build time and effort; kept as a preparation for when maintenance stops; 12)|
|DD-11-15|c2pa-rs is used with default features off, using only the Rust cryptography implementation (`rust_native_crypto`) and the reqwest implementation for communication. OpenSSL is not brought in|c2pa-rs's defaults include OpenSSL and several HTTP implementations (c2pa-rs's Cargo.toml). Communication is aligned on reqwest and rustls (DD-11-7“Networking uses reqwest and rustls, with limited destinations and caps”), avoiding building C components and OpenSSL differences per OS|Using the default features as is (requires bundling OpenSSL)|

## 2. Basis for Selection (Conditions of Design Plan 6.2)

|Condition (Design Plan 6.2 “Development Base”)|How Tauri 2 meets it|
|---|---|
|Runs on three OSes|Runs on Windows (WebView2), macOS (WKWebView), and Linux (webkit2gtk 4.1) (Tauri's official prerequisites guide)|
|The look can be made freely|Screens are made with HTML and CSS (Chapter 10)|
|Image editing is easy to handle|Drawing is done in Rust, and screens only handle display (Chapter 1, DD-1-8“The screen handles only display and input; processing happens in the Rust core”, Chapter 4, DD-4-5“Text shaping and rendering use the same Rust mechanism for preview and export”)|
|Can handle C2PA signatures, invisible watermarks, and matching hashes|c2pa-rs, trustmark, and pdq-rs are used directly from Rust|
|Has or can incorporate a self-update mechanism|Tauri's update mechanism (verification of update signatures cannot be disabled; Chapter 9)|

- The comparison of distributable sizes (Electron bundles Chromium and Node.js at 80 to 150 MB, Tauri under 10 MB) comes from third-party articles and is not an official figure. The size of the System's distributables is determined by fonts and models (4.3 “Assets”).

## 3. Development Environment and Versions

|Item|Version / content|
|---|---|
|Rust|The stable release, pinned to a specific version in `rust-toolchain.toml` and raised every 3 months (initial value). The c2pa crate requires Rust 1.96.0 or later (c2pa-rs README). trustmark requires 1.88 or later. MSVC Rust on Windows|
|Windows build prerequisites|Microsoft C++ Build Tools, WebView2 (Tauri's official prerequisites)|
|macOS build prerequisites|Xcode|
|Linux build prerequisites|webkit2gtk 4.1 and development packages. Built on Ubuntu 22.04 (to make glibc 2.35 the minimum; 3.1)|
|Screens|Node.js long-term support version, Vite, TypeScript, Svelte 5. Dependencies pinned with package-lock|

### 3.1 Minimum supported OS versions

|OS|Minimum|CPU|Basis|
|---|---|---|---|
|Windows|Windows 10|x86_64 supporting x86-64-v2 (with SSE4.2, POPCNT and so on: for Intel, Core and the like from Nehalem (2008), and Atom, Pentium and Celeron from Silvermont (2013); for AMD, Bulldozer (2011) and later and Jaguar (2013) and later)|Support of TrustMark's Rust version (Research Materials “Technical Elements of Signing”, Section 2). The bundled ONNX Runtime (DD-11-14) is officially built without assuming AVX, and MLAS dispatches by CPUID. In CI, watermark embedding and reading were confirmed on a CPU without AVX (qemu's Westmere; the x86-64-v2 level) (2026-12-17). CPUs without x86-64-v2 have not been confirmed, so they are not supported, and this is checked and shown at start|
|macOS|macOS 13.4 or later (`minos` of the bundled ONNX runtime 1.23.2 (DD-11-14); checked with LC_BUILD_VERSION of the official dylib on 2026-12-13. The previously bundled 1.22.0 was 13.3; 1.24 and later are 14.0)|Apple CPUs only|The ONNX runtime stopped distributing for Intel macOS from 1.24. ort dropped Intel macOS in 2.0.0-rc.11 and raised the macOS minimum to 13.4. The components of ONNX runtime 1.27.1 are built with macOS 14.0 as the minimum (ort's guide, onnxruntime issues, other users' reports)|
|Linux|glibc 2.35 or later (Ubuntu 22.04 or later, Debian 12 or later), libstdc++ 12 or later|x86_64 supporting x86-64-v2|TrustMark's Rust version README, the confirmation of the bundled ONNX Runtime (same as the Windows row)|

- The README of TrustMark's Rust version says macOS 10.15 or later, which conflicts with the guide of the ort it depends on (raised the macOS minimum to 13.4 and dropped Intel macOS). The guide of the depended-on component is adopted.
- Macs with Intel CPUs are not supported (14 “Gaps Declared in This Chapter”). The 1.23 series bundled now also has a component for Intel macOS, but it is not distributed from 1.24 and ort also dropped it in 2.0.0-rc.11, so support would be removed at the next update of the bundled runtime. Rather than supporting it and then removing it, Intel Macs are excluded from the start.
- The bundled ONNX runtime was changed from 1.22.0 to 1.23.2 (2026-12-13). ort 2.0.0-rc.10 keeps the environment in a Rust static and never releases it, so with the 1.22 series the environment is destroyed by the C++ static destructors at process exit, which take a logging lock that has already been destroyed, and on macOS the process aborts (on the CI macOS, a test executable got SIGABRT after passing all of its tests; onnxruntime issues #24579 and #25038, ort issue #409). The app itself aborts in the same way at every exit after the start-up check has loaded the ONNX runtime. ONNX runtime 1.23.0 changed it so that an environment still unreleased when the process ends is not destroyed (microsoft/onnxruntime PR #24891). The POSIX telemetry added in 1.29 has reports of crashes and hangs at exit on macOS (issues #33251, #33923 and #33929), so an earlier version is used. ort 2.0.0-rc.10 loads a runtime whose second version number is greater than 22, writing one warning line to the operation log.
- On PCs whose CPUs do not support x86-64-v2, the CPU features (the seven of x86-64-v2; LAHF-SAHF via CPUID) are checked at start (before the window), and “The CPU of this PC is not supported” is shown with the conditions of supported machines, then the app exits (Chapter 10, 3.7). That the check is true on a CPU with x86-64-v2 and false on one without is confirmed in CI with two qemu CPU models (Westmere and core2duo). [To be measured] That the dialog appears on a real old CPU (Chapter 13, 5.1).

## 4. List of Components

### 4.1 Rust components

|Component|Version (as of 2026-09-29)|License|Role|Chapter|
|---|---|---|---|---|
|tauri|2 series|MIT OR Apache-2.0|App framework|Chapter 1|
|tauri-plugin-single-instance|2 series|MIT OR Apache-2.0|Single instance|Chapter 1, 9.3 “Single instance”|
|c2pa|0.92.8 (2026-12-11). Default features off, using `rust_native_crypto`, `file_io` (DD-11-15“c2pa-rs does not bring in OpenSSL”). core-sign obtains timestamps through core-net, and c2pa's network feature (`http_reqwest`) is not used (2026-12-13: upgraded from 0.91.1 to remove zip 8's advisories with CVSS 7 or higher. 5.3)|MIT OR Apache-2.0|C2PA manifests, C2PA signatures|Chapter 3|
|trustmark, ort|trustmark 0.4.0 (checked on crates.io on 2026-10-03; 4.4). ort is the 2.0.0-rc.10 that trustmark pins, with the `load-dynamic` feature added. The bundled ONNX Runtime is 1.23.2 (DD-11-14)|trustmark MIT. ort MIT OR Apache-2.0. ONNX runtime MIT|Invisible watermark, running the auto-placement model|Chapter 3, Chapter 4|
|tauri-plugin-updater|2.12.0 or later (now 2.13.3; used only for the replacement, passing the bytes of the distributable verified by the app to `install` of the `Update` made from the answer of a manifest fetch (Chapter 9, 4.3); confirmed in the 2.13.3 source on 2026-12-14)|MIT OR Apache-2.0|Self-update (Chapter 9, 4 “Updates”)|Chapter 9|
|tauri-plugin-process|2 series|MIT OR Apache-2.0|Restart after updating (“Restart now to update”; Chapter 9, 4.1 “Flow and states”)|Chapter 9|
|tauri-cli (development tool)|2.11.5 (the first version with `tauri signer sign --app-version`; confirmed in the crates.io distribution. The same version is pinned in CI and on the developer's machine. This version uses tauri-bundler 2.9.4, and the language files of the Windows uninstaller are tied to its built-in texts (Chapter 9, 2.3). 2026-12-12)|MIT OR Apache-2.0|Build, update signatures (operator's PC)|Chapter 9, 6.1 “Procedure”|
|pdq-rs (bundles the original C++; cc and bindgen)|1.0.0|MIT OR Apache-2.0|Matching hash (result of the DD-11-4 check)|Chapter 3|
|image|0.25.10|MIT OR Apache-2.0|Reading and writing images (except JPEG export)|Chapter 3, Chapter 4|
|jpeg-encoder|0.7.1|(MIT OR Apache-2.0) AND IJG|JPEG export|Chapter 4, 14.3 “Resizing, color conversion, and JPEG export”|
|fast_image_resize|6.1.0|MIT OR Apache-2.0|Resizing|Chapter 4, 14.3 “Resizing, color conversion, and JPEG export”|
|moxcms (candidate), lcms2 (alternative)|0.9.1, 6.2.0|BSD-3-Clause OR Apache-2.0, MIT|Color conversion (decided by measurement and switched by a build feature; Overall Implementation Design 2.1)|Chapter 4, 14.3 “Resizing, color conversion, and JPEG export”|
|harfrust|0.13.3|MIT|Text shaping (including vertical)|Chapter 4, 3 “Text Layers”|
|skrifa|0.47.0|MIT OR Apache-2.0|Glyph outlines, color glyphs|Chapter 4, 3 “Text Layers”|
|tiny-skia|0.12.0|BSD-3-Clause|Fill, outline, transformation|Chapter 4, 3.5 “Drawing”|
|keyring|4.2.0 (windows-native-keyring-store 1.1.0 on Windows)|MIT OR Apache-2.0|OS keystore. On Windows the item is created with keyring-core's `new_with_modifiers` with `persistence=Local`, and an existing item that is not `Local` is recreated (2026-10-03)|Chapter 2, 7.5 “Storage method per OS”|
|p256, sha2|Latest stable|MIT OR Apache-2.0|ECDSA P-256, SHA-256|Chapter 2, Chapter 3|
|ed25519-dalek, sha1|Latest stable|BSD-3-Clause, MIT OR Apache-2.0|Device key (Ed25519; the source of the device number), SHA-1 for the SKI (Chapter 2, 3.5)|Chapter 2; Chapter 8, 2.1|
|libloading|Latest stable|ISC|Loads Linux PAM (libpam.so.0) at run time (Chapter 2, 7.4)|Chapter 2|
|rcgen|Latest stable|MIT OR Apache-2.0|Creating certificates|Chapter 2, 3 “Certificates”|
|age|0.12.1|MIT OR Apache-2.0|Encrypting backup files (passphrase, scrypt), key storage on Linux using the key file|Chapter 8, 5 “Backup Files”, Chapter 2, 7.5 “Storage method per OS”|
|zeroize|Latest stable|MIT OR Apache-2.0|Erasing keys from memory after use|Chapter 2, 7.6 “Handling during use”|
|serde, serde_json|Latest stable|MIT OR Apache-2.0|Reading and writing records|Chapter 1, 8.3 “Formats and versions”|
|json-patch (candidate; not adopted)|—|MIT OR Apache-2.0|Undo differences (RFC 6902) are an own implementation of only the three operations add, remove and replace (a patch that does not apply must return false without damaging the record, and three operations suffice; 2026-10-03)|Chapter 4, 10.3 “Contents of the history”|
|uuid|Latest stable|MIT OR Apache-2.0|Numbers (UUID v7)|Chapter 1, 8.2 “Identifier scheme”|
|reqwest (rustls)|Latest stable|MIT OR Apache-2.0|Communication. With the default features of 0.13, the TLS trust anchors come from rustls-platform-verifier and the proxy from system-proxy (WinHTTP, the macOS system settings, environment variables; checked in the crate source on 2026-10-02)|Chapter 1, 4.2 “Communication with the outside”|
|hickory-proto (hickory-resolver only for reading the OS DNS settings)|Latest stable|MIT OR Apache-2.0|Name resolution (DNS queries; raw responses are kept as evidence). Requests and responses are built with hickory-proto (the resolver's `Lookup` does not carry the raw response; 2026-10-02)|Chapter 1, 4.2; Chapter 6, 5|
|zip|Latest stable|MIT|Template files, backup files|Chapter 4, 8.3 “Passing on (export and import)”, Chapter 8, 5 “Backup Files”|
|warc|0.4.0|MIT|Saving fetches of reposted pages (WARC)|Chapter 6, 2.2.1 “Saving in WARC and WACZ”|
|img-parts|0.4.0|MIT OR Apache-2.0|Writing XMP and EXIF segments of JPEG, PNG, WebP|Chapter 3, 3.6 “The file's rights statement (IPTC photo metadata)”|
|tiff|Latest stable (the one image uses)|MIT|Writing private tags (700, 315, 33432) when encoding TIFF (Chapter 3, 3.6.1)|Chapter 3|
|quick-xml|Latest stable|MIT|Reading back XMP (RDF/XML) (Chapter 3, 3.6.1, 8.1 step 13)|Chapter 3|
|wayland-client, wayland-protocols, x11rb|Latest stable|MIT|Obtaining the display ICC on Linux (Chapter 4, 14.3; the Wayland color management protocol `wp_color_management_v1` is in wayland-protocols' staging; the order of X11 monitors is from x11rb's feature `randr`)|Chapter 4|
|gtk, gdk-sys|The version Tauri uses (0.18 series)|MIT|On Linux, getting from GTK the connector name of the display that shows the window (Chapter 4, 14.3; gtk-rs does not wrap `gdk_screen_get_monitor_plug_name`, so it is called through gdk-sys)|Chapter 4|
|(In-house) Creation of RFC 3161 requests and verification of responses|—|—|Timestamps (Chapter 3, 4). Uses RustCrypto's der, x509-cert and spki, with the CMS SignedData form also written in-house (cms 0.2.3 is on der 0.7 and cannot be mixed with x509-cert 0.3's der 0.8; 2026-10-03), not depending on the maintenance of an external component (2026-09-30, NRSD's requirement)|Chapter 3, Chapter 6|
|rsa|0.9.10|MIT OR Apache-2.0|Verifying TSA RSA signatures (PKCS#1 v1.5, SHA-256/384/512; Chapter 3, 4). 2026-10-03|Chapter 3|
|p384, p521|0.14.0|MIT OR Apache-2.0|TSA ECDSA curves (freetsa.org uses P-384; Chapter 3, 4). 2026-10-03|Chapter 3|
|c2pa_raw_crypto|0.1.2|MIT OR Apache-2.0|The signer re-exported by c2pa (X.509 signature of the CAWG identity assertion; Chapter 3, 3.1). 2026-10-03|Chapter 3|
|serde_json_canonicalizer|0.3.2|MIT|JCS (RFC 8785). Its output is compared against our own minimal implementation (Chapter 1, 8.3)|Chapter 1|
|(In-house) Interpreting RDAP responses|—|—|RDAP queries (Chapter 6, 5). Bootstrap from the reference information. Only the entities, roles, vcardArray, events, status and links of RFC 9083 are read, with serde_json. icann-rdap-client 1.0.0 is not adopted because it carries reqwest and tokio (crates.io dependencies, 2026-10-03)|Chapter 6|
|tauri-plugin-dialog, tauri-plugin-opener, tauri-plugin-notification|2.8.0, 2.7.0, 2.5.0|Apache-2.0 OR MIT|File selection, opening the default browser, mailto, and the log location, OS notifications. Official plugins only, with permissions minimal per screen and per command (Chapter 1, 6.2)|Chapter 1, Chapter 10|
|tauri-plugin-deep-link|2 series|Apache-2.0 OR MIT|Receiving files from the browser extension “Save evidence” (the URL scheme registered with the OS; Chapter 6, 2.2.2)|Chapter 6|
|yubikey|0.8.0|BSD-2-Clause|PIV signing in the operator tool (Chapter 8, 3.4)|Chapter 1, 19|
|zxcvbn|3.1.1|MIT|Estimating the strength of backup passphrases (Chapter 8, 5.2)|Chapter 8|
|iroh|1.3.0|MIT OR Apache-2.0|Direct connections between devices and with verified counterparties (QUIC addressed by public key; NAT hole punching via public relays; adopted by Delta Chat; Chapter 8, 5.4). Early in implementation, reachability from the three OSes and from mainland China is checked|Chapter 8|
|qrcode, rqrr (candidate)|Latest stable|MIT OR Apache-2.0, Apache-2.0|Generating and reading QR codes (Chapter 1, 10.10 “Forms of URLs and QR codes”)|Chapter 1|
|zstd|Latest stable|MIT|Compression of reference information (Chapter 8, 3.4)|Chapter 8|
|trash|5.2.9|MIT|Moving the evidence of withdrawn cases to the OS trash (Chapter 6, 7)|Chapter 6|
|tough|0.24.0|MIT OR Apache-2.0|Verification of TUF metadata (Chapter 9, 4.3, Chapter 8, 3.4)|Chapter 9, Chapter 8|
|jiff, async-trait, bytes, futures-util, aws-lc-rs|Versions matching tough 0.24.0|Unlicense OR MIT (jiff; taken under MIT), MIT OR Apache-2.0, MIT, MIT OR Apache-2.0, ISC AND (Apache-2.0 OR ISC)|Types needed to implement tough's `Transport` and `Sign` (expiry, async trait, bytes and stream, random). 2026-10-03|Chapter 8, Chapter 9|
|josekit (candidate)|Latest stable|MIT|Creating and verifying JWS (RFC 7515) (Chapter 1, 8.3). The JAdES headers are added in-house|Chapter 1|
|unicode-security|Latest stable|MIT OR Apache-2.0|UTS #39 skeleton and mixed-script detection (Chapter 2, 2.3, 4.1)|Chapter 2|
|url, idna|Latest stable|MIT OR Apache-2.0|WHATWG URL Standard and UTS #46 (Chapter 1, 10.10 “Forms of URLs and QR codes”)|Chapter 1|
|regex|Latest stable|MIT OR Apache-2.0|ClearURLs rules (removing tracking parameters) and matching posting-site path patterns (Chapter 1, 10.10, Chapter 7, 2.1)|Chapter 1|
|unicode-normalization|Latest stable|MIT OR Apache-2.0|NFC of file names (Chapter 1, 8.6 “Multilingual file names and characters”)|Chapter 1|
|getrandom (the OS cryptographic random source itself), rand (where distributions and ranges are needed)|Latest stable|MIT OR Apache-2.0|The 61-bit random identification number, certificate serial numbers, one-time nonces (Chapter 1, 8.2, Chapter 2, 3.5, Chapter 1, 10.10). rand 0.10 has no OS random type and delegates to getrandom (added on 2026-10-02 after checking the crate source)|Chapter 1, Chapter 2|
|time|Latest stable|MIT OR Apache-2.0|Reading and writing RFC 3339 times, comparison with the monotonic clock (Chapter 1, 10.7 “Time”)|Chapter 1|
|rustls-platform-verifier|Latest stable|MIT OR Apache-2.0|Delegating the TLS trust anchors to the OS verifier (Chapter 1, 4.2)|Chapter 1|
|tokio|Latest stable|MIT|Asynchronous foundation (needed by reqwest, iroh, and Tauri; the core components also have synchronous entry points)|Chapter 1, 4.2, 10.5|
|windows (Microsoft's crate)|Latest stable|MIT OR Apache-2.0|Detecting network return and metered connections (INetworkListManager, GetConnectionCost), OS user verification (IUserConsentVerifierInterop), replacement (MoveFileExW), available memory (GlobalMemoryStatusEx) (Chapter 1, 4.2, 10.2, Chapter 2, 7.4, Chapter 4, 14.4)|Chapter 1, Chapter 2, Chapter 4|
|zbus. 5.19.0 is placed in `dev/vendor` and used with two fixes, which ignore unknown header field codes and unknown flags as the D-Bus specification requires (before the fixes, an error in reading a message stopped the reading thread, and on the system bus a signal from another user could cut the connection off; RUSTSEC-2026-0724. Only 6.9 and later are fixed, and the 6 series removed the blocking API. keyring 4.2 and three tauri plugins (notification, opener, single-instance) still require the 5 series. Removed, with the crates that use zbus moved to the 6 series, when upstream fixes the 5 series or those move to 6.9 or later; `dev/vendor/vendored.toml`, P-10 Stage 1 design decision 118; 2026-12-28)|Latest stable|MIT|D-Bus on Linux: NetworkManager (network return, metered connections; Chapter 1, 4.2), polkit (user verification; Chapter 2, 7.4), UDisks2 (removable media; Chapter 8, 5.5; 2026-10-03), colord (the display ICC; Chapter 4, 14.3; 2026-12-09)|Chapter 1, Chapter 2, Chapter 4, Chapter 8|
|block2 and dispatch2 (macOS; the objc2 family)|Latest stable|MIT; Zlib OR Apache-2.0 OR MIT|Calling NWPathMonitor of Network.framework (Chapter 1, 4.2). There is no dedicated wrapper crate (`objc2-network` is a 0.0.0 crate that only reserves the name; confirmed 2026-12-09), so core-net declares the C functions (`nw_path_monitor_*`, `nw_path_get_status`, `nw_path_is_expensive`, `nw_path_is_constrained`) and passes the update handler as a block2 block and the queue through dispatch2|Chapter 1|
|fs4|Latest stable|MIT OR Apache-2.0|Obtaining free space (Chapter 8, 6.1 “Guide to device capacity”, Chapter 9, 4.4). The in-use mark of a folder is taken with Rust's standard `File::try_lock`, and fd-lock is not used (2026-10-02)|Chapter 8|
|libc, mach2 (macOS only)|Latest stable|MIT OR Apache-2.0 (mach2 is BSD-2-Clause OR MIT OR Apache-2.0)|Obtaining the free memory (on macOS host_statistics64; on Linux /proc/meminfo, on Windows GlobalMemoryStatusEx of the windows crate above; the number of logical cores is std's available_parallelism; Chapter 4, 14.4 “Large images and concurrent processing”; changed from sysinfo on 2026-12-16: read the OS interfaces directly without adding a component). Requesting the minidump of an anomaly detection (on macOS the rights to the current task and thread; the crash report of Chapter 1, 10.3 “Errors”)|Chapter 4, Chapter 1|
|unicode-segmentation, unicode-bidi|Latest stable|MIT OR Apache-2.0|Grapheme segmentation (UAX #29) and bidirectional text (UAX #9) (Chapter 4, 3.5)|Chapter 4|
|html5ever|Latest stable|MIT OR Apache-2.0|Parsing the HTML of reposted pages (Chapter 6, 2.2)|Chapter 6|
|iroh-blobs|Latest stable|MIT OR Apache-2.0|Transfer of large files between devices (Chapter 8, 5.4)|Chapter 8|
|pkarr (iroh's `discovery-pkarr-dht`)|Latest stable|MIT OR Apache-2.0|For connections by passphrase, publishing and looking up the device number in the public DHT for 10 minutes only (Chapter 8, 5.4)|Chapter 8|
|spake2|Latest stable|MIT OR Apache-2.0|Key agreement by passphrase (SPAKE2; RFC 9382; Chapter 8, 5.4)|Chapter 8|
|argon2|Latest stable|MIT OR Apache-2.0|Deriving the seed of the DHT key pair from the passphrase (Argon2id; Chapter 8, 5.4). Not used for signing key storage (age; Chapter 2, 7.5)|Chapter 8|
|tauri-plugin-window-state|2 series|Apache-2.0 OR MIT|Saving window size and position (Chapter 10, 10)|Chapter 10|
|krilla (PDF generation; export with validation for PDF/A-2u and 3u and PDF/UA-1, tagged PDF, embedded files; Chapter 1, 10.11 “PDF documents”; also checked with veraPDF in CI)|0.8.2|MIT OR Apache-2.0|Emergency kit, reports (Chapter 8, 5.1, Chapter 6, 3.4)|Chapter 8, Chapter 6|
|XLIFF 2.1 conversion (a CI tool; candidate: translate-toolkit)|—|GPL-2.0 (used only as a CI tool, not included in distributables)|Exchange of text translations (Chapter 10, 5)|Chapter 10|
|specta, specta-typescript, specta-serde (development tools)|2.0.0-rc.25, 0.0.12, 0.0.12 (2026-10-12)|MIT|Generate TypeScript (`ui/src/lib/bindings.ts`) and the command list from the boundary types and command signatures (Overall Implementation Design 5.1). Only under the features `specta` and `bindings`; not included in distributables|Chapter 1, 6.2|
|tauri-driver (development tool)|2.0.6 (2.1.0 needs rustc 1.90 or newer; 2026-10-12)|MIT OR Apache-2.0|WebDriver for the end-to-end tests (L4) (Windows and Linux; none on macOS). Not included in distributables|Chapter 13, 5|
|iscc-lib|0.6.0|Apache-2.0|Computing ISCC (ISO 24138:2024) (Chapter 3, 6)|Chapter 3|
|(In-house) BagIt and WACZ export and RFC 4998 ERS|—|—|The evidence package bag, the WACZ package and its signature, creating and renewing EvidenceRecords (Chapter 6, 2.2.1, 3.2, 3.4). Uses RustCrypto's der. EvidenceRecords are created and renewed by core-sign (Chapter 3, 4); extraction into the evidence package is core-case (2026-10-03)|Chapter 6|
|`objc2-local-authentication`, `objc2`, `objc2-foundation` (macOS; the LocalAuthentication framework. `security-framework` wraps Security.framework and has no LAContext), `windows`, `windows-future` (Windows; the type name `IAsyncOperation` belongs to `windows-future`)|0.3.2, 0.6.4, 0.3.2; 0.62.2, 0.3.2|Zlib OR Apache-2.0 OR MIT, MIT, MIT; MIT OR Apache-2.0|OS user verification (LAContext, UserConsentVerifier; Chapter 2, 7.4). Linux calls polkit over D-Bus (components revised on 2026-10-01; Windows and macOS implemented on 2026-12-10)|Chapter 2|
|minidumper (uses rust-minidump's minidump-writer inside), crash-handler (receives the OS exception and asks minidumper; same maintainer), minidump-writer and crash-context (writing the minidump of a live process on the child-process side, for anomaly detections; on macOS the right to the parent's task is received through crash-context's mach port; added on 2026-10-02). minidump-writer 0.13.0 is placed in `dev/vendor` and used with one fix, which makes the allocation for a length taken from the target's memory fallible (before the fix, the child aborted on a huge length and left the app it had stopped in SIGSTOP; removed when upstream fixes it or minidumper requires a fixed version; `dev/vendor/vendored.toml`, core-common Stage 1 design decision 57; 2026-12-17)|Latest stable|MIT OR Apache-2.0 (minidumper, crash-handler), MIT (minidump-writer, crash-context; corrected on 2026-12-17 from each crate's Cargo.toml)|Minidumps on crash (the crash report of Chapter 1, 10.3 “Errors”)|Chapter 1|
|The Wayland color management protocol and reading X11's `_ICC_PROFILE` (candidates: wayland-client, x11rb)|Latest stable|MIT|Display ICC on Linux (Chapter 4, 14.3 “Resizing, color conversion, and JPEG export”)|Chapter 4|
|thiserror, tracing, tracing-appender|Latest stable|MIT OR Apache-2.0|Error types, logging|Chapter 1, 10.3 “Errors”, 10.4 “Operation log”|
|ciborium|Latest stable|Apache-2.0|Messages of device-to-device sync (CBOR; Chapter 8, 5.4)|Chapter 8|
|jsonschema|Latest stable|MIT|Validation of records against JSON Schema (Chapter 1, 8.3)|Chapter 1|
|semver|Latest stable|MIT OR Apache-2.0|Version comparison (the minimum version, the pre-release of the preview version; Chapter 9, 4.2)|Chapter 9|
|(In-house) Export of iCalendar (RFC 5545) VEVENT and VALARM|—|—|The `.ics` of procedural deadlines (Chapter 7, 6.3). No reading is done, so no component is brought in|Chapter 7|

- For “latest stable”, the version is decided at the start of implementation and pinned in Cargo.lock. The CI lint job checks with `--locked` that the Cargo.lock of the workspace and of the two shells match their manifests, and fails if they do not (when they match, the other builds use the locked versions as they are; 2026-12-17).
- The development tools installed in CI (tauri-cli, tauri-driver, cargo-about, cargo-auditable, cargo-cyclonedx) are pinned with `cargo install <name>@<version> --locked` in the workflows; to raise a version, the distribution is first built and checked on the developer's machine, and then all workflows are raised together (2026-12-12).
- Versions stated explicitly are those confirmed in the research for Chapter 4.

### 4.2 Screen components

|Component|License|Role|
|---|---|---|
|Svelte 5 (5.57.1), Vite (8.3.2), TypeScript (5.9.3; svelte-check 4.7 accepts only 5 and 6; 2026-10-04)|MIT, MIT, Apache-2.0|Screen framework|
|intl-messageformat (FormatJS, 12.1.2)|BSD-3-Clause|Formatting ICU MessageFormat texts (screen)|
|formatjs_icu_messageformat (Rust; 0.1.3, 2026-09-12; depends on icu 2.1)|BSD-3-Clause|Composes the fixed texts composed by the core (the `core.*` keys of Chapter 10, 5) from the same message files. The Rust port of FormatJS. That it gives the same output as the screen's intl-messageformat is confirmed by CI's i18n job, which composes all `core.*` texts in three languages with both and compares them (`tools/i18n_crosscheck.py`. As of 2026-12-17, `core.*` uses only `{name}` substitutions and no plural, select, or date formatting. If a text using them is added, the tool stops until the compared values cover those branches)|
|@tauri-apps/api (2.12.0)|Apache-2.0 OR MIT|Calling core commands|
|WebdriverIO (10.0.2), @wdio/tauri-service (1.5.0) (CI and development tools)|MIT|End-to-end tests (L4; `ui/e2e/`). Not included in distributables|

- Versions and licenses are as listed for the latest versions in the npm registry (2026-09-30). At the start of implementation, versions are decided and pinned with package-lock, and checked every time by CI's license check (DD-11-11“Dependencies are limited to permitted licenses and official registries”).

### 4.3 Assets

|Asset|License|Size|Chapter|
|---|---|---|---|
|Caveat, Klee One, Yomogi, LXGW WenKai Lite, Noto Color Emoji (COLRv1)|SIL OFL 1.1|About 52 MB (including Noto Color Emoji 25.3 MB and LXGW WenKai Lite 13.9 MB)|Chapter 4, 6.1 “Bundled fonts”, 6.3 “Emoji”|
|Zen Maru Gothic, Resource Han Rounded CN (screen text)|SIL OFL 1.1|About 18 MB|Chapter 10, 2.2 “Fonts”|
|TrustMark model (Q)|MIT|About 65 MB (`encoder_Q.onnx` for embedding 17.3 MB, `decoder_Q.onnx` for reading 47.4 MB; response sizes from Adobe's distribution source, 2026-09-30). trustmark's fetch command (`cargo xtask fetch-models`) fetches from Adobe's distribution source (cai-watermark.adobe.net) at fixed URLs and does not check hashes, so the SHA-256 of the fetched models is recorded and they are placed in `assets/models/` in the repository, and the repository's copies are used thereafter|Chapter 3|
|u2netp (auto-placement model)|Apache-2.0|About 4.6 MB (ONNX)|Chapter 4, 7.2 “Auto-placement”|
|ONNX runtime (shared library)|MIT|About 22 MB (`libonnxruntime.so` of 1.23.2 for Linux x64; extracted from the official release archive, with the SHA-256 recorded in the asset inventory. Not in Git; `tools/fetch_onnxruntime.sh` puts it in place. DD-11-14)|—|

### 4.4 Taking in TrustMark

- Facts (checked 2026-09-30): the latest trustmark on crates.io is 0.2.2 (2025-09-17), which pins ort to 2.0.0-rc.8 (ONNX runtime 1.19.2). Of the download locations of rc.8's prebuilt components (1.19.2 at parcel.pyke.io), those for Windows (x86_64, aarch64) and Intel macOS do not respond (404). Those for Linux and Apple-CPU macOS can be obtained. Windows is a target OS, so 0.2.2 cannot be used as is. The upstream changelog also says, in the 0.3.0 entry, “fix for 0.2.2 no longer building (the prebuilt components fetched by ort-sys 2.0.0-rc.8 are no longer hosted)” (rust/CHANGELOG.md of adobe/trustmark). 0.3.0 exists only on GitHub's main (rust/Cargo.toml).
- Decision: if 0.3.0 or later is on crates.io when implementation begins, it is adopted. If not, the necessary parts of TrustMark's Rust implementation (MIT; rust/ of adobe/trustmark) (preprocessing, inference calls, BCH codes) are taken into the System's repository with the source commit hash and MIT notice, and run with the latest ort on crates.io. The taken-in source undergoes CI checks and review as the System's own source. Direct git references are not used (5.2).
- Reason: 0.2.2 has no download location for its prebuilt components, and would require building the 2024 ONNX runtime ourselves. Taking it in is allowed by MIT and keeps the intent of the source policy (5.2) (not bringing in unreviewed source). When it is published on crates.io, the taken-in source is replaced with the crates.io version.
- (2026-10-03) 0.4.0 was on crates.io and was adopted. 0.4.0 pins ort to 2.0.0-rc.10 and fixes the number of intra-op inference threads at 8 (Chapter 3, 5).
- The minimum supported OS (3.1) follows the official shared library of the bundled ONNX runtime (the version in DD-11-14; now 1.23.2).

- The source, version, hash, and license of assets are placed in the asset annotations of `REUSE.toml` (6).
- Sources: font sizes are measurements from the research for Chapter 4. The size of the ONNX runtime is from a report in microsoft/onnxruntime issues (14 MB for version 1.18).

## 5. Dependency Policy

### 5.1 Permitted licenses

|Permission|Conditions|
|---|---|
|MIT, Apache-2.0, BSD-2-Clause, BSD-3-Clause, ISC, Zlib, Unicode-3.0, IJG|Permitted as is|
|BSL-1.0, NCSA, bzip2-1.0.6, MIT-0, Unlicense, CC0-1.0, CDLA-Permissive-2.0, Apache-2.0 WITH LLVM-exception|Permitted as is (those that do not require attribution are still listed. 2026-10-12: added from the actual dependencies (xxhash-rust, libbz2-rs-sys, borrow-or-share, ppmd-rust, tiny-keccak, webpki-roots and others). The license-list tool counts only the three OS targets. 2026-12-13: the LLVM exception was added from target-lexicon (a build-time component) in the shell's dependencies; the exception only adds permissions)|
|OFL-1.1|Fonts only|
|MPL-2.0|Permitted individually after checking the per-file disclosure obligation (permitted on 2026-12-13: cssparser, cssparser-macros, dtoa-short and selectors (HTML handling in wry and tauri-utils), option-ext (tauri's dirs). They are used unmodified, and the license list states where their source is on crates.io (MPL-2.0 section 3.2(a)))|
|GPL, LGPL, AGPL|Not permitted (to keep room for NRSD's licensing decision; 9). Exception: OS-derived shared components bundled by the Linux AppImage (WebKitGTK, GTK, GLib, etc.; LGPL) are bundled with dynamic linking kept, following the terms of LGPL-2.1: ① bundle the license text and a notice that the components are used (Section 6); ② keep them in a form the User can replace (as shared libraries) (Section 6(b)); ③ make the corresponding source of the bundled components (the source packages of the distributor, Ubuntu 22.04) equally obtainable from the same place as the distributables (GitHub releases and the Hong Kong mirror) (Section 4, Section 6(d); because distributables are obtained from designated places). They are not combined with the System's source|

- The table above applies to components that go into distributables (Rust and screen dependencies, bundled assets). CI and development tools that do not go into distributables (translate-toolkit for XLIFF conversion (GPL-2.0), veraPDF, reuse, etc.) are outside its scope and are held in 4.1 marked explicitly as “CI tool”.
- If a component outside the table above enters in cargo-deny's license check, CI stops. cargo-deny checks the dependencies of the workspace, of the shell that builds the distributed executable (`app-tauri`, outside the workspace with its own Cargo.lock) and of the operator shell (`app-operator-tauri`) (2026-12-13). Components bundled in the AppImage are outside cargo-deny's scope, and at release the list and licenses of the shared components inside the AppImage are put in the SBOM and the list of licenses (Chapter 9, 6.2 “Bundled license notices”).

### 5.2 Sources and prohibitions

- Sources are limited to the official registries crates.io and npm. Direct git references and obtaining from personal distribution locations are prohibited (cargo-deny's source check).
- Exceptions (obtained from outside component registries; the SHA-256 of what is obtained is recorded for each): ① the ONNX runtime shared library (the source and the check are in DD-11-14“Hashes and minimum versions of ONNX Runtime components are checked”); ② TrustMark models (Adobe's distribution source; the fetch command does not check hashes, so the SHA-256 is recorded and they are placed in the repository; 4.3); ③ the AppImage runtime and linuxdeploy plugins (obtained by Tauri's build components; the version cannot be pinned, so the SHA-256 of what is obtained is recorded; Chapter 9, DD-9-8“The hash of the AppImage runtime is kept”). TrustMark's Rust implementation is used as the crates.io release and its source is not taken in (end of 4.4).
- Multiple versions of the same component are only warned about (sometimes unavoidable due to component dependencies).

### 5.3 Vulnerabilities

- In CI, cargo-deny (vulnerability advisories) and npm audit run on every change. The components placed with a fix of our own (minidump-writer and zbus in 4.1) have no source registry, and cargo-deny does not check advisories for them (cargo-deny 0.20.2, advisories/helpers/db.rs line 218), so CI separately reads the list of RustSec advisories (`crates/<name>` in rustsec/advisory-db) and compares it with the reviewed marks in `dev/vendor/vendored.toml`. An advisory not yet reviewed stops CI (2026-12-27).
- If a component with a critical vulnerability (CVSS 7 or more; initial value) is included, the release is stopped. Lower ones are fixed at the next periodic update.
- On receiving notice of a published vulnerability, the impact is checked with the distributables' SBOM (6), and if affected, a fixed version is released.
- Whether there is an impact is published on the public page as a VEX of OASIS CSAF 2.0 (or CycloneDX's VEX; not_affected, affected, fixed, under_investigation, with the reason), linked to the SBOM, put into the reference information package, and notified in G-21“Notifications” (2026-10-01, NRSD's requirement).
- The `vex.json` of the reference information package is a CSAF 2.0 document (format `nrsd.ref.vex/1`). In the product tree, the `product_name` branch is `c2pa4cosplayer`, and the name of the `product_version` branch below it is the app's version string (`year.month.serial`). The app shows whether the running version is affected, not affected, fixed or under investigation by which category of `product_status` (`known_affected`, `known_not_affected`, `fixed`, `under_investigation`) contains the `product_id` of this leaf, and adds the reason (the `label` of `flags`, or the `details` of `threats` of category `impact`) and the fixed version (the `details` of `vendor_fix` in `remediations`). A vulnerability with no matching leaf is shown as "no entry for this version" (OASIS CSAF 2.0, 3.1.2, 3.2.3.5, 3.2.3.9, 3.2.3.12 and 4.5. 2026-12-10).
- While there is no advisory at all, `vex.json` is placed neither in the reference information package nor on the public page, and the `security` page of the public page only states that there is no advisory. The CSAF 2.0 JSON Schema requires at least one entry in `vulnerabilities`, and the VEX profile in 4.5 makes `product_tree` and, for each advisory, a status (one of the four above), `cve` or `ids`, and `notes` mandatory. In addition to these mandatory elements, the format `nrsd.ref.vex/1` has the forms of the CSAF 2.0 JSON Schema for lists of product IDs (at least one, no duplicates), each item of `notes` (`category` and `text`), and each item of `ids` (`system_name` and `text`), and the operator tool's check of the sources and the installation of the package verify the format (Chapter 1, 8.3. 2026-12-11).

### 5.4 Updates

- Updated once a month (initial value) and upon vulnerability notices. Updates are done one at a time, checking the build and main behavior.
- Drawing, color, and watermark components (harfrust, tiny-skia, moxcms, trustmark) may change output, so test image outputs are compared before and after updating (Chapter 4, 3.5 “Drawing”).
- Risk: components such as HarfRust, krilla, and moxcms are young. Impact: breakage when versions are raised. Provision: pin the versions and test when raising them (Chapter 11)

## 6. SBOM and Provenance Attestations

- SBOM: for each release, an SBOM in CycloneDX format is made and accompanies the distributables. Rust uses cargo-cyclonedx (made from Cargo.lock and cargo metadata), and screens are made from npm dependencies. CycloneDX 1.6 is an Ecma standard. Because cargo-cyclonedx writes the build machine's path for path components (the workspace crates and the patched copy in `dev/vendor`), the CI replaces it with the repository URL and the path at the release commit, and writes a CycloneDX pedigree for the patched copy (the original crates.io component and the SHA-256 of its .crate, and the patched files). No build machine path is put in the SBOM (2026-12-17).
- The taken-in TrustMark source (4.4 “Taking in TrustMark”) does not appear in Cargo.lock, so it appears in none of cargo-cyclonedx's SBOM, cargo-auditable, or cargo audit. It is listed in the asset manifest (below) and added to the SBOM automatically (name, source commit hash, MIT), and NRSD checks upstream (adobe/trustmark) advisories and changes quarterly.
- Asset manifest: the source, version, hash, and license of the bundled assets (fonts, models, the passphrase list, the ONNX runtime components, the AppImage runtime) are placed in one manifest in the repository (one `[[annotations]]` table per asset in `REUSE.toml`; the `nrsd-` keys hold the source, version, SHA-256, and size; merged from `assets/manifest.json` on 2026-10-10), from which CI adds them automatically to the SBOM and the list of licenses. The SBOM is not touched by hand (2026-09-30, NRSD's requirement).
- The repository conforms to the REUSE Specification 3.3 (FSFE): `SPDX-License-Identifier` and `SPDX-FileCopyrightText` headers in every file, images, fonts, and models declared in `REUSE.toml`, license texts under SPDX names in `LICENSES/`, and `reuse lint` in CI. The asset manifest is integrated into `REUSE.toml` (2026-10-01, NRSD's requirement).
- Embedding in executables: cargo-auditable embeds the dependency list in executables. Even after distribution, dependencies can be read from executables with cargo audit, trivy, and the like.
- Provenance attestations: GitHub artifact attestations attach proof of which source of the Public Repository and which CI built the distributables. Users and experts can check with `gh attestation verify` (the procedure is in the README; Chapter 9).
- Converting u2netp: the procedure for PyTorch → ONNX conversion (`torch.onnx.export`, a fixed opset, the source commit) is placed in `tools/models/`, and the SHA-256 and source of the converted model are listed in the asset manifest. The conversion is done once by the Lead Developer, and CI checks only the bundled hash.

## 7. Repository Structure

|Place|Content|
|---|---|
|`dev/src/`|The Rust workspace (the components of 7.1; `dev/src/` rather than `crates/` by the 2026-10-02 decision on where the code lives; the table was aligned with reality on 2026-10-10)|
|`dev/src/app-tauri/`|The shell of the Users' app (Tauri; the core logic is `dev/src/app-client`)|
|`dev/src/app-operator-tauri/`|The shell of the operator tool (Tauri; Chapter 1, 19 “Operator Tool”; the CLI and logic are `dev/src/app-operator`)|
|`.github/workflows/`, `deny.toml`, `.github/dependabot.yml`, `CHANGELOG.md`|CI (8), cargo-deny (5.1–5.3), dependency-update notices (5.4), the change log (Chapter 9, 6.4)|
|`ui/`|Screens (Svelte). The Operator Tool's screens are in `ui/operator/` (Chapter 1, 19; output to `ui/operator-dist`; 2026-12-10)|
|`i18n/`|Text files (Japanese, Chinese, English)|
|`assets/fonts/`|Bundled fonts and license documents|
|`assets/models/`|TrustMark and u2netp models|
|`reference/`|Drafts of reference information (`reference/src/`; Chapter 1, 19). The package and the signature of the delegation `reference` are made from the drafts by the operator tool M-01 and written to `site/` (CI does not hold the reference-information signing key; Chapter 1, 19, R-1-10-2; revised 2026-10-04)|
|`site/`|Source of the public page (P-6). `reference/` (the package and `latest.json`), `tuf/`, and `update/` (the GitHub update manifest) are written by the operator tool; CI places them on the public page as they are, and `tuf-online` re-signs `snapshot.json` and `timestamp.json` (Chapter 8, 3.4; Chapter 9, 4.3; 2026-10-04)|
|`extension/`|The browser extension “Save evidence” (Chapter 6, 2.2.2; versioned separately from the app)|
|`docs/`|Design documents (docx)|
|`.github/workflows/`|CI|
|`tools/`|Operating tools (copying to and comparing with the mirror, release helpers, generation of the reference information package and the public page `tools/refbuild`; Chapter 9, 6.1 “Procedure”, Chapter 8, 3.3, 3.6)|
|`dev/`|Developer-side documents (the Overall Implementation Design, the table of bridges, the types and permission lists generated from the list of boundaries, JSON Schemas and test vectors `dev/schemas/`, the error ledger `dev/errors.yaml` (Chapter 1, 10.3), the extension–app compatibility table `dev/compat.yaml` (Chapter 6, 2.2.2))|

### 7.1 How the Rust components are divided

- Revised 2026-10-01: in line with the division of the Overall Implementation Design (dev/docs/jp/全体実装設計書.md; English in dev/docs/en, Chinese in dev/docs/cn), there are 18 crates. The specification sections each crate takes charge of are in “Sections taken” of the block's page, the boundaries (bridges) between crates are in the “Bridges” table of the page, and the table in Overall Implementation Design 2 is authoritative for the dependency edges.

|Component|Role|Main external components|
|---|---|---|
|core-common|Error types and codes (normal paths and anomaly detection; Chapter 1, 10.3 “Errors”), logging and crash reports, common values and boundary-type mappings (feature `specta`), temporary files and replacement (Chapter 1, 10.2, steps 1–4; used by all crates), the record-validation hook (for records written below core-store; implemented by core-store), SHA-256 and its hexadecimal form (used by every crate, including the base layer; 2026-12-09), Base32 and CRC-4, the character sequences of identification numbers and notice codes, time and skew, URL normalization (WHATWG URL, UTS #46), QR encoding and decoding, posting site detection (the table is passed by the caller), fixed texts composed by the core|thiserror, tracing, tracing-appender, url, idna, unicode-security (mixed-script host names), qrcode, rqrr, minidumper, zeroize (`Secret<T>`), formatjs_icu_messageformat, regex, unicode-normalization, rand, uuid, sha2, time|
|core-store|Saving records (of Chapter 1, 10.2 “Storage”: finalizing outputs, cleanup, the single writer, in-use marks, and ZIP checks; the body of the replacement procedure is in core-common), record signatures (JWS, JAdES, JCS, chains), the record read and write gateway (JSON Schema validation, never overwriting a newer version, moving unreadable records aside; 2026-12-09), migration of format versions, settings, locations, safe reading and writing of ZIP, the running mark, the index of work data, retention and automatic deletion|serde, serde_json, serde_json_canonicalizer, jsonschema, p256, x509-cert and der (ES256 of JWS and `x5c`), ed25519-dalek and blake2 (minisign), zip, fs4 (free space). josekit is not adopted (the table was matched to the actual components on 2026-12-09)|
|core-net|Common communication (timeouts, size limits, redirect limits; Chapter 1, 4.2 “Communication with the outside”), the order of sources, HTTP for RFC 3161, DNS queries (with raw responses), detection of line recovery and metered connections, the queue for background jobs (Chapter 1, 10.5)|reqwest (rustls), rustls-platform-verifier, hickory-resolver, windows (INetworkListManager, GetConnectionCost), the Network framework (NWPathMonitor; the C functions are declared and called through block2 and dispatch2), zbus (NetworkManager's D-Bus)|
|core-hash|Image identity hashes (PDQ, ISCC). SHA-256 and its hexadecimal form are in core-common (so that the base layer can use them too; 2026-12-09)|pdq-rs, iscc-lib|
|core-image|Reading and writing images, orientation normalization, resizing, color conversion, encoding, removing shooting information, rights statements in XMP and EXIF, reduced images, display ICC on Linux|image, fast_image_resize, moxcms, jpeg-encoder, img-parts, tiff, quick-xml, wayland-client, wayland-protocols, x11rb, zbus (colord)|
|core-identity|Input validation (UTS #39), keys, the personal root and signing certificate, notice code, keystore and OS user verification, past personal roots, authorizations, revocations, and joint-rights documents|rcgen, keyring (keyring-core), p256, sha2, sha1, ed25519-dalek, age, zeroize, unicode-security, unicode-normalization, x509-cert, zbus (polkit), libloading (PAM), objc2-local-authentication, windows|
|core-mark|Embedding and reading watermarks, loading and sharing the ONNX runtime (only the model in use is loaded, managed under a memory limit; 2026-09-30, NRSD's requirement)|trustmark, ort (load-dynamic), image, sha2|
|core-render|Fonts, text shaping (including vertical), drawing, shadow blur, placement, compositing, PDF/A generation|harfrust, skrifa, read-fonts, tiny-skia, krilla, unicode-bidi, unicode-segmentation|
|core-rights|Permitted Scope, Enclosed Documents (TXT, ODRL), corrected versions, sample Notice texts, rights statement texts (Chapter 5)|serde_json, uuid, url|
|core-work|Templates, work sessions, undo history, auto-placement (ONNX execution uses core-mark), export presets, rules for merging with backups and other devices|serde_json, uuid, time (the RFC 6902 diff is own code)|
|core-sign|Verification of existing C2PA signatures, creating C2PA manifests and C2PA signatures, timestamps (in-house RFC 3161) and ERS, the export flow, work data, read-back verification|c2pa (c2pa_raw_crypto), der, x509-cert, spki, rsa, p256/p384/p521, base64, uuid, url, unicode-normalization|
|core-case|Registration, fetching evidence (fetching without running scripts), WARC and WACZ, matching, RDAP and DNS, case records, evidence packages (BagIt), trash (procedural deadlines are in core-guidance)|warc, flate2 (gzip per record), html5ever, trash, regex, p256 (WACZ signature)|
|core-guidance|Contact points, the standing of the complainant, filling in model texts, procedural deadlines, references to each country's law (Chapter 7)|—|
|core-ref|Obtaining the reference information package and the update manifest and TUF verification, definition of the package format, consent state, the minimum version|tough, zstd, semver, tokio, jiff, async-trait|
|core-backup|Creating and importing backup files, merging, the emergency kit, opening as a handover|age, zxcvbn, zip, zbus (UDisks2 on Linux)|
|core-sync|Direct connections between devices and with verified counterparties and their verification (safety numbers), aligning records, exchange of documents and reference information (Chapter 8, 5.4, 3.4, Chapter 2, 5.5; 2026-09-30, NRSD's requirement)|iroh, iroh-blobs, pkarr, spake2, argon2, ciborium, tokio (iroh's runtime)|
|app-client|The Users' app (definition and permission of commands; Chapter 1, 6.2 “Between the screen and the core”), start-up order and states, update replacement, notifications, drag and drop, the receiving point for the extension. Two crates: `app-client` (the bodies of the commands, the state machine, updates, wiping, the portable kit; testable on its own without tauri) and `app-tauri` (plugin registration and the command wrappers; 2026-10-04)|tauri, tauri-plugin-single-instance, updater, process, dialog, opener, notification, deep-link, window-state (app-tauri), all of the above (app-client)|
|app-operator|Operator tool (M-01“Reference Information”, M-02“Release Signing”). Two crates: `app-operator` (the library and the CLI `nrsd-operator`: editing and checking the drafts, the package, IANA, signing every TUF role, the update signature, the update manifest, the USB carry-out, commits; testable on its own without tauri) and `app-operator-tauri` (the screen shell; 2026-10-04)|serde_yaml, tough, scrypt, blake2, ed25519-dalek, tar, flate2, clap, yubikey (feature `piv`; the hardware token), core-store, core-net, core-ref, core-guidance (app-operator), tauri (app-operator-tauri)|

- Dependencies between components are one-way, with core-common, core-store, and core-net at the lowest layer. The list of dependency inversions (a lower crate defines a trait, and an upper crate implements and passes it) is, like the dependency edges, authoritative in Section 9 of the Overall Implementation Design (on 2026-12-09 the list of four in this section was replaced: the list existed in two places, and the migration functions were missing here). Only the two apps depend on tauri (separating the core components from the screen framework so they can be tested alone).
- The shell (app-tauri) is tested in a Linux container with webkit2gtk (CI) or on a development machine with the components installed (on Linux, tauri 2 requires webkit2gtk and gtk even with `default-features = false`). End-to-end (L4) runs in the same container with xvfb, webkit2gtk-driver and tauri-driver, against the built shell and the AppImage (2026-10-12).

## 8. Build and Continuous Integration (CI)

### 8.1 On every change

|Step|Content|
|---|---|
|Formatting|Check rustfmt and prettier (stop if different)|
|Static checks|clippy (warnings treated as errors), eslint, TypeScript type checks, workflow expressions, contexts and run scripts (actionlint, and shellcheck at warning level and above; 2026-12-27)|
|Dependency checks|cargo-deny (vulnerabilities, bans, licenses, sources), npm audit, advisories for the component placed with a fix of our own (5.3)|
|Pinning Actions|Third-party Actions are specified by full-length commit hash rather than version name (GitHub's “Security hardening for GitHub Actions”: pinning to a commit hash is the only way to use an action as an immutable release). The pinned versions are ones that run on Node 24 or later (the runner forces Node 20 Actions to run on Node 24 with a warning; GitHub's 2025-09-19 notice “Deprecation of Node 20 on GitHub Actions runners”; steps inside composite actions included; 2026-12-17)|
|Build|Windows, macOS, Linux|
|Reproducible builds|Fixing `SOURCE_DATE_EPOCH` and matching the SHA-256 of two builds (Chapter 9, 3.2). `reuse lint` (9)|
|Repository health|Run OpenSSF Scorecard in CI and publish the score and items on the vulnerability policy page of the public page (branch protection, dependency pinning, signed releases, SECURITY.md, and other items) (2026-10-01, NRSD's requirement)|
|Output comparison|For changes that update drawing or color components, compare test image outputs (5.4)|
|Checking permissions and boundaries|Agreement between Tauri's capabilities and permissions and the permission list, agreement between the types generated from the list of boundaries (Chapter 1, 6.2) and the implementation, test vectors for RFC 8785, RFC 3161, and notice codes, agreement between the asset manifest (6) and the hashes of bundled items (2026-09-30, NRSD's requirement), automated readability checks (all screens; the axe-core family), the plain-language check of texts (Chapter 10, 2.7), XLIFF round-trip agreement, OpenACR YAML validation, agreement between the error ledger `dev/errors.yaml` and the types, the three-language texts, and failing tests (Chapter 1, 10.3), judgment by the test URLs of every row of `platforms.json` (Chapter 8, 3.4), the form of the extension–app compatibility table `dev/compat.yaml` (Chapter 6, 2.2.2), PDF/A and PDF/UA validation of PDF test outputs with veraPDF (Chapter 1, 10.11), and the consistency of the published TUF metadata (agreement between the hashes in `targets.json` and the release's distributables and packages, expiries) (added 2026-10-01)|
|Test levels|L0 to L3 (unit, sequence, screen) run in the `test` job, L4 (end-to-end) in the `e2e` job (Linux container; Windows with Edge WebDriver), L5 (distributables) in the `dist` job (build the unsigned distributables, run the tests that read the real artifacts, and L4 on the AppImage). The levels are defined in Overall Implementation Design 6.1 (2026-10-12). The shell (app-tauri) tests run in the `shell` job, which also checks every time that the operator shell (app-operator-tauri) builds (2026-12-17)|
|Red by design|Tests that fail while NRSD's items are missing are limited to `tools/known_red.txt`; `tools/known_red.py` checks them against three kinds of records: cargo test, unittest and vitest / WebdriverIO. A red not on the list stops CI, and a listed test that passes is reported (2026-10-12). A red also includes a test that does not build (cargo's `could not compile`), a test binary that dies without a test line (abort, signal) and a cargo error. A listed test is reported as passing only when the record shows that it passed. Inside GitHub Actions, each red not on the list is also emitted as an annotation with the test's output (2026-12-13). CI allows the reds on the list, but a release proceeds only when the list is empty ("Fixing the version" in 8.2)|

### 8.2 At release

|Step|Content|
|---|---|
|Fixing the version|Assign the version number (10) and write the changelog. A release proceeds only when the list of reds by design (8.1) has no entry (NRSD's items are all in place) and the conformance report has no not-evaluated mark and matches the version (Chapter 10, 2.7); otherwise it stops. Since a red not on the list stops CI, an empty list means the tagged commit has no red by design. Preview versions (Chapter 9, 5.1) are not checked, as they are released for the trial even before the items are in place (2026-12-16)|
|Build|Distributables for the three OSes (Chapter 9, DD-9-1“One distribution per OS, code-signed only when credentials are available”). macOS is Apple CPU only (3.1). Linux is built in an Ubuntu 22.04 environment, and the environment's packages are first upgraded to the archive's latest (so the shared libraries bundled in the AppImage carry the latest fixes, and the corresponding source of exactly that version can be fetched from the archive by name; 2026-12-17). The Flatpak is not built in NRSD's CI; Flathub's CI builds it from the manifest (Chapter 9, 2.1, 6.1)|
|Checking bundled components|Record the SHA-256 of the ONNX runtime components (DD-11-14“Hashes and minimum versions of ONNX Runtime components are checked”). For macOS, check that `minos` of bundled dynamic libraries is at or below the app's minimum (`LSMinimumSystemVersion`), and stop if exceeded|
|AppImage runtime|Record the SHA-256 of the runtime (type2-runtime) fetched at build time and put it in the SBOM (Chapter 9, DD-9-8“The hash of the AppImage runtime is kept”)|
|Code signing|Only when credentials are available (without them, Windows is unsigned and macOS is self-signed or ad-hoc; Chapter 9, 3.1). When signing, Artifact Signing for Windows, Developer ID and notarization for macOS|
|SBOM and attestations|SBOM, embedding the dependency list, provenance attestations (6)|
|List of licenses|Make and bundle the list of DD-11-9“The license list is bundled automatically”|
|Draft release|Create the GitHub release as a draft|
|Update signatures|CI sets `createUpdaterArtifacts` to false and does not make update distributables (if true, the update signing key is needed at build time). Making update distributables and update signatures is done outside CI, with the operator tool (Chapter 1, M-02“Release Signing”) (DD-11-13“The update signing key and the reference-information signing key are not kept in CI”, Chapter 9, 6.1 “Procedure”)|
|TUF|Signing the `targets.json` of the delegation `release` is outside CI (M-02; step 4 of Chapter 9, 6.1). Re-signing `snapshot.json` and `timestamp.json` and placing them in `tuf/` on the public page and the mirror is done by CI in the `tuf-online` environment (Chapter 9, 4.3, Chapter 8, 3.6)|
|Publication|Publish the draft and copy to the mirror (Chapter 8)|

### 8.3 Handling of secrets

- Where each secret is kept is per Chapter 1, 8.5 “List of secrets” (not reproduced in this chapter). What is placed in CI secrets is only the code signing credentials (Windows, macOS; only when used; including the macOS self-signed certificate), the notarization credentials (only when used), the TUF snapshot and timestamp keys, and the key that can write only to `tuf/` on the mirror (Chapter 8, 3.6); the update signing key, the reference-information signing key, the TUF root and targets keys, and the key for writing distributables and packages to the mirror are not placed in CI (DD-11-13, Chapter 9, DD-9-4).
- CI secrets are set so they can be used only in the release CI environment (GitHub environment `release`), and that environment's deployment rule is limited to `v*` tags (the official-release CI) and the main branch (the preview CI started by hand; Chapter 9, 5.1). Only the TUF snapshot and timestamp keys are placed in the separate environment `tuf-online` as described above, and that environment's deployment rule is limited to the main branch (the public page CI). Creating tags is limited to owners, and changes reach the main branch only through a pull request and the CI checks (Chapter 8, 3.5 “Protection of the GitHub account and repository”).
- If CI secrets leak, or the CI or GitHub organization is taken over, fake distributables with valid code signatures may be built (threat T-22“Taking over CI or the GitHub organization to place correctly code-signed fake builds in official releases” of Chapter 8, 3.5, Chapter 13, H-44“If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases”).
- Secret: code signing credentials (Windows; only when used). Location: the signing permission of Artifact Signing (a credential holding the signer role of Azure Artifact Signing; CI secrets, limited to the release environment; Chapter 11, 8.3 “Handling of secrets”). The certificate itself is inside the service and is not handed to NRSD. If leaked: fake distributables with valid code signatures may be built. Revoke the credential and report to Artifact Signing's contact point (Chapter 13, H-44“If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases”)
- Secret: code signing credentials (macOS; only when used). Location: the Developer ID Application certificate and private key (the .p12 and its passphrase) and the App Store Connect API key used for notarization, or, without them, NRSD's self-signed certificate and private key (the .p12 and its passphrase; Chapter 9, 3.1). If the self-signed certificate leaks, a fake app signed with it may read the keychain items without a dialog (the DR of Chapter 2, 7.2), so it is remade and replaced from the next version (a dialog appears once at the first start after the replacement). CI secrets (limited to the release environment). The original on the operator's management PC. If leaked: fake distributables with valid signatures and notarization may be built. Ask Apple to revoke the certificate (Chapter 13, H-44“If CI or the GitHub organization is taken over, correctly code-signed fake builds may be placed in official releases”)

## 9. NRSD's License (Decision on O-09“NRSD’s license type”)

- Decision (2026-09-30, NRSD): the license of the System's source code and program is Apache-2.0. All depended-on components are under the permitted licenses of 5.1 “Permitted licenses” (MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, IJG, OFL, etc.) (with the exception of OS-derived LGPL shared components bundled by the Linux AppImage with dynamic linking kept), and are compatible.
- Intent: NRSD charges no usage fees for the System and does not sell it. It does not waive copyright or the license, but aims for the System to be used freely. The aim is to keep it open enough that sales venues (Patreon, etc.) could take in the System's matching means and design as they are. Distributing modified versions closed is also not prevented (Design Plan D-2-5“Sales management is not handled. Anyone who needs it shall fork and modify the System, and NRSD takes no part in the results”, D-12-2“The software is published, and its being taken away is not prevented”).

|Candidate compared|Taking out and modifying|Handling of names|Patents|Adopted or not|
|---|---|---|---|---|
|MIT|Not prevented. Modified versions can be distributed closed|No provision|No explicit grant|Not adopted (no provisions on names or patents)|
|Apache-2.0|Not prevented. Modified versions can be distributed closed. Changes must be stated|Section 6 states that use of trademarks (names, marks) is not permitted, which is one basis for restraining modified versions from calling themselves “official”|Explicit grant|Adopted|
|GPLv3, AGPL-3.0|Requires those who distribute modified versions to publish source. Modifications adding sales management cannot be distributed closed|No provision|Explicit grant|Not adopted (conflicts with D-2-5“Sales management is not handled. Anyone who needs it shall fork and modify the System, and NRSD takes no part in the results” and D-12-2“The software is published, and its being taken away is not prevented”)|

- Reasons: ① fits the Plan's policy of not preventing forks and modifications. ② Posting sites, verification sites, and other software can easily take the notice code computation and matching procedure into their products, increasing the places where matching is possible. ③ Section 6 explicitly states that use of names is not permitted (supplementing Chapter 9, DD-9-3“Official builds are identified by SHA-256 and provenance attestations; signed versions also show the publisher name”; protection of names is by trademark law). ④ It is the same family as surrounding components such as c2pa-rs and Tauri.
- Notices: `LICENSE` (the Apache-2.0 text) and `NOTICE` (copyright notice: © 2026 Nagareyama Software Development Co., Ltd.) are placed at the top of the repository, and the same are included in distributables and the app (G-23“About This App”).
- Donations and support: not accepted (as of 2026-09-30). If accepted, because the arrangement that the legal action guidance of Chapter 7 does not constitute unauthorized practice of law presumes it is provided free of charge (Legal Research L-10“Handling of legal business (unauthorized practice of law) (Japan)”: “without receiving any benefit whatsoever, including usage fees”), they are accepted only after confirming with experts that donations do not touch this premise.
- Export control (Legal Research L-14“Export control of software containing cryptography (Japan, US)”): by using only public standard cryptography, publishing the source, and distributing free of charge, it is treated as a transaction not requiring permission in Japan and as not requiring notification in the United States. The conditions are checked at each release (Chapter 9, 6.3 “Export control of software containing cryptography”).

## 10. Versioning and Branch Operation

- The app version is “year.month.serial” (e.g., `2026.10.1`). This form fits the form of Semantic Versioning (major.minor.patch) and meets the requirement of Tauri's update mechanism (valid SemVer) (Chapter 9, 6.4 “Versioning”). Compatibility of record formats is expressed not by the app version but by the record format version (`schema`).
- The record format version (`schema`), the C2PA specification version, and the reference information version are held separately from the app version (Chapter 1, 10.9 “Version compatibility”).
- Direct pushes to the main branch are prohibited; changes go through pull requests and CI checks (Chapter 8, 3.5 “Protection of the GitHub account and repository”). While there is one developer, review is the developer's own check. Commits are signed.
- Releases are built by CI when a version tag is created.

## 11. Coding Conventions

|Item|Convention|
|---|---|
|Formatting|Defaults of rustfmt and prettier|
|Static checks|clippy warnings treated as errors. eslint recommended rules|
|Errors|Define error types with thiserror, carrying the categories and codes of Chapter 1, 10.3 “Errors”. Texts for Users are placed in text files|
|Logging|tracing. Keep the items not to be written (Chapter 1, 10.4 “Operation log”)|
|Dangerous processing|Rust unsafe is limited to within components, with the reason for use written alongside|
|Texts|Do not write text directly in screens; place it in text files (DD-11-8“Internationalization uses message files”)|
|Algorithms|Things whose method can be chosen, that are switched by measurement, or that hold thresholds are placed behind a trait, and the choice is made in one place in each crate (`algo.rs`). Do not scatter ifs (Overall Implementation Design 2.1 “Algorithm blocks”)|

## 12. Preparation for When a Component's Maintenance Stops

|Component|Replacement if it stops|
|---|---|
|c2pa-rs|It is CAI's public SDK, maintained by Adobe, which is involved in developing the C2PA specification. It is unlikely to stop. If it stops, our own implementation following the specification (JUMBF, COSE)|
|Prebuilt ONNX runtime components (pyke's distribution)|Build the ONNX runtime from source and pass it to ort with `ORT_LIB_PATH` (ort's “Linking” guide). ort's maintainer said in the 2.0.0-rc.11 guide that little macOS support can be expected (“expect little to no macOS support”); if ort stops working on macOS, the ONNX runtime is built from source and passed|
|trustmark|Switch to another C2PA-approved watermark. The identification number system is not changed|
|pdq-rs|pdqhash (pure Rust). pdqhash's last release was 0.1.1 (2022-07-08), which does not satisfy continued maintenance, and its quality value does not agree with the original (the DD-11-4 check). If pdq-rs stops being maintained, bundle the original C++ ourselves|
|harfrust|A component wrapping HarfBuzz's C implementation|
|tiny-skia|vello_cpu (has shadows and blur, but its README notes limitations)|
|moxcms|lcms2 (Little CMS)|
|krilla|printpdf (PDF/A conformance checked with veraPDF). The switch is behind the `PdfWriter` trait (Overall Implementation Design 2.1)|
|iroh (direct connections)|libp2p's QUIC and relays. The device number (Ed25519 public key) and the ALPN and CBOR procedure are not changed|
|tough|In-house verification following TUF specification 1.0 (the metadata format is not changed)|
|Tauri|Keep the screens (HTML, CSS) and move the shell to another framework (Electron, etc.)|

## 13. Mapping to Requirements

|Requirement number (text in the Outline Design Document)|Sections in this chapter|
|---|---|
|R-11-1-1|2 “Basis for Selection (Conditions of Design Plan 6.2)”|
|R-11-2-1|4 “List of Components”, 5 “Dependency Policy”, 12 “Preparation for When a Component's Maintenance Stops”|
|R-11-3-1|4 “List of Components”, 5.1 “Permitted licenses”|
|R-11-3-2|9 “NRSD's License (Decision on O-09“NRSD’s license type”)” (Apache-2.0)|
|R-11-4-1|3 “Development Environment and Versions”, 8 “Build and Continuous Integration (CI)”, DD-11-8“Internationalization uses message files”|
|R-11-5-1|5 “Dependency Policy”, 6 “SBOM and Provenance Attestations”|

## 14. Gaps Declared in This Chapter

- The gaps of this chapter follow the table in Chapter 13, 4.1 “Gaps in the mechanism” (the rows whose chapter column is this chapter; with why they cannot be closed, the extent addressed, the remaining risks, and who bears them) (not reproduced in this chapter).

## 15. Corrections to Other Chapters and the Outline Design Document

- Set the supported formats of Outline Design Document 3-1 “Input” to “JPEG, PNG, TIFF, WebP. RAW, HEIC, and the like: file fingerprint only”.
- The first draft's Section 9 “placing evidence as release attachments” was deleted, because Design Plan Edition 2 placed evidence on the User's device.
- The first draft's 3.3 “where evidence is kept” was consolidated into Chapter 8, 2.1 “Arrangement”.
