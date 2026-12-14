# core-ref（业务。参考信息包与更新清单的获取・TUF的验证）

## 承担的节
- [第8章 3.4 参考信息包](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#34-参考信息包)（文件的一览、验证的5段、5个获取源、随附的信息包、订正的标记）
- [第9章 4.2 旧版本的使用者（更新的强制）](../../../../docs/cn/design/09_基本设计书_分发与更新.md#42-旧版本的使用者强制更新)、[4.3 更新清单（静态JSON）的形式](../../../../docs/cn/design/09_基本设计书_分发与更新.md#43-更新说明静态json的形式)（TUF的角色・期限・存放处）
- [第12章 3.1 使用NRSD的服务所必需的](../../../../docs/cn/design/12_基本设计书_与法务的接点.md#31-使用nrsd的服务所必须的内容)（同意的记录）
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：[core-common](core-common.md)、[core-store](core-store.md)（`Schema`、`AtomicFile`、`Paths`）、[core-net](core-net.md)（`Http::fetch`、`Sources`、`Scheduler`）。
- 依赖的反转：`BundleSource`由本区块定义、core-sync实现（来自其他终端・对方的信息包）。`BundleSigner`由本区块定义、app-operator实现（硬件令牌的签名）。
- 与外部的边界B-330（来自公开页面・镜像的HTTPS GET。经core-net）。

## 类图
```mermaid
classDiagram
  class RefBundle {
    +u32 version
    +Rfc3339 issued_at
    +[FileEntry] files
    +[Correction] corrections
    +[PlatformRule] platforms  %% 行的类型为core-common（B-007）
    +Templates templates
    +Laws laws
    +Texts texts
    +[Notice] notices
    +Terms terms
    +TrackingRules clearurls
    +RdapBootstrap rdap
    +[TsaEntry] tsa  %% id・url・roots・order・auth・retired（退役的行不删除，以标记保留。第3章 4、第8章 3.4）
    +[Relay] relays
    +Holidays holidays
    +Deadlines deadlines
    +MinimumVersion minimum_version
    +Vex vex
  }
  class FileEntry {
    +String path
    +u64 size_raw
    +u64 size_zstd
    +u64 budget
  }
  class Correction {
    +String file
    +u32 since
    +u32 fixed  %% 订正的版本。行继承到后续版本的目录中（第8章 3.4）
    +Text3 reason
  }
  class Fetcher {
    +new(http, sources, store, consent, schema, verifier: BundleVerifier, trusted_root: Bytes, app_version: SemVer) Fetcher
    +add_source(source: BundleSource)  %% 由core-sync添加
    +refresh() Outcome  %% 从5个来源取最新。只取有差异的文件
    +import_bundle(bytes) Outcome
    +export_bundle() Bytes
    +verify_update_manifest(bytes, platform) Verified
    +verify_update_manifest_with_set(bytes, platform) (Verified, TufSet)  %% 也返回验证所用的组（随身套件的dist/tuf/）
  }
  class Outcome {
    <<enumeration>>
    Updated(version) UpToDate Stale(last_checked) Rejected(Event) NotConsented
  }
  class Verified {
    +Url url
    +String signature
    +SemVer version
    +Hex sha256
    +u64 length
    +Option~SemVer~ minimum_version
    +Text3 notes
  }
  class BundleVerifier {
    <<trait>>
    +verify(trusted_root: Bytes, set: TufSet, enforce_timestamp: bool) Result~Loaded, Event~  %% Loaded为已验证的仓库（target、委托、release的最低版本、Verdict、委托release已过期与是否为检查期限的读取方式的标记。更新说明的验证只在来自网络时拒绝过期）
    +wanted(trusted_root: Bytes, set: TufSet) [String]  %% 尚未取得的元数据的名称
  }
  class TufSet {
    +Map~String, Bytes~ files  %% 名称（N.root.json、timestamp.json、snapshot.json、targets.json、reference.json、release.json）→ 内容
  }
  class Verdict {
    +bool timestamp_expired  %% 已过期则作为获取失败处理
    +u32 bundle_version
    +Rfc3339 reference_expiry  %% 120天。过期只是标记
    +bool reference_expired
  }
  class Store {
    +open(data_dir, bundled: Option~Path~, schema) Store
    +current() RefBundle
    +pinned(version) RefBundle
    +corrections() [Correction]  %% 当前包的全部行（对应由core-rights的errata_applies进行）
    +minimum_version() SemVer
    +bundled_version() u32  %% P-8随附的信息包
    +reference_expiry() Option~Rfc3339~
    +reference_overdue() bool  %% 期限过后已满30天（也显示在G-17的顶端。第8章 3.4 表的第5行）
    +stale_check() Option~Rfc3339~  %% 经同步・文件送达时的标记（显示在G-23。从网络取得后消失）
    +install(bundle, stale_check)  %% 只读期间为STO-013。逐个文件写入并落盘，最后写latest.json
  }
  class Consent {
    +consent(state: ConsentState)
    +consent_state() ConsentState
    +terms_current() Terms
    +terms_changed_since(version) Option~Change~
    +is_consented() bool
  }
  class ConsentState {
    +Option~String~ version
    +Option~Rfc3339~ at
    +bool declined
    +Option~String~ language
  }
  class BundleSource {
    <<trait>>
    +latest() Option~(u32, Bytes)~
  }
  class BundleSigner {
    <<trait>>
    +public_key() SignerKey  %% Ed25519的原始密钥，或ECDSA P-256的PEM
    +sign(bytes) Bytes
    +attestation_pem() Option~String~
  }
  class Writer {
    +write_bundle(out_dir, files, budgets, version, issued_at, expiry_days, corrections, signer: BundleSigner, role_version) BundleOut  %% app-operator使用
    +diff_bundle(old: RefBundle, new: RefBundle) Diff  %% 与前一版本的差异（M-01）
    +iana_bootstrap_diff(fetched, current) Diff
    +budget_check(bundle) [Warning]  %% 各文件的预算与合计16MB的80%
    +mark_errata(index, items: [Correction]) Index  %% 订正的标记（第5章 2.4）。仅替换同一文件且同一fixed的行，其他保留
  }
  Fetcher ..> BundleVerifier
  Fetcher ..> BundleSource
  Fetcher --> Outcome
  Fetcher --> Verified
  Fetcher ..> TufSet
  BundleVerifier --> Verdict
  Store --> RefBundle
  RefBundle --> FileEntry
  RefBundle --> Correction
  Writer ..> BundleSigner
  Writer --> RefBundle
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-220|`Fetcher::refresh`|app-client|第8章 3.4|
|B-221|`Store::current`（各表）|rights・guidance・work・app-client（向case・identity由app-client传递）|第8章 3.4、第7章、第5章、第12章|
|B-222|`Fetcher::verify_update_manifest`|app-client|第9章 4.3|
|B-223|`Consent`（只有`refresh`遵从同意。更新清单的验证不依赖同意）|app-client|第12章 3.1、4.3|
|B-224|`Store::minimum_version`|app-client|第9章 4.2|
|B-225|`Store::pinned`|work|第5章 4|
|B-226|`Fetcher::import_bundle`・`export_bundle`（文件・同步・随身套件。首次启动以此导入随附的信息包）|app-client・sync|第8章 3.4|
|B-227|`Store::corrections`|app-client・rights|第8章 3.4|
|B-228|`BundleSource`（定义。实现在core-sync）|sync|第8章 3.4|
|B-229|`RefBundle`的形式与`Writer::write_bundle`|app-operator|第8章 3.4|
|B-310的一部分|`BundleSigner`（定义。实现在app-operator）|app-operator|第8章 3.4|
- 发布网站的判定由core-common的`Platforms::detect`（B-007）进行，本区块只把`platforms.json`读为core-common的`[PlatformRule]`。使用方（core-identity B-081、core-case B-181）传入表（同一判定不放在2处）。

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`BundleVerifier`|tough（TUF 1.0的顺序：root → timestamp → snapshot → targets → 委托）。root从随附的初版沿版本的连锁更新|固定|第8章 3.4、第9章 4.3|

## 数据设计（本区块持有形式的记录）
|记录|形式|栏|由来|
|---|---|---|---|
|`reference/<版本>/index.json`（`nrsd.reference/1`）|JSON|`schema`、`version`、`issued_at`、`files[]`（`FileEntry`）、`corrections[]`（`Correction`）|第8章 3.4|
|`reference/<版本>/`的各文件（`nrsd.ref.<名称>/1`）|JSON（以zstd获取。保留`<path>.zst`的原件，解压后的文件放在旁边）・Markdown|`platforms`（1行：`id`、`name`（3种语言）、`hosts[]`、`paths[]`、`profile_limit`、`c2pa_survives`、`windows{copyright, copyright_jp, portrait}`（`url`、`method`、`jp_art22`、`notes`）、`sources`、`checked_at`。第7章 2.1）、`laws`（第7章 4）、`deadlines`・`holidays`（第7章 6.3）、`tsa`（`id`、`name`、`url`、`roots`（PEM）、`kind`（`free`・`paid`）、`auth`（`none`・`basic`）、`order`。第3章 4）、`relays`（`url`、`region`、`operator`）、`notices`（编号、日期、种类、3种语言的题与正文、期限）、`terms`（版本、生效日）、`minimum_version`（`app`、`reason`、`date`）、`clearurls`、`rdap-bootstrap/`、`vex`（CSAF 2.0）、`templates/<种类>.<语言>.md`（第7章 3.3）、`texts/`（第5章 3.7）|第8章 3.4、第7章 2.1・3.3・4・6.3、第9章 4.2、第11章 5.3|
|`reference/latest.json`（本地的为`nrsd.ref_latest/1`。公开的不带`schema`）|JSON|`version`、`index_sha256`（不作为信任的依据）、`stale_check`（经同步・文件送达的日期时间。UTC 的 RFC 3339。没有则为空）、`reference_expiry`|第8章 3.4|
|`reference/tuf-seen.json`（`nrsd.tuf_seen/1`。只由从网络验证的组写入。不进入备份）|JSON|`timestamp_version`・`snapshot_version`（回退的确认。从网络取得的组的版本较小时为REF-003）、`release_minimum`（委托`release`的最低版本）、`checked_at`|第9章 4.2・4.3|
|`tuf/`（获取的TUF元数据的副本：`root.json`的版本连锁（信任起点也以`N.root.json`的名称存放）、`timestamp`・`snapshot`・`targets`・`reference`・`release`）|JSON|TUF规范1.0的形式|第9章 4.3|
|`consent.json`（`nrsd.consent/1`）|JSON|`ConsentState`的4栏（含`language`）|第12章 3.1|
|随附的信息包（P-8）|`reference/`的初版与`root.json`的初版|同上|第8章 3.4|
- `Store::minimum_version`读取参考信息的`minimum-version.json`与更新清单的TUF（委托`release`的targets的custom）两者，返回较大者（第9章 4.2。未同意、不获取参考信息的使用者也能收到）。
- `Writer::write_bundle`生成各文件（zstd）、`index.json`、`latest.json`、委托`reference`的`targets.json`（以`BundleSigner`签名）。`snapshot.json`・`timestamp.json`由CI的`tuf-online`重新签名（第11章 DD-11-13。P-10）。
- 最后确认的日期时间（`fetch-state.json`的`last_ref_check`・`last_update_check`）以core-net的`Sources::mark_checked`写入。
- 更新清单（官方为`update/latest.json`，预览版为`update/preview/latest.json`。`nrsd.update_manifest/1`）的栏依第9章 4.3的表。版本流程的区分与放置处只在`update::is_preview`・`manifest_path`一处（第9章 5.1。应用获取的路径、运营者工具写入的路径、委托`release`的签名都使用）。本区块只验证并返回`Verified`，分发物的获取为app-client，替换为Tauri的更新组件（第9章 4.3）。
- 标记：`Verdict.timestamp_expired`为获取失败（使用手头的），超过`reference_expiry`为“参考信息已旧”的通知（第8章 3.4的表的5），经同步・文件送达的信息包带`stale_check`（送达的日期时间）标记（第8章 3.4）。
