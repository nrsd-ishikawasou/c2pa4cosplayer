# core-sync (business; linking and syncing devices, confirmed contacts and direct handover of documents)

## Sections taken
- [Chapter 2, 5.5 Adding a contact (handing over documents)](../../../../docs/en/design/02_Basic Design_Signing Information and Matching.md#55-adding-contacts-handover-of-documents)
- [Chapter 8, 5.4 Syncing between devices](../../../../docs/en/design/08_Basic Design_Repository and Data Management.md#54-device-to-device-synchronization)
- Read-only: Chapter 1, 10.10 (the QR `link` and `contact`; the form is core-common), Chapter 1, 12 (the relay list `relays.json`; the form is core-ref), Chapter 8, 5.5 (a device as a backup location).

## Dependencies
- Below: [core-common](core-common.md) (`Qr`, `AppUrl::Link`, `AppUrl::Contact`, `Clock`), [core-store](core-store.md) (`Chain`: exchanging heads and appending and verifying missing rows. `Settings::merge_remote`: device-independent items), [core-net](core-net.md) (`Reachability`, `Scheduler`, `Limits::for_target` (Direct, Dht), reading the no-relay setting), [core-identity](core-identity.md) (`current` (the chain of the personal root and signing certificate), `Keystore` (signing nonces with the device key `device_key`; handing over keys at linking with `export_keys` / `import_keys`), `IdentityStore::signer` (the JWS over the nonce) and `reload` (after receiving the keys), `Grants` (importing documents), `os_user_verify`), [core-ref](core-ref.md) (`relays.json`, the implementation of `BundleSource`), [core-work](core-work.md) (`Merge::merge_remote`).
- Above: [app-client](app-client.md) (G-18 contacts, G-20 devices, `sync_now` at start, notifications of arrived documents and templates). The location of [core-backup](core-backup.md)'s `Device` is wired by app-client via `backup_folder`.
- Boundary with the outside B-335 (direct connection: iroh's QUIC, public relays, the pkarr DHT). HTTP does not pass through it, so core-net's `Http` is not used.

## Class diagram
```mermaid
classDiagram
  class Node {
    +EndpointId id  %% the device's public key (Ed25519; the same as the device key)
    +start(env: SyncEnv, in_memory_blobs) Node  %% iroh's Endpoint and Router. ALPN c2pa4cosplayer/sync/2 and iroh-blobs
    +publish()  %% places its own address in AddressLookup
    +connect(id, alpn) Conn  %% looks up via AddressLookup; cut off by Limits::for_target(Direct)
    +take_inbound() [Inbound]  %% what was received (collected by app-client)
  }
  class AddressLookup {
    <<trait>>
    +publish(secret, addr)  %% pkarr TXT _addr (relay=, addr=). Memory in tests
    +resolve(id) Option~EndpointAddr~
  }
  class PhraseDirectory {
    <<trait>>
    +publish(seed, node, ttl)  %% pkarr TXT _c2pa (node=, exp=). Memory in tests
    +resolve(seed) Option~EndpointId~
    +remove(seed)
  }
  class Inbound {
    <<enum>>
    Linked(Device)
    ContactPending(Peer)
    Document(ImportResult)
    Template(Path)
    Removed(DeviceId)
    BundleOffered(u32)
  }
  class Link {
    +link_qr() AppUrl  %% shown by the new device (link); waits until read
    +link_phrase() CodePhrase  %% the passphrase the new device shows
    +link_from(src: Qr | CodePhrase) Result~Device~  %% after the check, hands over the keys (export_keys) and identity/ over the same connection
    +devices() [Device]  %% at most 5 devices (SYN-003)
    +remove_device(id) bool
    +announce_removed(removed) [DeviceId]  %% sends "this device was removed" to the linked devices (Chapter 9, 2.3)
    +announce_removed_report(removed) [(DeviceId, Result)]  %% the result per device. Also returns devices it did not reach and devices whose address cannot be read (SYN-001), and the erasing side lists them
    +challenge(conn, opts) Verified  %% mutual check of the certificate chain and signatures over nonces
  }
  class Device {
    +DeviceId id
    +String node  %% hex of the public key
    +String name
    +Rfc3339 linked_at
    +Option~Rfc3339~ last_synced
  }
  class CodePhrase {
    +u16 number  %% 1 to 999
    +u8 even  %% even word of the PGP word list
    +u8 odd  %% odd word
    +new() CodePhrase
    +parse(text) Result~CodePhrase~  %% SYN-005 if the form is wrong
    +phrase() String  %% 123-apple-hazardous
    +seed() [u8;32]  %% Argon2id (m=64MiB, t=3, p=1)
  }
  class Pake {
    +pake_start(phrase) (state, msg)  %% SPAKE2 (RFC 9382; symmetric)
    +pake_finish(state, msg) key
    +confirm_mac(key, label) [u8;32]
  }
  class Contacts {
    +contact_qr() AppUrl  %% contact
    +contact_passphrase() CodePhrase
    +add_contact(src: Qr | CodePhrase) Result~Peer~  %% Pending
    +safety_number(peer) String  %% 60 digits as 5 digits x 12
    +confirm(peer_id)
    +peers() [Peer]
    +remove(peer_id)
  }
  class Peer {
    +Uuid id
    +NoticeCode notice_code
    +String root_sha256
    +String root_cert  %% base64 of the DER (the source of the safety number)
    +String name
    +PeerState state  %% Pending | Confirmed
    +[PeerDevice] devices  %% the counterpart's devices (number and public key)
  }
  class SafetyNumber {
    <<trait>>
    +compute(mine, theirs) String  %% SHA-512 x 5200, first 30 bytes
  }
  class Transfer {
    +send_document(peer_id, doc) Result~Queued~  %% confirmed contacts only (SYN-004); queued until it arrives
    +send_template(peer_id, tpl: Path) Result~Queued~
    +outbox() [Queued]
    +flush() u32  %% sends to reachable contacts. The receiving side gets Inbound (documents to Grants::import, templates to inbox/templates/)
  }
  class Sync {
    +sync_now() SyncReport  %% all linked devices in turn
    +sync_with(device) Result~SyncReport~  %% heads, then rows, then files (blobs), then templates and sessions, then settings, then the device list, then the reference version
    +backup_folder(device) Path  %% sync-out/<device>/ (backups to hand over; received ones go to peer-backups/<device>/)
    +exchange_heads(conn) [(Stream, DeviceId, u64)]
  }
  class SyncReport {
    +[(DeviceId, u32)] rows_received
    +u32 blobs_received
    +[Conflict] conflicts  %% rows with the same device and seq but different content (Chapter 1, 8.3)
    +Option~u32~ bundle_version_offered  %% the counterpart's reference information version (PeerBundleSource is the BundleSource)
    +[(DeviceId, String)] failed  %% failure number per device
  }
  class Blobs {
    +add_file(store, path, name) BlobRef  %% iroh-blobs (BLAKE3)
    +fetch_to(endpoint, store, peer, blake3, dest)  %% resumes midway; SYN-007 when cut off
  }
  Node ..> AddressLookup
  Link ..> Node
  Link ..> CodePhrase
  Link ..> Pake
  Link ..> PhraseDirectory
  Link --> Device
  Contacts ..> Node
  Contacts ..> CodePhrase
  Contacts ..> SafetyNumber
  Contacts --> Peer
  Transfer ..> Node
  Sync ..> Node
  Sync ..> Blobs
  Node --> Inbound
```

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-260|`Link` (`link_qr`, `link_phrase`, `link_from`, `devices`, `remove_device`, `announce_removed`, `announce_removed_report`)|app-client|Chapter 8, 5.4; Chapter 10, G-20|
|B-261|`Contacts` (QR, passphrase, add, safety number, confirm, list, remove)|app-client|Chapter 2, 5.5|
|B-262|`Transfer::send_document` (what arrives goes to `Grants::import`)|app-client|Chapter 2, 5.5|
|B-263|`Transfer::send_template`|app-client|Chapter 8, 5.4|
|B-264|`Sync::sync_now`, `sync_with`, `backup_folder(device)`, `Node` (`start`, `take_inbound`)|app-client|Chapter 8, 5.4|

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`SafetyNumber`|The Signal method (version 0, the personal root's SPKI, the notice code, then SHA-512 x 5200, then 30 digits x 2, then 60 digits)|Fixed|Chapter 2, 5.5|
|`CodePhrase`|The form of Magic Wormhole. An Ed25519 seed by Argon2id, a 10-minute record on pkarr (BEP 44)|Fixed|Chapter 8, 5.4|
|`Pake`|SPAKE2 (RFC 9382)|Fixed|Chapter 8, 5.4|
|Transfer|Direct QUIC connection (iroh); relays only for NAT hole punching; large things via iroh-blobs (BLAKE3)|The no-relay setting (G-20)|Chapter 8, 5.4|

## Data design
|Record|Form|Fields|Origin|
|---|---|---|---|
|`peers.json` (`nrsd.peers/1`; top level; included in backups, not synced)|JSON|Devices: the fields of `Device` (device number, hex of the public key, name, date/time linked, date/time last synced). Contacts: the fields of `Peer` (id, notice code, SHA-256 of the root, the root certificate (base64 of the DER), name, state, date/time confirmed, known device numbers and public keys). During sync the devices compare their lists and add missing devices (`Devices`)|Chapter 8, 2.1 and 5.4; Chapter 2, 5.5|
|`state/outbox/<contact id>/<UUID v7>.json` (`nrsd.outbox/1`)|Queue of documents and templates (per contact)|Recipient, kind (document / template), SHA-256, date/time created, body (the document JSON) or the file name of the template placed next to it|Chapter 2, 5.5|
|Device key (keystore; core-identity)|—|The secret key of iroh's `NodeId` is derived from the device key (Chapter 2, 7.1)|Chapter 2, 7.1; Chapter 8, 5.4|
|Wire form|CBOR (ALPN `c2pa4cosplayer/sync/2`; the version was raised on 2026-12-10 when the identity exchange after the rows (`IdentityHello`, `WantIdentity`, `Identity`) was added; length as u32 BE plus CBOR; request and reply on one bidirectional stream)|Check: `Hello` (role, device number, name, certificate chain, nonce, QR nonce, whether a passphrase is used, address), `PakeMsg`, `PakeConfirm`, `Prove` (the JWS and the device-key signature), `Accept` / `Reject`. Linking: `Keys`. Sync: `Heads`, `WantRows`, `Rows`, `RowsResult`, `Files`, `WantFiles`, `Blobs` (BLAKE3 references; names are `file:`, `backup:`, `tpl:`, `session:`, `bundle:`), `Received`, `Tpls`, `Sessions`, `Devices`, `Settings`, `BundleOffer`, `Removed`. Contacts: `Doc`, `DocResult`, `Blobs` (`tpl:`). End: `Done`|Chapter 8, 5.4|
