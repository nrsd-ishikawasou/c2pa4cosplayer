# S-13 to S-15 Operations (publishing reference information, release, faulty versions and key incidents)

Basis: Chapter 1 18.3, 19; Chapter 8 3.3 to 3.6; Chapter 9 4.3, 6.1, 6.5; Chapter 11 8.2, 8.3. Tools are app-operator (subcommands of `nrsd-operator`), `tools/` (runbooks `tools/runbooks/02` to `06`) and CI (`.github/workflows/`). This file was added on 2026-10-10 by section 8 of the Overall Implementation Design 17th draft (there were no diagrams of the operations flows, unlike S-01 to S-12 of the user application).

## S-13 Publishing reference information (M-01)
```mermaid
sequenceDiagram
  participant OP as Operator (admin PC)
  participant AO as app-operator
  participant RF as core-ref
  participant TK as Hardware token
  participant GH as GitHub (PR, CI)
  participant PG as Public page (Pages)
  participant TO as CI tuf-online
  participant MR as Mirror
  participant AC as User application
  OP->>AO: table / text (edit the sources in reference/src/) → validate
  OP->>AO: iana (diff of the IANA RDAP bootstrap; quarterly)
  OP->>AO: build (version + 1; correction marks by errata)
  AO->>RF: Writer::write_bundle (each file zstd, index.json, latest.json) → diff_bundle → budget_check (80%)
  AO->>TK: BundleSigner::sign (PIV; PIN) → delegation reference.json; attestation into the index
  AO->>AO: write site/reference/<version>/ and site/tuf/N.reference.json
  OP->>AO: commit (signed commit, pull request)
  GH->>GH: CI: refbuild check (sources and outputs agree), test URLs of platforms.json, schemas
  GH->>PG: merged into main → published by Pages
  TO->>TO: re-sign snapshot.json and timestamp.json (on every publication and every 3 days)
  TO->>PG: place tuf/
  TO->>MR: copy tuf/ (the key that can write only tuf/)
  OP->>MR: mirror_sync.sh (copy the package, fetch it back and compare SHA-256)
  AC->>PG: Fetcher::refresh (S-07c; mirror on failure)
```

## S-14 Release (M-02)
```mermaid
sequenceDiagram
  participant OP as Operator
  participant GH as GitHub (tag, CI release)
  participant OF as Offline PC (app-operator)
  participant USB as USB
  participant PUB as Publishing PC (tools)
  participant PG as Public page
  participant TO as CI tuf-online
  participant MR as Mirror
  participant AC as User application
  OP->>OP: version number (year.month.serial), CHANGELOG, export-control check (Chapter 9 6.3)
  OP->>GH: v* tag (owners only)
  GH->>GH: release.yml: builds on three OSes (Linux in an Ubuntu 22.04 container), code signing (Artifact Signing, Developer ID and notarization), SBOM, cargo-auditable, attestations, licence list, SHA-256 of the AppImage runtime, draft release
  OP->>OF: move the artefacts
  OF->>OF: verify-hashes (UPD-008; also checks the .app.tar.gz packed by CI) → sign-update (minisign; note equivalent to --app-version) → update-json (for GitHub and for the mirror) → tuf-release (hashes and sizes into release.json; offline key)
  OF->>USB: usb-export (release/ and manifest-sha256.txt)
  USB->>PUB: usb-verify (UPD-007)
  PUB->>GH: add the .sig files to the draft release and publish (immutable release)
  PUB->>PG: site/update/latest.json and site/tuf/N.release.json by pull request
  TO->>PG: re-sign snapshot and timestamp
  PUB->>MR: mirror_sync.sh (distributables, .sig, the mirror manifest; keep only the latest and previous versions)
  PUB->>GH: README (SHA-256, mirror links in the Chinese section, change notes), pull request of the manifest to Flathub
  OP->>OP: Chapter 9 6.1 item 5 (real machines with the minimum OS; A-1 to A-4 of Overall Implementation Design 6.3)
  AC->>PG: Updater::check (S-07c) → TUF verification → update signature → replacement (S-01d)
```

## S-15 Faulty versions and key incidents
```mermaid
sequenceDiagram
  participant OP as Operator
  participant OF as Offline PC
  participant PG as Public page
  participant TO as CI tuf-online
  participant RS as Reference information (S-13)
  participant AC as User application
  Note over OP: Faulty version (Chapter 9 6.5)
  OP->>PG: roll update/latest.json back to the previous version (within 1 hour)
  OF->>OF: tuf-release (release.json without the faulty distributable; version raised)
  TO->>PG: snapshot and timestamp
  AC->>PG: TUF verification finds no hash for the faulty version → not fetched
  OP->>RS: notify through notices.json and the public page (within 24 hours) → release the fixed version by S-14 → raise the minimum version if needed
  Note over OP: Key incident (Chapter 1 18.3)
  OP->>PG: stop publishing manifests and packages
  alt Reference token (one of two)
    OP->>RS: publish the package with the spare token as before
  else Reference tokens (both)
    OF->>OF: tuf-targets (re-delegate to new tokens)
  else Root (one of two)
    OF->>OF: tuf-rotate (new root version signed by the remaining key)
  else Root (both) / update signing key
    OP->>OP: ask users to reinstall from the README with a version embedding the new root.json (Chapter 9 4.5)
  end
  OP->>RS: announce in the notices of the first package after the key change
```

## Gaps (found while tracing, and fixed)
- Chapter 13 5.1 "the operator tool can sign with the PIV key of a YubiKey and attach the attestation" is the `BundleSigner::sign` stage of S-13 and is confirmed at L6 (real machine).
- Tests of the operations flows exist in the app-operator tests (each stage of the S-13 and S-14 tools; 9 tests) and in `tools/tests` (runbook subcommands checked against main.rs; P-12); a test that runs a whole flow can only run on real machines (keys, GitHub, mirror). The diagrams in this file are that procedure.
