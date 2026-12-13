# core-sync（業務。端末のリンクと同期、確認済みの相手と書類の直接の受け渡し）

## 受ける節
- [第2章 5.5 相手の追加（書類の受け渡し）](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#55-相手の追加書類の受け渡し)
- [第8章 5.4 端末どうしの同期](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#54-端末どうしの同期)
- 読むだけ：第1章 10.10（QR の `link`・`contact`。形は core-common）、第1章 12（中継の一覧 `relays.json`。形は core-ref）、第8章 5.5（端末が控えの置き場になる）。

## 依存
- 下：[core-common](core-common.md)（`Qr`・`AppUrl::Link`・`AppUrl::Contact`、`Clock`）、[core-store](core-store.md)（`Chain`：先端の交換と足りない行の追記・検証。`Settings::merge_remote`：端末に依らない項目）、[core-net](core-net.md)（`Reachability`、`Scheduler`、`Limits::for_target`（Direct・Dht）、中継を使わない設定の読み）、[core-identity](core-identity.md)（`current`（個人のルートと署名用の証明書の連なり）、`Keystore`（端末の鍵 `device_key` で乱数への署名、`export_keys`／`import_keys` でリンクの時の鍵の受け渡し）、`IdentityStore::signer`（乱数への JWS）・`reload`（鍵を受けた後）、`Grants`（書類の取り込み）、`os_user_verify`）、[core-ref](core-ref.md)（`relays.json`、`BundleSource` の実装）、[core-work](core-work.md)（`Merge::merge_remote`）。
- 上：[app-client](app-client.md)（G-18 相手、G-20 端末、起動時の `sync_now`、届いた書類・テンプレートの知らせ）。[core-backup](core-backup.md) の `Device` の置き場は app-client が `backup_folder` でつなぐ。
- 外部との境界 B-335（直接の接続：iroh の QUIC、公開の中継、pkarr の DHT）。HTTP は通らないので core-net の `Http` は使わない。

## クラス図
```mermaid
classDiagram
  class Node {
    +EndpointId id  %% 端末の公開鍵（Ed25519。端末の鍵と同じ）
    +start(env: SyncEnv, in_memory_blobs) Node  %% iroh の Endpoint と Router。ALPN c2pa4cosplayer/sync/2 と iroh-blobs
    +publish()  %% 自分の番地を AddressLookup に置く
    +connect(id, alpn) Conn  %% AddressLookup で引き、Limits::for_target(Direct) の時間で切る
    +take_inbound() [Inbound]  %% 受け取った物（app-client が引き取る）
  }
  class AddressLookup {
    <<trait>>
    +publish(secret, addr)  %% pkarr の TXT _addr（relay=・addr=）。試験は記憶
    +resolve(id) Option~EndpointAddr~
  }
  class PhraseDirectory {
    <<trait>>
    +publish(seed, node, ttl)  %% pkarr の TXT _c2pa（node=・exp=）。試験は記憶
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
    +link_qr() AppUrl  %% 新しい端末に出す（link）。読まれるまで待つ
    +link_phrase() CodePhrase  %% 新しい端末が出す合い言葉
    +link_from(src: Qr | CodePhrase) Result~Device~  %% 確かめの後、鍵（export_keys）と identity/ を同じ接続で渡す
    +devices() [Device]  %% 上限5台（SYN-003）
    +remove_device(id) bool
    +announce_removed(removed) [DeviceId]  %% 「この端末を外した」をリンクした端末に送る（第9章 2.3）
    +announce_removed_report(removed) [(DeviceId, Result)]  %% 端末ごとの成否。届かなかった端末とつなぎ先の読めない端末（SYN-001）も返し、消す側が一覧に出す
    +challenge(conn, opts) Verified  %% 証明書の連なりと乱数への署名の相互の確かめ
  }
  class Device {
    +DeviceId id
    +String node  %% 公開鍵の hex
    +String name
    +Rfc3339 linked_at
    +Option~Rfc3339~ last_synced
  }
  class CodePhrase {
    +u16 number  %% 1〜999
    +u8 even  %% PGP の語表の偶数の語
    +u8 odd  %% 奇数の語
    +new() CodePhrase
    +parse(text) Result~CodePhrase~  %% 形が違えば SYN-005
    +phrase() String  %% 123-apple-hazardous
    +seed() [u8;32]  %% Argon2id（m=64MiB、t=3、p=1）
  }
  class Pake {
    +pake_start(phrase) (state, msg)  %% SPAKE2（RFC 9382。対称）
    +pake_finish(state, msg) key
    +confirm_mac(key, label) [u8;32]
  }
  class Contacts {
    +contact_qr() AppUrl  %% contact
    +contact_passphrase() CodePhrase
    +add_contact(src: Qr | CodePhrase) Result~Peer~  %% Pending
    +safety_number(peer) String  %% 60桁を5桁×12
    +confirm(peer_id)
    +peers() [Peer]
    +remove(peer_id)
  }
  class Peer {
    +Uuid id
    +NoticeCode notice_code
    +String root_sha256
    +String root_cert  %% DER の base64（安全番号の元）
    +String name
    +PeerState state  %% Pending | Confirmed
    +[PeerDevice] devices  %% 相手の端末（番号と公開鍵）
  }
  class SafetyNumber {
    <<trait>>
    +compute(mine, theirs) String  %% SHA-512 ×5200、先頭30バイト
  }
  class Transfer {
    +send_document(peer_id, doc) Result~Queued~  %% 確認済みの相手だけ（SYN-004）。届くまで待ち行列
    +send_template(peer_id, tpl: Path) Result~Queued~
    +outbox() [Queued]
    +flush() u32  %% つながる相手に送る。届いた側は Inbound（書類は Grants::import、テンプレートは inbox/templates/）
  }
  class Sync {
    +sync_now() SyncReport  %% リンクした端末の全部と順に
    +sync_with(device) Result~SyncReport~  %% 先端 → 行 → ファイル（blob）→ テンプレート・作業 → 設定 → 端末の一覧 → 参照情報の版
    +backup_folder(device) Path  %% sync-out/<端末>/（相手へ渡す控え。受けた物は peer-backups/<端末>/）
    +exchange_heads(conn) [(Stream, DeviceId, u64)]
  }
  class SyncReport {
    +[(DeviceId, u32)] rows_received
    +u32 blobs_received
    +[Conflict] conflicts  %% 同じ device・seq で中身が違う行（第1章 8.3）
    +Option~u32~ bundle_version_offered  %% 相手の参照情報の版（PeerBundleSource が BundleSource）
    +[(DeviceId, String)] failed  %% 端末ごとの失敗の番号
  }
  class Blobs {
    +add_file(store, path, name) BlobRef  %% iroh-blobs（BLAKE3）
    +fetch_to(endpoint, store, peer, blake3, dest)  %% 途中から再開。切れたら SYN-007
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

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-260|`Link`（`link_qr`・`link_phrase`・`link_from`・`devices`・`remove_device`・`announce_removed`・`announce_removed_report`）|app-client|第8章 5.4、第10章 G-20|
|B-261|`Contacts`（QR・合い言葉・追加・安全番号・確認・一覧・削除）|app-client|第2章 5.5|
|B-262|`Transfer::send_document`（届いたものは `Grants::import` へ）|app-client|第2章 5.5|
|B-263|`Transfer::send_template`|app-client|第8章 5.4|
|B-264|`Sync::sync_now`・`sync_with`、`backup_folder(device)`、`Node`（`start`・`take_inbound`）|app-client|第8章 5.4|

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`SafetyNumber`|Signal 方式（版 0、個人のルートの SPKI、告知コード → SHA-512 ×5200 → 30桁 ×2 → 60桁）|固定|第2章 5.5|
|`CodePhrase`|Magic Wormhole の形。Argon2id で Ed25519 の種、pkarr（BEP 44）に10分の記録|固定|第8章 5.4|
|`Pake`|SPAKE2（RFC 9382）|固定|第8章 5.4|
|転送|QUIC の直接の接続（iroh）、中継は NAT の穴あけだけ、大きいものは iroh-blobs（BLAKE3）|中継を使わない設定（G-20）|第8章 5.4|

## データ設計
|記録|形|欄|由来|
|---|---|---|---|
|`peers.json`（`nrsd.peers/1`。最上位。控えに含む・同期しない）|JSON|端末：`Device` の欄（端末の番号、公開鍵の hex、名前、リンクした日時、最後に同期した日時）。相手：`Peer` の欄（番号、告知コード、ルートの SHA-256、ルートの証明書（DER の base64）、名前、状態、確認の日時、知っている端末の番号と公開鍵）。端末の一覧は同期の中で端末どうしが突き合わせて足りない端末を足す（`Devices`）|第8章 2.1、5.4、第2章 5.5|
|`state/outbox/<相手の番号>/<UUID v7>.json`（`nrsd.outbox/1`）|書類・テンプレートの待ち行列（相手ごと）|送り先、種類（document／template）、SHA-256、作った日時、本文（書類の JSON）か隣に置いたテンプレートのファイル名|第2章 5.5|
|端末の鍵（鍵保管。core-identity）|—|iroh の `NodeId` の秘密鍵は端末の鍵（第2章 7.1）から導く|第2章 7.1、第8章 5.4|
|線上の形|CBOR（ALPN `c2pa4cosplayer/sync/2`。2026-12-10 に行の後の身元の名乗り合い `IdentityHello`・`WantIdentity`・`Identity` を足して版を上げた。長さ u32 BE ＋ CBOR。1本の双方向ストリームで要求と応答）|確かめ：`Hello`（役割、端末の番号、名前、証明書の連なり、乱数、QR の乱数、合い言葉の有無、番地）、`PakeMsg`・`PakeConfirm`、`Prove`（JWS と端末の鍵の署名）、`Accept`／`Reject`。リンク：`Keys`。同期：`Heads`、`WantRows`・`Rows`・`RowsResult`、`Files`・`WantFiles`・`Blobs`（BLAKE3 の参照。名前は `file:`・`backup:`・`tpl:`・`session:`・`bundle:`）・`Received`、`Tpls`、`Sessions`、`Devices`、`Settings`、`BundleOffer`、`Removed`。相手：`Doc`・`DocResult`、`Blobs`（`tpl:`）。終わり：`Done`|第8章 5.4|
