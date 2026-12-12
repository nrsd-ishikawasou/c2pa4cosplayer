# core-sign（业务。C2PA签名、可信时间戳与ERS、导出的流程、作品数据）

## 承担的节
- [第2章 4.2 原图](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#42-原图)、[4.6 导出带有他人C2PA签名的图片时](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#46-导出带有他人c2pa签名的图片时)
- 第3章：[1 设计上的决定的一览](../../../../docs/cn/design/03_基本设计书_签名处理.md#1-设计决定的一览)、[2 输入](../../../../docs/cn/design/03_基本设计书_签名处理.md#2-输入)、[3.1 记录的项目](../../../../docs/cn/design/03_基本设计书_签名处理.md#31-记录的项目)、[3.2 不记录的项目](../../../../docs/cn/design/03_基本设计书_签名处理.md#32-不记录的项目)、[3.3 权利标示的语言](../../../../docs/cn/design/03_基本设计书_签名处理.md#33-权利标示的语言)、[3.4 操作的记录](../../../../docs/cn/design/03_基本设计书_签名处理.md#34-操作的记录)、[3.5 可信时间戳的存放处](../../../../docs/cn/design/03_基本设计书_签名处理.md#35-可信时间戳的放置处)、[3.6 文件的权利记载](../../../../docs/cn/design/03_基本设计书_签名处理.md#36-文件的权利记载iptc的照片元数据)、[3.7 按格式的嵌入](../../../../docs/cn/design/03_基本设计书_签名处理.md#37-各格式的嵌入)、[3.8 素材清单的涂黑](../../../../docs/cn/design/03_基本设计书_签名处理.md#38-素材清单的涂黑)、[4 可信时间戳](../../../../docs/cn/design/03_基本设计书_签名处理.md#4-可信时间戳)、[5 隐形水印](../../../../docs/cn/design/03_基本设计书_签名处理.md#5-隐形水印)、[6 比对用哈希](../../../../docs/cn/design/03_基本设计书_签名处理.md#6-比对用哈希)、[7.1 识别编号](../../../../docs/cn/design/03_基本设计书_签名处理.md#71-识别编号)、[7.2 作品数据的项目](../../../../docs/cn/design/03_基本设计书_签名处理.md#72-作品数据的项目o-10作品数据的记录格式的决定)、[8.1 顺序](../../../../docs/cn/design/03_基本设计书_签名处理.md#81-顺序)、[8.2 系统的差异](../../../../docs/cn/design/03_基本设计书_签名处理.md#82-系统的差异)、[8.3 不改变原图](../../../../docs/cn/design/03_基本设计书_签名处理.md#83-不改变原图)、[8.4 删除拍摄信息](../../../../docs/cn/design/03_基本设计书_签名处理.md#84-删除拍摄信息)、[8.5 交付用导出的质量](../../../../docs/cn/design/03_基本设计书_签名处理.md#85-交付用导出的质量)、[9 批处理](../../../../docs/cn/design/03_基本设计书_签名处理.md#9-批量处理)、[10.1 名称与构成](../../../../docs/cn/design/03_基本设计书_签名处理.md#101-名称与构成)、[10.2 使用者的确认](../../../../docs/cn/design/03_基本设计书_签名处理.md#102-使用者的确认)、[11 失败的处理](../../../../docs/cn/design/03_基本设计书_签名处理.md#11-失败的处理)
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：[core-common](core-common.md)、[core-store](core-store.md)（`Chain`、`AtomicFile`、`WorkIndex`、`Space`）、[core-net](core-net.md)（`post_timestamp`、`Scheduler`）、[core-hash](core-hash.md)、[core-image](core-image.md)、[core-identity](core-identity.md)（`current`、`with_signing_key`、`PastRoots`、`Grants::fits`・`is_revoked`、`skeleton`、`expected_notice_code`）、[core-mark](core-mark.md)、[core-render](core-render.md)（`composite`）、[core-rights](core-rights.md)（`EnclosureBuilder::build`、`RightsText::rights_fields`、`EnclosureVerifier::verify`）、[core-work](core-work.md)（`export_plan`、`render_export`、`mark_exported`、`parallelism`）。
- 与外部的边界B-332（TSA。经core-net）。
- 授权书撤销的确认（第2章 5.4“批量导出开始时”）由app-client在开始时以`Grants::is_revoked`进行1次，本区块按照片仅以`Grants::fits`确认（期限・范围。不看撤销。没有拍摄日的照片用导出日）。中途到达的撤销自下次导出起生效。
- `InsertContext`（插入）由本区块加上作品的识别编号后传给core-work。TSA的一览`tsa.json`由调用方从参考信息传入（本区块不依赖core-ref。把`TsaEntry`复制为`TsaCredential`）。权利记载的值（`RightsFields`）也由调用方以core-rights生成1次放入`ExportEnv`。
- 出现在边界的类型（`Changed`・`Published`・`Query`・`Inspection`・`WorkView`及其嵌套）在feature `specta`之下derive `specta::Type`（整体实现设计书 第17稿 5。默认关闭，不进入发布物）。64位的字段映射为core-common的`Num64`，`serde_json::Value`的字段映射为`Unknown`，识别编号・声明码映射为字符串。

## 类图
```mermaid
classDiagram
  class WorkData {
    +WorkId id
    +Stream stream
    +Original original
    +Output output
    +Bytes manifest
    +Rights rights
    +Option~CoRights~ co_rights
    +Signer signer
    +Tsa tsa
    +AppInfo app
    +Rfc3339 created_at
    +ClockStamp clock
    +Option~WorkId~ duplicate_of
    +[Ingredient] ingredients
  }
  class Original {
    +Hash sha256
    +Format format
    +Size px
    +Option~PdqHash~ pdq
    +Path path
    +[OriginalVersion] versions  %% 重新显影、显影前的RAW
    +Option~Rfc3339~ date_time_original
  }
  class Output {
    +Hash sha256
    +Format format
    +Size px
    +PdqHash pdq
    +IsccCode iscc
    +String file_name
    +String original_name
    +Option~NameFix~ name_fix
    +[Path] locations
  }
  class Tsa {
    +TsaState state  %% Attached | Pending
    +[TsResponse] responses  %% 各项为tsa_id・gen_time・response_b64・root_sha256（验证所用根证书的SHA-256。第3章 4。旧行没有）
  }
  class Rights {
    +ScopeId scope_id
    +u32 scope_version
    +Option~[(String, Hash)]~ enclosure_hashes  %% 仅交付用
    +u32 ref_version
    +[(String, Hash)] text_file_hashes  %% 所用的文字文件（第5章 4）
  }
  class NrsdRights {
    +WorkId work_id
    +IsccCode iscc
    +Hash original_sha256
    +Size original_px
    +ScopeId scope_id
    +u32 scope_version
    +Option~Hash~ enclosure_sha256
    +Option~String~ co_rights_holder  %% 仅当有共同权利书面时署名
    +Option~Hash~ co_rights_document_sha256  %% 共同权利书面文件的SHA-256（第2章 5.1）
    +Option~String~ grantor
    +Option~GrantSummary~ grant  %% 授权书的要旨（第2章 5.1）。授权书作为素材（inputTo）附上
    +u32 ref_version
    +[(String, Hash)] text_file_hashes
    +Option~String~ shoot  %% 拍摄名称（不放入原文件名）
  }
  class ExistingSignature {
    <<enumeration>>
    None
    OwnRoot  %% ①现在或过去的个人根证书 → 作为素材导入
    ToolOnly  %% ②相机・显影软件（无身份记录）→ parentOf、涂黑
    KnownParty  %% ③有授权书・共同权利书面的对方 → 署名
    Stranger  %% ④无关的他人的身份 → 不处理
    Tampered  %% ⑤篡改的编号 → 不处理
  }
  class Exporter {
    +export_one(env: ExportEnv, queue: ExportQueue, session: Session, item: ExportItem, planned: PlannedName, scope: PermittedScope, enclosure: Option~Enclosure~) Result~Exported, ExportFailure~  %% Exported为作品数据与处理列表的通知（第3章 2・8.4）。授权书不符则SIG-008（第2章 5.4）。8.1的第1〜14段。失败带有段与事象。session只读（完成的记录由调用方以core-work的mark_exported写入）。可按照片并行调用（ExportEnv・ExportQueue为Sync）
    +cleanup_after_crash(queue: ExportQueue) [Path]
  }
  class ExportEnv {
    +Paths paths
    +Chain chain
    +WorkIndex work_index
    +IdentityStore identity
    +Keystore keystore
    +Watermark watermark
    +ColorEngine color
    +Fonts fonts
    +KeepFields keep
    +Option~Http~ http
    +[TsaCredential] tsa_set  %% 调用方复制tsa.json的行（id・url・roots・order・auth・retired）
    +Timestamps timestamps  %% 持有时钟的时间戳入口
    +Uuid batch_id  %% 批处理的ID（每次导出一个。作品链的名称。第1章 8.3）
    +Option~RightsFields~ rights_fields  %% 调用方以core-rights生成1次
    +[Hash] known_roots  %% 授权书・共同权利文书的发行者的个人根证书
  }
  class ExportQueue {
    +[QueueItem] items  %% session、preset、batch_id
    +[Path] temps  %% 临时名称（创建前写入）
    +new(paths, schema) ExportQueue  %% 通过记录的写入口（B-024）
    +push(session, preset, batch_id)
    +pop_next() Option~QueueItem~
    +add_temp(path)
    +remove_temp(path)
  }
  class Inspector {
    +inspect(path, identity: Option~IdentityStore~, watermark: Option~Watermark~, known_roots: [Hash], own_handle: Option~String~) Inspection  %% 验证的编号、签名者、期望的声明码、是否自身的根证书、素材、水印、PDQ
    +status_word_key(code) String
    +verify_readback(temp_path, expected: WorkData, watermark: Watermark) Result  %% SIG-006（参数中带未通过的确认的名称）
  }
  class Inspection {
    +ExistingSignature existing  %% 第3章 2的表的①〜⑤（outsideValidity不停止，只标记）
    +[StatusCode] validation_codes
    +Map status_words  %% 编号→文字的键（第3章 10.2）
    +Option~String~ own_grant  %% 依据本机授权书的输出则为其编号
    +bool own_grant_revoked  %% 该授权书已撤销（第13章 H-23）
    +Option~SignerInfo~ signer
    +Option~NoticeCode~ expected_notice_code
    +Option~Period~ own_root
    +[IngredientInfo] ingredients
    +Option~WorkId~ watermark_id
    +Option~PdqHash~ pdq
    +Option~u8~ pdq_quality  %% PDQ的画质分（线索用于第3章 6的低于50的规则）
    +bool similar_handle  %% UTS #39 skeleton的一致
  }
  class Timestamps {
    +new(paths, clock: Clock, schema) Timestamps  %% ers.json・chain-heads.json通过记录的写入口（B-024）
    +timestamp(http, message, tsa_set: [TsaCredential]) [TsResponse]  %% 按order取前3个并行。通过验证的应答。没有则TSA-001。全部应答交给时钟（第1章 10.7）
    +attach_pending_timestamps(http, targets: [PendingTarget], tsa_set, on_attached) AttachReport
    +timestamp_chain_head(http, tsa_set) ChainHeads  %% 写chain-heads.json，把根的可信时间戳作为ERS的新链
    +ers_update(http, tsa_set, today) u32  %% 对超过期限前1年的链添加更新的ATS
    +ers_for(leaf: Hash) Option~Der~  %% 包含该叶的链的EvidenceRecord
    +verify_record(record: Der, leaf, roots_pem) [TsInfo]
  }
  class TsaStrategy {
    <<trait>>
    +pick(tsa_set) [TsaCredential]  %% 不选retired的行（验证的roots中保留。第3章 4）
  }
  class Rfc3161 {
    <<module>>
    +request(message, nonce) Der  %% SHA-256、certReq为真
    +verify(response: Der, message, nonce: Option, roots_pem) TsInfo  %% der・x509-cert・spki。SignedData的形式也自制
    +verify_token(token: ContentInfo, message, nonce, roots_pem) TsInfo
  }
  class Ers {
    <<module>>
    +archive_timestamp(leaves, leaf, token: Der) ArchiveTimeStamp  %% RFC 4998（带部分树）
    +renewal(prev: ArchiveTimeStamp, token: Der) ArchiveTimeStamp
    +record(chains) EvidenceRecord
    +verify_chain(chain, leaf, roots_pem) [TsInfo]
  }
  class ManifestBuilder {
    +build(input: ManifestInput) Builder  %% 3.1的断言、3.4的操作（allActionsIncluded真）、3.8的涂黑、claim_generator、title为可移植的名称。cawg.identity来自NrsdSigner的dynamic_assertions（摄影者cawg.creator、Coser jp.nrsd.subject、经授权者cawg.publisher）
    +sign_with_timestamp(builder, signer: NrsdSigner, format, bytes) (output, manifest)  %% 向c2pa的Signer的send_timestamp_request传入Rfc3161（3.5的sigTst2）
    +redaction_uris(original) [String]
  }
  class Works {
    +works(query: Query) [WorkView]  %% 识别编号・原图的SHA-256・拍摄名称・期间
    +work(id) WorkData
    +summaries(query: Query) [WorkSummary]  %% 一览的摘要（来自索引的副本。拍摄名称为订正之后）
    +match_keys() [MatchKey]  %% 比对的候选值（来自摘要。core-case的比对）
    +errata_keys() [ErrataKey]  %% 订正版的判定值（来自摘要。app-client的订正版列举）
    +is_output_location(dir) bool  %% 是否为已记录的输出位置（包括订正的行追加的位置）
    +correct(id, changed: [Changed], app_version)  %% kind: correction的行
    +record_timestamps(id, responses: [TsResponse])  %% kind: timestamp的行
    +pending() [(id, output_sha256)]
    +record_published(id, published: Published)
    +link_original(id, path) Result
    +pending_timestamps_count() u32
    +verify_originals(own, now) [OriginalIssue]  %% 只限本终端记录的原图（第2章 4.2。决定50）
    +original_issues(own) [OriginalIssue]  %% 来自终端的记录（G-12的标记）
    +own_original_files(own) [OriginalFile]  %% 来自摘要（备份）
    +link_original(id, path)  %% SHA-256一致则作为原图的新版本记录
    +paired_raw(photo) Option~Path~  %% 同一基名的RAW（第2章 4.2）
    +missing_originals(own) [OriginalFile]  %% 终端记录中有问题的原图（决定51）
    +find_originals(dir, wanted, cancel) [Path]  %% 按大小筛选，按SHA-256匹配（决定51）
  }
  class OriginalIssue {
    +WorkId work_id
    +IssueKind kind  %% Missing | Changed（SHA-256不同）| Unreadable
    +Path recorded_path
  }
  class Naming {
    +plan_names(out_root, session, items, date, sanitizer: NameSanitizer) [PlannedName]  %% 10.1、3个OS的检查、连号、临时名称。文件夹的冲突为_2、_3。嵌套的文件夹由调用方以out_root区分（第3章 9）
    +write_index(folder, rows) Path  %% 00_INDEX.txt（3种语言的标题。连号・识别编号・原名称・拍摄名称）
  }
  class NameSanitizer {
    <<trait>>
    +fix(path) (Path, Option~NameFix~)
  }
  class SizeFitter {
    <<trait>>
    +fit(image, format, settings, max_bytes, quality_floor, tiff) Fitted  %% 超过5MB则品质每次降2，下限80。下限仍超过则标记INP-018
  }
  Exporter --> WorkData
  Exporter ..> ManifestBuilder
  Exporter ..> Timestamps
  Exporter ..> Naming
  Exporter ..> Inspector
  Exporter ..> SizeFitter
  Exporter --> ExportQueue
  Timestamps ..> Rfc3161
  Timestamps ..> Ers
  Timestamps ..> TsaStrategy
  Naming ..> NameSanitizer
  Works --> WorkData
  WorkData --> Original
  WorkData --> Output
  WorkData --> Tsa
  WorkData --> Rights
  ManifestBuilder --> NrsdRights
  Inspection --> ExistingSignature
  Inspector --> Inspection
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-160|`Inspector::inspect`|app-client・case|第3章 10.2、第2章 4.6|
|B-161|`Exporter::export_one`（`session`只读。可按照片并行调用）|app-client|第3章 8.1、7.2|
|B-162|`Timestamps::timestamp`（`tsa_set`由调用方从参考信息传入）|case|第3章 4、第1章 10.7|
|B-163|`Timestamps::attach_pending_timestamps(targets, tsa_set)`（作品数据的保留与案件状况追记的保留。对象由调用方从`Works`・core-case的`Cases`收集后传入）|app-client|第3章 4、第6章 3.2|
|B-164|`Timestamps::timestamp_chain_head`、`ers_update`|app-client|第3章 4|
|B-165|`Timestamps::ers_for`|case|第3章 4|
|B-166|`Inspector::status_word_key`|app-client|第3章 10.2|
|B-167|`Works`（检索・详情・订正・原帖子・原图的关联・保留的数量、一览的摘要`summaries`。索引的折叠方式`WorkSummaryFold`。2026-12-11。询问全部作品的途径的值`match_keys`・`errata_keys`・`is_output_location`，以及询问作品的接口`WorkSource`（比对的值与单件查找。core-case接受）。2026-12-11）|app-client・backup・case|第3章 7.2、第2章 4.2|
|B-168|`Exporter::cleanup_after_crash`|app-client|第3章 9|
|B-169|`Works::verify_originals`、`link_original`、`missing_originals`、`find_originals`|app-client・case・backup|第2章 4.2|

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`TsaStrategy`|按`tsa.json`的顺序向3个并行，最先的1个放入`sigTst2`，其余放入作品数据|`tsa.json`的顺序|第3章 4|
|`NameSanitizer`|3个OS的上限・保留字・NFC/NFD的冲突|固定|第3章 10.1|
|`SizeFitter`|品质每次降2（下限80）|初始值的常量|第4章 14.1|

## 数据设计（本区块持有形式的记录与输出）
|记录|形式|栏|由来|
|---|---|---|---|
|`works/<年>/<批处理编号>.jsonl`＋`.sig`（`nrsd.work/1`。链）。之后追加的行在每个终端的追记链（第3章 7.2）|JSON Lines|第3章 7.2的表（`WorkData`。行以`kind`区分：`work`・`correction`・`published`・`timestamp`（保留的事后附加）・`original_version`）|第3章 7.2|
|`state/export-queue.json`（`nrsd.export_queue/1`）|JSON|`items[]`（`session`、`preset`、`batch_id`（恢复时用同一批处理的ID））、`temps[]`（临时名称的绝对路径）|第3章 9|
|`state/ers.json`（`nrsd.ers/1`）|JSON|`chains[].ats[]`（`der_b64`、`leaves_hex`、`tsa_id`、`gen_time`、`tsa_not_after`）、`next_renewal`|第3章 4|
|`chain-heads.json`（`nrsd.chain_heads/1`）|JSON|`at`、`heads[]`（`stream`、`seq`、`last_bytes_sha256`）。叶为`last_bytes_sha256`的SHA-256|第3章 4、第8章 2.1|
|输出：交付用的文件夹|`<日期>_<拍摄名称>_delivery/`：图片（`<拍摄名称>-<连号>-<识别编号>.<扩展名>`）、随附文件（core-rights）、`00_INDEX.txt`|第3章 10.1|第3章 10.1|
|输出：社交平台用的文件夹|`<日期>_<拍摄名称>_sns/<预设>/<原名称>_<识别编号>.<扩展名>`|第3章 10.1|第3章 10.1|
|清单（输出之中）|JUMBF（c2pa）|第3章 3.1的断言、3.4的操作、`sigTst2`的可信时间戳|第3章 3|
- 留在`app`栏的算法记录：水印的variant与模型的版本（core-mark的`model_info`）、颜色转换的组件与版本、PDQ的阈值（第3章 7.2）。
