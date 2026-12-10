# app-operator (shell; the operator tool M-01 and M-02. A separate executable not distributed to Users)

## Sections taken
- [Chapter 1, 19 Operator tool](../../../../docs/en/design/01_Basic Design_Overall Architecture.md#19-operator-tool) (M-01 reference information, M-02 release signing, the form of the sources, carrying out from the offline PC)
- Read-only: Chapter 8, 3.4 (the form of the package; owned by core-ref), 3.5 (the rules of the main branch), Chapter 9, 4.3 (TUF metadata), 6.1 (release procedure), DD-9-4 (where keys are kept), Chapter 11, 7 (`reference/`, `site/`, `tools/`), 7.1.

## Dependencies
- Lower blocks used: core-common (B-003 for SHA-256), core-store (`AtomicFile`, `Minisign` B-034), core-net (fetching the IANA bootstrap; the M-01 PC only), [core-ref](core-ref.md) (`Writer::write_bundle`, `diff_bundle`, `iana_bootstrap_diff`, `budget_check`, `mark_errata`, the `BundleSigner` trait, `SignerAdapter`, TUF verification), core-guidance (`placeholders`; checking the insertions in the sources).
- Dependency inversion: `BundleSigner` is defined by core-ref and implemented by this block (`SoftSigner`: a key file; `PivSigner`: YubiKey PIV, the PIN at every signature).
- Outside: git and gh (signed commits and pull requests), the hardware token (pcsclite), USB (M-02 never goes on the network). tauri-cli is not used (this block applies the update signature in the same form).
- Above: none. Two crates: `app-operator` (the library and the CLI `nrsd-operator`) and `app-operator-tauri` (the screen shell; identifier `jp.nrsd.c2pa4cosplayer.operator`; outside the workspace).

## Class diagram
```mermaid
classDiagram
  class Workspace {
    +open(clone) Workspace  %% REF-014 when reference/src is missing
    +src() Path  %% reference/src/
    +site() Path  %% site/ (source of the public page: reference/, tuf/, update/)
    +sources() Sources  %% tables YAML → JSON (schema filled in), Markdown and native formats verbatim
  }
  class Editor {
    +edit_table(ws, file, row_id, field, lang, value)  %% rows by id (L or url where there is none)
    +edit_text(ws, file, body)  %% front matter kept
    +validate(ws, schema) [Issue]  %% schema, three languages, front matter, insertions, terms version, placement
  }
  class BundleBuilder {
    +build(ws, schema, signer, issued_at, corrections) BuildReport  %% version+1; carries forward the previous version's correction rows; Writer::write_bundle → diff_bundle → budget_check
    +mark_errata(ws, signer, issued_at, items: [ErrataItem]) BuildReport  %% rewrites the index of the same version. fixed is that version. since of 0, at or above that version, or an unknown file is REF-017
    +write_dev_bundle(repo_root, out, issued_at) DevBundle  %% for development and tests. Builds the package and the TUF chain (root, targets, release, snapshot, timestamp) from the sources with fixed-seed keys. The shell's resources for preview builds and L4 while NRSD's root does not exist
  }
  class IanaBootstrap {
    +fetch(http, app_version) [(name, Json)]
    +diff(ws, fetched) [(name, Diff)]
    +accept(ws, fetched) [path]
  }
  class KeyFile {
    +key_id, signing
    +generate() KeyFile
    +save(path, password, comment)  %% minisign secret-key form (same as tauri signer generate); public key in path.pub
    +load(path, password) KeyFile  %% UPD-006
  }
  class SoftSigner {
    +new(key: KeyFile)  %% BundleSigner (Ed25519)
  }
  class PivSigner {
    +open(serial, pin)  %% feature piv; slot 9c, ECC P-256, attest
  }
  class TufRepo {
    +init_root(keys: RoleKeySet, signers, days)
    +rotate_root(keys, signers, days)  %% signed by both the old and the new keys
    +sign_targets(keys, signers, days)  %% only the delegations reference and release
    +sign_release(signers, days, dist: [ReleaseTarget])
    +sign_online(signers, expiry)  %% snapshot and timestamp (tuf-online)
    +tuf_set() TufSet
  }
  class ReleaseSigner {
    +verify_hashes(dir, sums) [name]  %% UPD-008
    +sign_update(key, artifact, version, unix) sig  %% Minisign::sign (B-034); comment timestamp/file/version
    +make_app_tar_gz(app_dir, dest) Path
    +make_update_json_pair(schema, version, notes, pub_date, github, mirror, artifacts) (Json, Json)
  }
  class Publisher {
    +export_usb(src, dest) Path  %% release/ and manifest-sha256.txt
    +verify_usb(dest) [path]  %% UPD-007
    +clear_usb(dest)
    +commit_and_pr(ws, message, opts) hash  %% git add, commit -S, push, gh pr create
  }
  class OperatorConfig {
    +clone, token, token_serial, update_key, offline_key, online_key
    +load() / save()
  }
  Editor ..> Workspace
  BundleBuilder ..> Workspace
  BundleBuilder ..> Editor
  BundleBuilder ..> SoftSigner
  BundleBuilder ..> PivSigner
  TufRepo ..> SoftSigner
  TufRepo ..> PivSigner
  ReleaseSigner ..> KeyFile
  SoftSigner ..> KeyFile
  Publisher ..> Workspace
```

## Bridges (operations owned by this block)
|No.|Operation|Counterpart|Origin|
|---|---|---|---|
|B-310|`SoftSigner` and `PivSigner` (the implementation of `BundleSigner`). M-01 calls core-ref's `write_bundle`, `diff_bundle`, `iana_bootstrap_diff`, `budget_check` and `mark_errata`, and `TufRepo` signs the TUF root, targets, release, snapshot and timestamp|core-ref|Chapter 8, 3.4; Chapter 9, 4.3|
|B-311|`ReleaseSigner` (the update signature through core-store's `Minisign`, `.app.tar.gz`, the update manifest)|core-store|Chapter 9, 4.3 and 6.1|

## Algorithms
- This block holds no algorithms. The form of the package and TUF verification are core-ref; hashes are core-common's B-003; the KDF of the key file is minisign's definition (scrypt; parameters from libsodium's pickparams) used as is.

## Data design
|Record or output|Form|Fields|Origin|
|---|---|---|---|
|`reference/src/` (repository)|YAML (tables; one table per file, the row key is `id` (`L` or `url` where there is none), `ja:`, `zh:`, `en:`), Markdown (long texts; one document, one language per file; `version` in the front matter, and `kind` for templates), native formats (the RDAP bootstrap, ClearURLs, VEX)|Chapter 1, 19|Chapter 1, 19|
|`site/` (repository; source of the public page)|`reference/<version>/`, `reference/latest.json`, `tuf/N.<role>.json`, `tuf/timestamp.json`, `update/latest.json` (for GitHub), `update/latest.mirror.json`|core-ref's form; Chapter 9, 4.3|Chapter 8, 3.4; Chapter 11, 7|
|Key files (the update key, the TUF offline key, the online key)|base64 of the minisign secret-key form (tauri's form); `.pub` beside it|`Ed`, `Sc`, `B2`, salt, opslimit, memlimit, key id, secret key, checksum (XORed with the passphrase stream)|Chapter 9, DD-9-4|
|USB carry-out|`release/` (`.sig`, the update manifest, `N.release.json`), `manifest-sha256.txt` (`<hex>  release/<relative path>`)|Chapter 1, 19|Chapter 1, 19|
|Settings on the operator's PC `operator.json` (under `jp.nrsd.c2pa4cosplayer.operator`)|JSON|Location of the clone, choice of token (primary or spare) and serial numbers, locations of the update key, the offline key and the online key files|Chapter 1, 19; Chapter 9, DD-9-4|
