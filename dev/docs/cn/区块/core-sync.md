# core-sync（业务。终端的链接与同步、已确认的对方与文件的直接交付）

## 承担的节
- [第2章 5.5 对方的添加（文件的交付）](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#55-对方的添加文书的交接)
- [第8章 5.4 终端之间的同步](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#54-终端之间的同步)
- 只读：第1章 10.10（QR的`link`・`contact`。形式为core-common）、第1章 12（中继的一览`relays.json`。形式为core-ref）、第8章 5.5（终端成为备份的存放处）。

## 依赖
- 下层：[core-common](core-common.md)（`Qr`・`AppUrl::Link`・`AppUrl::Contact`、`Clock`）、[core-store](core-store.md)（`Chain`：末端的交换与缺少行的追加・验证。`Settings::merge_remote`：不依赖终端的项目）、[core-net](core-net.md)（`Reachability`、`Scheduler`、`Limits::for_target`（Direct・Dht）、不使用中继的设置的读取）、[core-identity](core-identity.md)（`current`（个人根证书与签名用证书的链）、`Keystore`（以终端密钥`device_key`对随机数签名，以`export_keys`／`import_keys`在链接时交付密钥）、`IdentityStore::signer`（对随机数的JWS）・`reload`（收到密钥之后）、`Grants`（文件的导入）、`os_user_verify`）、[core-ref](core-ref.md)（`relays.json`、`BundleSource`的实现）、[core-work](core-work.md)（`Merge::merge_remote`）。
- 上层：[app-client](app-client.md)（G-18对方、G-20终端、启动时的`sync_now`、收到的文件・模板的通知）。[core-backup](core-backup.md)的`Device`的存放处由app-client以`backup_folder`连接。
- 与外部的边界B-335（直接连接：iroh的QUIC、公开的中继、pkarr的DHT）。不经过HTTP，故不使用core-net的`Http`。

## 类图
```mermaid
classDiagram
  class Node {
    +EndpointId id  %% 终端的公钥（Ed25519。与终端密钥相同）
    +start(env: SyncEnv, in_memory_blobs) Node  %% iroh的Endpoint与Router。ALPN c2pa4cosplayer/sync/2与iroh-blobs
    +publish()  %% 把自己的地址放入AddressLookup
    +connect(id, alpn) Conn  %% 经AddressLookup查询，以Limits::for_target(Direct)的时间截断
    +take_inbound() [Inbound]  %% 收到之物（app-client取走）
  }
  class AddressLookup {
    <<trait>>
    +publish(secret, addr)  %% pkarr的TXT _addr（relay=・addr=）。测试为内存
    +resolve(id) Option~EndpointAddr~
  }
  class PhraseDirectory {
    <<trait>>
    +publish(seed, node, ttl)  %% pkarr的TXT _c2pa（node=・exp=）。测试为内存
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
    +link_qr() AppUrl  %% 新终端出示（link）。等待被读取
    +link_phrase() CodePhrase  %% 新终端出示的口令
    +link_from(src: Qr | CodePhrase) Result~Device~  %% 确认之后，在同一连接上交付密钥（export_keys）与identity/
    +devices() [Device]  %% 上限5台（SYN-003）
    +remove_device(id) bool
    +announce_removed(removed) [DeviceId]  %% 向已链接的终端发送“已移除此终端”（第9章 2.3）
    +announce_removed_report(removed) [(DeviceId, Result)]  %% 每个终端的结果。也返回未送达的终端与连接地址无法读取的终端（SYN-001），由删除的一方列出
    +challenge(conn, opts) Verified  %% 证书链与对随机数签名的相互确认
  }
  class Device {
    +DeviceId id
    +String node  %% 公钥的hex
    +String name
    +Rfc3339 linked_at
    +Option~Rfc3339~ last_synced
  }
  class CodePhrase {
    +u16 number  %% 1〜999
    +u8 even  %% PGP词表的偶数词
    +u8 odd  %% 奇数词
    +new() CodePhrase
    +parse(text) Result~CodePhrase~  %% 形式不符则SYN-005
    +phrase() String  %% 123-apple-hazardous
    +seed() [u8;32]  %% Argon2id（m=64MiB、t=3、p=1）
  }
  class Pake {
    +pake_start(phrase) (state, msg)  %% SPAKE2（RFC 9382。对称）
    +pake_finish(state, msg) key
    +confirm_mac(key, label) [u8;32]
  }
  class Contacts {
    +contact_qr() AppUrl  %% contact
    +contact_passphrase() CodePhrase
    +add_contact(src: Qr | CodePhrase) Result~Peer~  %% Pending
    +safety_number(peer) String  %% 60位按5位×12
    +confirm(peer_id)
    +peers() [Peer]
    +remove(peer_id)
  }
  class Peer {
    +Uuid id
    +NoticeCode notice_code
    +String root_sha256
    +String root_cert  %% DER的base64（安全编号的来源）
    +String name
    +PeerState state  %% Pending | Confirmed
    +[PeerDevice] devices  %% 对方的终端（编号与公钥）
  }
  class SafetyNumber {
    <<trait>>
    +compute(mine, theirs) String  %% SHA-512 ×5200、前30字节
  }
  class Transfer {
    +send_document(peer_id, doc) Result~Queued~  %% 仅限已确认的对方（SYN-004）。送达前排队
    +send_template(peer_id, tpl: Path) Result~Queued~
    +outbox() [Queued]
    +flush() u32  %% 向可连接的对方发送。接收方得到Inbound（文件交给Grants::import，模板放入inbox/templates/）
  }
  class Sync {
    +sync_now() SyncReport  %% 依次与全部已链接的终端
    +sync_with(device) Result~SyncReport~  %% 末端 → 行 → 文件（blob）→ 模板・作业 → 设置 → 终端一览 → 参考信息的版本
    +backup_folder(device) Path  %% sync-out/<终端>/（交给对方的备份。收到之物放入peer-backups/<终端>/）
    +exchange_heads(conn) [(Stream, DeviceId, u64)]
  }
  class SyncReport {
    +[(DeviceId, u32)] rows_received
    +u32 blobs_received
    +[Conflict] conflicts  %% 同一device・seq而内容不同的行（第1章 8.3）
    +Option~u32~ bundle_version_offered  %% 对方的参考信息的版本（PeerBundleSource即BundleSource）
    +[(DeviceId, String)] failed  %% 按终端的失败编号
  }
  class Blobs {
    +add_file(store, path, name) BlobRef  %% iroh-blobs（BLAKE3）
    +fetch_to(endpoint, store, peer, blake3, dest)  %% 可从中途继续。中断则SYN-007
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

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-260|`Link`（`link_qr`・`link_phrase`・`link_from`・`devices`・`remove_device`・`announce_removed`・`announce_removed_report`）|app-client|第8章 5.4、第10章 G-20|
|B-261|`Contacts`（QR・口令・添加・安全编号・确认・一览・删除）|app-client|第2章 5.5|
|B-262|`Transfer::send_document`（收到之物交给`Grants::import`）|app-client|第2章 5.5|
|B-263|`Transfer::send_template`|app-client|第8章 5.4|
|B-264|`Sync::sync_now`・`sync_with`、`backup_folder(device)`、`Node`（`start`・`take_inbound`）|app-client|第8章 5.4|

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`SafetyNumber`|Signal方式（版本0、个人根证书的SPKI、声明码 → SHA-512 ×5200 → 30位×2 → 60位）|固定|第2章 5.5|
|`CodePhrase`|Magic Wormhole的形式。以Argon2id生成Ed25519的种子，在pkarr（BEP 44）记录10分钟|固定|第8章 5.4|
|`Pake`|SPAKE2（RFC 9382）|固定|第8章 5.4|
|传输|QUIC的直接连接（iroh），中继只用于NAT打洞，大的内容用iroh-blobs（BLAKE3）|不使用中继的设置（G-20）|第8章 5.4|

## 数据设计
|记录|形式|栏|由来|
|---|---|---|---|
|`peers.json`（`nrsd.peers/1`。最上层。包含在备份中・不同步）|JSON|终端：`Device`的栏（终端编号、公钥的hex、名称、链接的日期时间、最后同步的日期时间）。对方：`Peer`的栏（编号、声明码、根证书的SHA-256、根证书（DER的base64）、名称、状态、确认的日期时间、已知的终端编号与公钥）。终端一览在同步中由终端之间比对并补足缺少的终端（`Devices`）|第8章 2.1、5.4、第2章 5.5|
|`state/outbox/<对方编号>/<UUID v7>.json`（`nrsd.outbox/1`）|文件・模板的队列（按对方）|发送对象、种类（document／template）、SHA-256、创建的日期时间、正文（文件的JSON）或放在旁边的模板文件名|第2章 5.5|
|终端密钥（密钥存储。core-identity）|—|iroh的`NodeId`的秘密密钥由终端密钥（第2章 7.1）导出|第2章 7.1、第8章 5.4|
|线路上的形式|CBOR（ALPN `c2pa4cosplayer/sync/2`。2026-12-10增加行之后的身份互报`IdentityHello`・`WantIdentity`・`Identity`时提升了版本。长度u32 BE＋CBOR。在1条双向流上请求与应答）|确认：`Hello`（角色、终端编号、名称、证书链、随机数、QR的随机数、是否用口令、地址）、`PakeMsg`・`PakeConfirm`、`Prove`（JWS与终端密钥的签名）、`Accept`／`Reject`。链接：`Keys`。同步：`Heads`、`WantRows`・`Rows`・`RowsResult`、`Files`・`WantFiles`・`Blobs`（BLAKE3的引用。名称为`file:`・`backup:`・`tpl:`・`session:`・`bundle:`）・`Received`、`Tpls`、`Sessions`、`Devices`、`Settings`、`BundleOffer`、`Removed`。对方：`Doc`・`DocResult`、`Blobs`（`tpl:`）。结束：`Done`|第8章 5.4|
