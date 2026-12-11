# core-store（基础）

## 承担的节
- [第1章 8.1 数据的一览](../../../../docs/cn/design/01_基本设计书_整体结构.md#81-数据的一览)、[8.3 格式与版本](../../../../docs/cn/design/01_基本设计书_整体结构.md#83-格式与版本)、[8.4 保留与删除](../../../../docs/cn/design/01_基本设计书_整体结构.md#84-保留与删除)、[9.1 各OS的存放位置](../../../../docs/cn/design/01_基本设计书_整体结构.md#91-各操作系统的存放位置)、[10.1 数据的模型](../../../../docs/cn/design/01_基本设计书_整体结构.md#101-数据的模型)、[10.2 保存](../../../../docs/cn/design/01_基本设计书_整体结构.md#102-保存)、[10.8 语言与国家](../../../../docs/cn/design/01_基本设计书_整体结构.md#108-语言与国家)、[10.9 版本的兼容性](../../../../docs/cn/design/01_基本设计书_整体结构.md#109-版本的兼容)
- [第8章 2.1 配置](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#21-配置)、[2.2 不出终端之外的事项](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#22-不离开终端)、[4 完整性](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#4-完整性)、[6.1 终端容量的参考](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#61-终端容量的估计)
- [第9章 4.4 记录格式的迁移](../../../../docs/cn/design/09_基本设计书_分发与更新.md#44-记录格式的迁移)、[第10章 10 设置](../../../../docs/cn/design/10_基本设计书_界面与设计.md#10-设置)
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：[core-common](core-common.md)（替换 B-017、SHA-256与十六进制 B-003、时钟 B-006、错误编号）。
- 依赖的反转：`RecordSigner`由本区块定义，core-identity实现并传入（签名・自身的根证书・终端编号）。记录的迁移函数也是同样形式：规定正文的区块用`Schema::register_migration`登记，本区块只按版本顺序调用（第9章 4.4。2026-10-11）。反方向上，本区块的`Schema`实现core-common定义的记录验证接口`RecordCheck`（B-018）（2026-12-09）。

## 类图
```mermaid
classDiagram
  class Paths {
    +data_dir() Path
    +cache_dir() Path
    +log_dir() Path
    +state_dir() Path  %% data之下的state/
    +ensure_layout()  %% 创建第8章 2.1的文件夹
  }
  class AtomicFile {
    <<module>>
    +rename_final(temp, final) Result  %% 已存在则STO-011。操作系统的不覆盖替换（Linux为RENAME_NOREPLACE，macOS为RENAME_EXCL，不能用时为硬链接，Windows为不带REPLACE_EXISTING而带WRITE_THROUGH的MoveFileExW。core-common B-017）
  }
  class Jcs {
    <<module>>
    +canonicalize(json) Bytes  %% RFC 8785。组件（serde_json_canonicalizer）
    +canonicalize_ref(json) Bytes  %% 自制的最小实现。CI中确认两者一致与RFC的测试向量
  }
  class Minisign {
    +PublicKey::parse(text) PublicKey  %% 与tauri的pubkey相同的形式（密钥文件全文的base64）
    +SignatureBox::parse(text) SignatureBox  %% Ed（原文）与ED（BLAKE2b-512的预哈希）
    +verify(pk, sig, content) Result  %% 密钥编号・正文・trusted comment三项（UPD-003）
    +sign(secret, key_id, content, trusted_comment) String  %% app-operator与测试
  }
  class Jws {
    +Header protected  %% alg: ES256、x5c（签名用与个人根证书）、sigT（JAdES）
    +Bytes signature  %% detached。正文为JCS的输出
    +x5c_der(jws) [Cert]  %% 头部的证书链
    +spki_der_of(cert) Bytes  %% 证书的公钥（声明码的来源）
    +cert_signed_by(cert, issuer) bool  %% 签名用证书是否由个人根证书签发
  }
  class RecordSigner {
    <<trait>>
    +sign(bytes) Jws
    +own_roots() [Cert]
    +device_id() DeviceId
  }
  class ChainRead {
    +[Row] rows
    +Option~u64~ broken_after  %% “链已断”的标记（prev不符或被隔离的最初一行的seq。之后的行仍可读）
    +bool newer  %% 有正文版本比自己新的行（不确认而保留。不向该stream追加）
  }
  class Chain {
    +with_clock(paths, signer, schema, clock: ClockSource) Chain
    +append(stream, body: Json) Row  %% 迁移失败后拒绝（STO-013）。不能保留时钟的编号则不写
    +read(stream) ChainRead  %% 旧版本的正文在读取时由登记的迁移转换，并以最新的形式确认（不符则隔离）
    +head(stream) Hash
    +verify(stream) ChainReport  %% 启动时从末端开始（第8章 4。在Startup中只从已验证的行之后）。只隔离签名、形式不正的行，prev不符仅加标记
    +read_merged(streams: [stream]) MergedRead  %% 把含其他终端副本的多条链按时钟与单调编号排成1条。排好的行与有无“链断开”标记（案件的状况行。core-case）
    +all_streams() [stream]
    +inspect(stream) ChainReport  %% 不隔离只报告（在导入的临时位置）
    +snapshot_stream(stream, into) [SnapFile]  %% B-035。在stream的锁下复制组
    +own_tip(device) Option~OwnTip~  %% 该终端的行中单调编号（clock.mono）最大的行（app-client传给Clock::raise_floor）
    +quarantine(stream, seq)
    +merge_rows(stream, rows: [Row]) MergeReport  %% 其他终端的行进入该终端的stream。不接续末端的行不添加
    +sign_embedded(json) Json
    +verify_embedded(json) EmbeddedSigner
  }
  class ClockSource {
    <<enum>>
    Shared(Arc~Clock~)  %% 每个App一个时钟（core-common B-006）
    Own(Clock)  %% 测试与工具
  }
  class OwnTip {
    +u64 mono  %% 按终端的单调编号（行的seq是stream内的编号，是另一回事）
    +Rfc3339 wall
  }
  class Row {
    +Hash prev
    +u64 seq
    +DeviceId device
    +ClockStamp clock  %% core-common B-006
    +Json body
    +Jws sig
    +stored_bytes() Bytes  %% 保存的字节序列（同步时发送）
  }
  class Head {
    +u64 seq
    +Hash last_bytes_sha256
    +Jws sig
  }
  class EmbeddedSigner {
    +Cert signer_root
    +NoticeCode notice_code
  }
  class MergeReport {
    +u32 added
    +[Conflict] conflicts
  }
  class MergePolicy {
    <<trait>>
    +resolve(local: Row, remote: Row) Resolution
  }
  class Schema {
    +read_record(path, name) Option~RecordRead~  %% 记录的读取入口（整体实现设计书 4.2）。旧版本在内存中提升为最新，无法读取的移开到.bad并为STO-002
    +write_record(path, schema_id, json) Result  %% 记录的写入入口。只写最新版本、形式的验证、不覆盖新版本（STO-005）、迁移失败后拒绝
    +RecordCheck  %% core-common B-018的实现（形式的确认・最新版本・是否可写）
    +version_of(json) Version
    +register_migration(name, from, to, f)  %% 由所有者登记（第9章 4.4）
    +missing_migrations() [(name, from)]  %% 到达不了最新的旧版本。app-client的测试确认其为空
    +migrate_all(paths, app_version) MigrationReport  %% 第9章 4.4：还原中途崩溃的副本 → 登记遗漏的确认 → 旧版本形式的确认（不符的移到.bad） → 空闲 → 每次的副本 → 迁移 → 验证 → 完成标记与state/last-version。失败时只还原该次的副本，此后只读
    +schema_json(schema_id) bytes
    +list() [SchemaId]
  }
  class RecordRead {
    +Json value
    +u32 from  %% 读取时的版本
    +bool newer  %% 比自己新的版本。只读
  }
  class SettingEntry {
    +Value value
    +Rfc3339 updated_at
    +DeviceId device
  }
  class Settings {
    +get(key) Value
    +set(key, value)  %% 附updated_at与device保存
    +all() Map  %% 已保存的全部项目（备份・同步・设置画面）
    +is_device_scoped(key) bool  %% device.的前缀
    +merge_remote(entries: [SettingEntry])  %% 不依赖终端的项目取较新者（第10章 10）
    +adopt_remote(entries: [SettingEntry])  %% 不依赖终端的项目改为对方的（备份的新终端・替换的导入）
    +KEYS [key]  %% defaults表的全部键
    +default_for(key) Value  %% 第10章 10的表的固定默认值
  }
  class RunMarker {
    +start()
    +clean_exit()
    +last_exit_was_clean() bool
  }
  class SafeArchive {
    +zip_write(entries, limits) Path
    +zip_write_paths(files, limits) Path  %% 不载入内存，从文件流入
    +zip_read(path, limits) [Entry]
    +zip_entries(reader: Read+Seek, limits, f)  %% 流式的口。把项目逐个交给f（不载入内存）
  }
  class Snapshot {
    <<module>>
    +take(chain, into, want, append_only) Snapshot  %% B-035。链末端一览 → 链的组 → 其他。硬链接，不行则复制。追加的记录到最后的换行为止
    +[SnapFile] files  %% rel, path, size, mtime_ns, linked
  }
  class ZipLimits {
    +u32 max_entries
    +u64 max_total_bytes
  }
  class Retention {
    +sweep() [Removed]  %% 启动时：日志90天、崩溃时的报告10件・30天、缩小图像超过1GB、迁移的副本（自完成标记起30天。没有标记的不删除）、残留的临时文件（~$*.tmp。sessions/与输出文件夹不在对象内）
    +sweep_assets(unreferenced: [Hash]) [Removed]  %% 仅在备份归并时（第1章 8.4）。候选由core-backup从core-work收集
  }
  class WorkIndex {
    +open(chain) WorkIndex  %% 首次使用时把副本读入内存，并从链折叠大小有变化的stream
    +add(entry)  %% 追加作品数据后由core-sign调用。只改变内存
    +lookup(work_id) Location  %% 行为链的行的seq
    +lookup_by_hash(sha256) [WorkId]
    +lookup_by_text_hash(sha256) [WorkId]  %% 从所用的文字文件（订正版的列举。第5章 2.4）
    +flush()  %% 从链重读追加过的stream并写入副本（导出批处理结束时由app-client调用）
    +invalidate()  %% 丢弃内存（恢复后与经同步收到行后由app-client调用）
    +verify() IndexReport  %% 全部验证时与链核对（整体实现设计书 4.1）。读链期间不持有锁
    +rebuild() u64
  }
  class SessionLock {
    +acquire(dir) Lock  %% 释放时由操作系统解锁（第1章 10.2。不持有is_stale）
  }
  class Space {
    <<module>>
    +free_space(path) u64
    +low(paths) Option~u64~  %% 低于第8章 6.1的空闲1GB则为空闲字节数（通知由app-client）
  }
  class Startup {
    <<module>>
    +verify_all_on_startup(paths, chain, index) StartupReport  %% index为调用方的索引（备份的确认传入临时副本的索引）。从末端开始。把日期时间放在state/last-verify，每天至多1次。全部验证时也运行 WorkIndex::verify（第8章 4。2026-10-11）
  }
  Chain --> Row
  Chain --> Head
  Chain --> ChainRead
  Chain --> ClockSource
  Chain --> OwnTip
  Chain ..> RecordSigner
  Chain ..> Jcs
  Chain ..> Jws
  Chain ..> MergePolicy
  Chain ..> Schema
  Schema --> RecordRead
  Settings --> SettingEntry
  Settings ..> Schema
  WorkIndex --> Chain
  Startup ..> Chain
  Startup ..> WorkIndex
  Retention ..> Paths
  SafeArchive ..> ZipLimits
  Snapshot ..> Chain
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-020|`Paths`|全部写入者、app-client|第1章 9.1、第8章 2.1|
|B-021|`AtomicFile::rename_final`（输出的确定。已存在则不覆盖。2026-12-09）。不验证记录就替换的`atomic_write`已从桥中移除：记录用B-024的写入入口，不是记录的文件用core-common的B-017。2026-12-10迁移了最后的调用方（app-operator・sync）并删除|sign|第1章 10.2|
|B-022|`Chain`（追加・读取・验证・末端・隔离・对齐・JSON内的签名、全部stream的列举`all_streams`、该终端的最后一行`own_tip`、不隔离的确认`inspect`、在锁下把流的一组复制到最后一个换行符为止的`copy_stream`（证据包。2026-12-11）。时钟经`ClockSource`接受）|sign・case・identity・sync・backup・rights、app-client（把`own_tip`传给`Clock::raise_floor`）|第1章 8.3、10.2、10.7、第8章 4、第2章 DD-2-10|
|B-023|`RecordSigner`（定义。实现在core-identity）|identity|第1章 8.3|
|B-024|`Schema`（记录的读取入口・写入入口`read_record`・`write_record`、迁移的登记与执行、`RecordCheck`的实现）|记录的全部读取者与写入者、app-client（登记与`migrate_all`）|第1章 8.3、10.9、第9章 4.4、整体实现设计书 4.2・4.3|
|B-025|`Settings`（包括`defaults`的键与默认值。对方的设置以`merge_remote`（同步、同一根的备份）与`adopt_remote`（新终端、替换的备份）取入）|全部读取者|第10章 10、第1章 10.8|
|B-026|`RunMarker`|app-client|第8章 2.1|
|B-027|`SafeArchive`（流式的口`zip_entries`由backup用于读取age流中的ZIP）|work・backup・case・sync・ref・app-client|第1章 10.2|
|B-028|`Retention::sweep`（启动时。残留的临时文件的清理也在其中）、`sweep_assets(unreferenced)`（备份归并时。候选由core-backup从core-work的`assets_gc_candidates`传入）|app-client・backup|第1章 8.4、第8章 6.1|
|B-033|`Jcs`、`Jws`（记录电子签名的形式。授权书的`signatures`・WACZ的签名也是同一形式。证书的辅助`x5c_der`・`spki_der_of`・`cert_signed_by`。按密钥判断个人根证书的`root_fingerprint`・`same_root`。重新生成声明的核验与追溯`transition`（`open`・`follow`・`transition_path`，上限16）。2026-12-10）|identity・case・sign・rights・sync・backup、app-client|第1章 8.3、第2章 2.4・3.6|
|B-034|`Minisign`（更新电子签名的形式。验证在app-client，签名在app-operator）|app-client・app-operator|第9章 4.1・4.3、DD-9-4|
|B-035|`snapshot::take`、`Chain::snapshot_stream`（使备份对齐到一个时点的快照。快照的位置由调用方制作与删除）|backup|第8章 5.2|
|B-029|`WorkIndex`（`open_with(chain, fold)`：作品的行的含义通过折叠方式`WorkFold`接受（core-sign的`WorkSummaryFold`。2026-12-11），以`apply`应用追加的行，以`summaries`取得一览的摘要。`open(chain)`是不取任何东西的默认。调用`flush`・`invalidate`的是app-client）|case・sign、app-client（`lookup_by_text_hash`在列举订正版时使用。现在没有调用方，在app-client・core-case的审计中确认）|第8章 2.1、第5章 2.4|
|B-030|`SessionLock`|work|第1章 10.2|
|B-031|`Space::free_space`、`Space::low`（第8章 6.1的空闲阈值与判定在此。通知由app-client）|backup、app-client|第8章 6.1|
|B-032|`Startup::verify_all_on_startup(paths, chain, index)`（返回`StartupReport { chains: ChainReport, index: Option<IndexReport> }`。索引的核对只在全部验证时）|app-client、backup（备份的确认）|第8章 4|
- `verify_embedded`返回的根证书与声明码视为谁的，由使用方判断（core-identity B-085・B-089）。

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`MergePolicy`|第1章 8.3的对齐规则|固定|第1章 8.3|

## 数据设计（本区块持有形式的记录）
- 存放处与写入者依第8章 2.1的表，`schema`的名称与JSON Schema的存放处依第1章 8.3。正文由其他区块定义的记录在该区块的页面。

|记录|形式|栏|由来|
|---|---|---|---|
|链的行（全部`.jsonl`）|JSON Lines。1行＝`Row`|`prev`、`seq`、`device`、`clock`（core-common的`ClockStamp`。可信时间戳在正文或`timestamped`的行）、正文、`sig`|第1章 8.3、10.7|
|末端的记录`<stream>.sig`|JSON|`seq`、`sha256`、`sig`（`Head`）|第1章 8.3|
|隔离`<stream>/quarantine/`|原行原样|—|第1章 8.3|
|冲突`<stream>/conflict/`|同步时`device`、`seq`相同而内容不同的行原样|—|第1章 8.3“两者都保留并显示差异”|
|`settings.json`（`nrsd.settings/1`）|JSON|第10章 10的表的`区分.项目` → `{value, updated_at, device}`。按终端的项目带`device.`前缀|第10章 10|
|`works/index.json`（`nrsd.work_index/1`）|JSON|`by_work_id{识别编号 → file, line（seq）}`、`by_sha256{哈希 → [识别编号]}`、`by_text_sha256{文字文件的哈希 → [识别编号]}`、`streams{stream → 折叠时点的.jsonl的大小}`、`summaries{stream → [seq与一览的摘要]}`、`summary_fold`（折叠方式的名称与版本）|第8章 2.1|
|`state/running`、`state/seq`、`state/last-verify.json`（`nrsd.last_verify/1`）|标记、整数、JSON（全部验证的日期时间与按stream的已验证行）|`seq`由core-common的`Clock::monotonic_seq`写入（存放处由app-client经`Clock::open(state_dir, ..)`传入。时钟每个App一个）|第8章 2.1|
|`state/last-version`|字符串|完成迁移的最后的应用版本（副本名称中的`<原版本>`）|第9章 4.4|
|`migration-backup/<原版本>/`|1次迁移的原文件的副本（保持自data的相对路径）与完成标记`done`|没有标记的是中途崩溃的迁移（下次启动时还原）|第9章 4.4|
|`<记录的名称>.bad`|无法读取的记录原样（同一文件夹。重名时为`.bad.2`…）|—|整体实现设计书 4.2|
|`state/`的其他文件|JSON・标记|栏见持有者的页面（common・net・sign・app-client）|第8章 2.1|
- 上限的初始值见第1章 8.4与第8章 6.1。
- 作业版本的备份（超过5个的旧版本。第1章 8.4、第4章 11.4）是`sessions/`内的事项，故由core-work的`Sessions`删除。本区块的`sweep`不触碰`sessions/`。
