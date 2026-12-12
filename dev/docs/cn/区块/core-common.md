# core-common（基础）

## 承担的节
- [第1章 8.2 标识符的体系](../../../../docs/cn/design/01_基本设计书_整体结构.md#82-标识符的体系)、[8.6 多语言的文件名与字符](../../../../docs/cn/design/01_基本设计书_整体结构.md#86-多语言的文件名与文字)、[10.2 保存](../../../../docs/cn/design/01_基本设计书_整体结构.md#102-保存)的1〜4（替换的步骤。10.2的其余部分为core-store）、[10.3 错误](../../../../docs/cn/design/01_基本设计书_整体结构.md#103-错误)、[10.4 操作的记录（日志）](../../../../docs/cn/design/01_基本设计书_整体结构.md#104-操作日志)、[10.5 并行处理](../../../../docs/cn/design/01_基本设计书_整体结构.md#105-并行处理)、[10.7 时刻](../../../../docs/cn/design/01_基本设计书_整体结构.md#107-时间)、[10.10 URL与QR的形式](../../../../docs/cn/design/01_基本设计书_整体结构.md#1010-url与qr码的形式)
- [第2章 2.4 声明码的生成方法](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#24-声明码的生成方法)
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：无。上层：全部区块依赖本区块。不依赖tauri。

## 类图
```mermaid
classDiagram
  class WorkId {
    +u64 bits61
    +from_bits(u64) WorkId
    +parse(text) Result~WorkId, Event~  %% 形式与校验的错误为正常系（INP）
    +display() String  %% 5-5-3的13个字符。CRC-4在低位
    +to_bits() u64
  }
  class NoticeCode {
    +from_spki_der(bytes) NoticeCode  %% 第2章 2.4
    +parse(text) Result~NoticeCode, Event~
    +display() String  %% NRSD-XXXXX-XXXXX-XXXXX-XXXXX
  }
  class DeviceId {
    +from_pubkey(Ed25519) DeviceId  %% SHA-256的前40位，Base32 8个字符
    +display() String  %% 读取方使用与WorkId相同形式的parse（INP-004）
  }
  class Base32 {
    <<module>>
    +encode(bits) String
    +decode(text) Result~bits, Event~  %% I・L→1、O→0、小写→大写
  }
  class Crc4 {
    <<module>>
    +check61(bits61) u4  %% 第1章 8.2的CRC-4（不反转）。与reveng的CRC-4/G-704不同
  }
  class Category {
    <<enumeration>>
    IMG SIG TSA NET STO REF UPD CAS BAK INP SYN AUT
  }
  class Event {
    +Category category
    +u16 number  %% 正常系的事件（台账的“正常系”行）
    +Vec~Arg~ args  %% 文字的插入值。文句由界面套用
    +key() String  %% err.NNN.what / .safe / .next
  }
  class Fault {
    +Category category
    +u16 number  %% 异常检测（台账的“异常检测”行。未登记为NNN-000与检测的位置）
    +String detail  %% 只写入日志
    +raise() Fault  %% 写入日志，并CrashReport::request（向子进程请求minidump）。倒向保护原图与记录的一侧由调用方负责
  }
  class ClockStamp {
    +Rfc3339 wall
    +Option~Duration~ skew
    +u64 mono
    +bool estimated
    +bool jumped  %% “时钟已改变”的标记
    +estimated_at() Option~Rfc3339~  %% 墙上时钟加上学得的偏差（第1章 10.7的推定时刻。界面上的标记在ui）
  }
  class Clock {
    +open(state_dir, check: RecordCheck, mono: MonotonicSource) Clock  %% 每个App一个（Arc）。由app-client打开，把同一个交给身份、链、时间戳与启动。不持有进程全局
    +report() InitReport  %% 遇到未知的新版本的clock.json时通知，app-client提示更新（第1章 8.3）。尚未迁移的旧版本也通知
    +migrate_clock_1_to_2(json) Result~Json, Event~  %% 迁移函数（纯函数。用于第9章 4.4的登记）
    +now_utc() Rfc3339
    +now() Rfc3339  %% 墙上时钟＋测试的推进。全部crate的now()读取它（第17稿 2.5）
    +advance_for_test(by)  %% 仅在feature test-support之下。推进24小时的判定与期限的通知
    +now_estimated() Estimated  %% 按偏差校正。带标记
    +stamp() Result~ClockStamp, Event~  %% 放入记录的行的值（core-store的Row、第6章 2.4的clock）。不能保留编号时为Event，调用方不写该行
    +record_round(round: Round)  %% 1次时间戳请求的全部应答。由core-sign传入。最近10次存入state/clock.json
    +raise_floor(seq, last_wall)  %% 每次启动时，在向链写行之前，由app-client传入链的最大值（state/不含在备份中）
    +monotonic_seq() Result~u64, Event~  %% 不能保留到state/seq时为Event。调用方不写该行
    +detect_jump() Option~Jump~  %% 与含休眠的单调时钟比较的回拨・跳跃
    -check_wall() Option~WallAnomaly~  %% 在stamp之中。早于构建日期，或早于上次记录（经raise_floor收到的链的最新）
  }
  class Round {
    +Rfc3339 requested_at
    +Rfc3339 received_at
    +[TsaTime] responses  %% tsa、gen_time、accuracy（没有时为1秒。RFC 3628）
  }
  class SkewEstimator {
    <<trait>>
    +estimate(round: Round) Option~Duration~  %% 舍去离群值后剩余的genTime的中位数 − 请求的时刻
  }
  class RecordCheck {
    <<trait>>
    +validate(schema_id, json) Result~(), Event~  %% 第1章 8.3。由core-store的Schema实现
    +latest(name) Option~u32~  %% 已知的最新版本。不改写新版本的记录
    +writable() bool  %% 为假则是迁移失败后的只读。时钟不写clock.json与seq
  }
  class LowerRecords {
    <<module>>
    +read_lower(path, name, current, check) LowerRead  %% core-store之下的记录的读取入口（时钟、core-net的获取状态）
    +write_lower(path, schema_id, json, check) Result  %% 同样的写入入口
  }
  class Hashing {
    <<module>>
    +sha256(bytes) Hash  %% module hash
    +sha256_file(path) Result~Hash~  %% 流式读取（不把大的证据载入内存）
    +Sha256Stream  %% new・update・finish。边读边写边计算（备份的项目）
    +hex(bytes) String  %% 小写的十六进制
  }
  class Atomic {
    <<module>>
    +replace_file(path, bytes) Result  %% 第1章 10.2的1〜4。Windows也附加直写的指定
    +rename_noreplace(from, to) Result  %% 已存在则AlreadyExists（core-store的rename_final也用它）
    +set_aside(path) Result~Path~  %% 第1章 8.3的.bad（重名时为.bad.2…）
    +take_set_aside_under(root) [Path]  %% 按存放处取出移开的路径（通知由app-client发出）
    +temp_path(path) Path  %% 第1章 10.2的1的临时名称（带写入者的编号）
  }
  class UrlKind {
    <<enumeration>>
    Account  %% 去除查询与片段
    Repost  %% 保留输入原样，按ClearURLs的规则取规范形式
    Venue  %% 窗口的URL
  }
  class UrlNormalizer {
    <<trait>>
    +normalize(input, kind: UrlKind, rules: TrackingRules) Result~NormalizedUrl, Event~  %% 不展开短链接
  }
  class NormalizedUrl {
    +String canonical
    +String as_entered
    +String host_punycode
    +String host_unicode
    +String path
    +bool mixed_script  %% UTS #39。显示时附注意
  }
  class PlatformRule {
    +PlatformId id
    +[HostPattern] hosts
    +[PathPattern] paths  %% 帖子・个人资料的路径的型（第7章 2.1的行）
  }
  class Platforms {
    <<module>>
    +detect(url: NormalizedUrl, table: [PlatformRule]) Option~(PlatformId, Option~PathKind~)~  %% 仅主机匹配时路径为None。不匹配则为一般网站。表由调用方传入
  }
  class AppUrl {
    <<enumeration>>
    Import(path)  %% 仅OS的URL方案。不放入QR
    Contact(code, root_hash, dev_pub)
    Link(dev_pub, nonce16)
    Recovery(age_key)
    +parse(text) Result~AppUrl, Event~  %% 确认方案・种类・值的形式
    +to_url() String  %% c2pa4cosplayer://<种类>?<名称>=<值>
  }
  class Qr {
    <<module>>
    +encode(AppUrl) Result~QrCode, Event~  %% ISO/IEC 18004、纠错M、字节模式。Import为INP-009
    +decode(pixels: Pixels8) Result~AppUrl, Event~  %% 图片的读取与上限（10.6）由调用方经core-image进行
  }
  class QrCode {
    +u32 width
    +[bool] modules  %% 本区块没有图像组件，因此以矩阵返回。PNG由调用方生成
    +to_svg() String
  }
  class Pixels8 {
    +u32 width
    +u32 height
    +Bytes rgb  %% RGB 8位、行序。像素面的共通类型（core-hash・core-mark接收。由core-image的Image生成）
  }
  class Progress {
    +u32 done
    +u32 total
    +Option~Seconds~ eta
  }
  class Cancel {
    +is_requested() bool
    +request()
  }
  class CrashReport {
    +init(handler: ChildProcess)  %% app-client启动--crash-handler的子进程并传入
    +request(extra: CrashExtra) Path  %% 异常检测时向子进程请求
    +on_crash(extra)  %% OS的异常。由子进程写入
    +pending() [Report]
    +discard(id)
    +keep(id)
    +set_last_operation(kind)  %% 上一操作的种类
  }
  class CrashExtra {
    +String app_version
    +String os
    +Option~String~ error_number  %% 未登记为NNN-000与检测的位置
    +String last_operation_kind
  }
  class Secret~T~ {
    +expose() &T  %% zeroize。不出现在Debug・日志
  }
  class Logging {
    <<module>>
    +init_logging(dir)  %% tracing的JSON Lines、英文、info。NRSD_LOG=debug。10MB切换，合计50MB
    +recent_errors(n) [String]  %% 从新到旧 n 件（意见的文面用 RECENT_ERRORS 的10件。第1章 10.4）。记录的开始每个进程1次，第2次调用不做任何事
    +path_for_log(path) String  %% 仅文件名
    +url_for_log(url) String  %% 去掉查询部分
    +find_in_logs(dir, needles) [Hit]  %% T-14的确认（测试设计书 T-L1-17）
  }
  class Wire {
    <<module>>
    +U64  %% 命令参数的64位
    +Num64  %% 返回值的64位（feature specta）
    +Unknown  %% serde_json的Value的栏（feature specta）
    +gen  %% 类型生成的绘制部分（feature bindgen。两个外壳的生成工具使用）
  }
  class Text {
    <<module>>
    +text(key, args, lang) String  %% 文字文件的core.<区块>.<名称>（第10章 5）。formatjs_icu_messageformat
  }
  class Ids {
    <<module>>
    +case_id() String
    +sanitize_filename(name) String
  }
  WorkId ..> Base32
  WorkId ..> Crc4
  NoticeCode ..> Base32
  DeviceId ..> Base32
  Clock ..> SkewEstimator
  Clock --> ClockStamp
  Qr ..> AppUrl
  Platforms ..> PlatformRule
  UrlNormalizer ..> UrlKind
  Event ..> Category
  Fault ..> Category
  Fault ..> CrashReport
  Clock ..> RecordCheck
  Clock ..> Atomic
  SkewEstimator ..> Round
  Qr --> QrCode
```

## 桥（本区块所有的操作。编号为边界的流水号）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-001|`Event`・`Fault`・`Category`|全部|第1章 10.3|
|B-002|`Logging`、`Secret<T>`|全部|第1章 10.4|
|B-003|`Hash`（SHA-256的32字节）与`hash::sha256`・`sha256_file`・流式的`Sha256Stream`・`hex`（2026-12-09。第11章 7.1。各crate自制的十六进制函数在各自的审计中归并于此）、`Rfc3339`（`time::OffsetDateTime`）|全部|第1章 8.3、10.7、第11章 7.1|
|B-004|`WorkId`、`DeviceId`（形式与显示。值由core-identity在B-023生成）、`Base32`|sign・work・case・mark・rights・store・identity・sync・app-client|第1章 8.2、第2章 2.4|
|B-005|`NoticeCode`|identity・sign・sync・rights・store・app-client|第2章 2.4|
|B-006|`Clock`、`ClockStamp`（记录的行的`clock`。由core-store写入）、`record_round`（core-sign按每次时间戳请求传入）、`raise_floor`（app-client在启动时）、`clock::now()`（全部）、`clock::local_date`・`local_today`（日历日。终端的当地时间。app-client用于期限与提醒。2026-12-10）、当地时间的时差`clock::local_offset`（core-backup的备份名称）|全部|第1章 10.7、8.3|
|B-007|`UrlNormalizer`（`UrlKind`与规则由使用方传入）、`Platforms::detect`、`PlatformRule`（`platforms.json`的行的形式。core-ref读取并转为此类型）|identity・case・ref・app-client|第1章 10.10、第7章 2.1|
|B-008|`Ids::case_id`（`C`＋UUID v7）。UUID v7本身由各crate直接使用uuid crate的`Uuid::now_v7`（RFC 9562）（`new_id_v7`没有调用方，已删除。2026-12-09）|case・guidance・app-client|第1章 8.2、8.3|
|B-009|`Lang`（语言）、`fill`（插入规则`{name}`・`{{ }}`，去掉没有值的行）、`Text::init`・`Text::text`（核心写入文件的定型文字，以`core.<区块>.<名称>`的键从文字文件取得。第10章 5）|Lang与fill：rights・case・backup・sign・guidance・work・render・sync・app-client。text：sign（`00_INDEX.txt`的标题）・case（报告书与验证的步骤书）・backup（紧急套件）・rights（订正版的随附文件的标题）。init：app-client（截至2026-12-09，text与init没有调用方。在各区块的审计中处理）|第1章 10.3、第10章 5|
|B-010|`CrashReport`|app-client・app-tauri|第1章 10.3、第10章 9|
|B-011|`Ids::sanitize_filename`|work・sync（core-sign的`OsNameSanitizer`另外持有同样的规则，控制字符的范围也不同。在core-sign的审计中归到本桥）|第1章 8.6|
|B-012|`Progress`、`Cancel`|app-client・backup・case（第1章 10.5规定全部区块共通。导出・自动布局的分界与取消由谁持有，在core-sign・core-work的审计中确认）|第1章 10.5|
|B-013|`Qr`、`AppUrl`（QR的内容与OS的URL方案的4种）|backup・sync・app-client|第1章 10.10|
|B-014|`Pixels8`（像素面的共通类型。core-hash・core-mark不依赖core-image而接收此类型）|hash・mark・image・render・work|第3章 5、6|
|B-017|`Atomic::replace_file`・`temp_path`（替换的步骤本身）、`rename_noreplace`（不覆盖的替换）、`set_aside`（移开无法读取的记录。2026-12-09）|全部写入者（core-store的B-021也叠加在其上）|第1章 10.2的1〜4|
|B-018|`RecordCheck`（定义。形式・最新版本・是否可写。由core-store的`Schema`实现，app-client传给`Clock::open`）。core-store之下的记录的读取入口・写入入口`read_lower`・`write_lower`（2026-12-09）|store（实现）、net（使用）|第1章 8.3、第9章 4.4、整体实现设计书 4.2|
|B-019|边界类型的映射：`num::U64`、feature `specta`的`Num64`・`Unknown`、`Event`・`Category`・`Arg`・`ClockStamp`・ids的`specta::Type`（`Fault`不出现在边界。线上为整体实现设计书 5.3的形式，`detail`・`location`只写入日志与崩溃时的报告）。feature `bindgen`的`specta::gen`（从命令的函数写出TypeScript的写法。2026-12-10）|app-client・app-tauri（U64）、持有derive的全部core、app-operator（`gen`）|整体实现设计书 5.1・5.5|
- `Ids::sanitize_filename`规范化为NFC后，把OS中不能使用的字符换为`_`（第1章 8.6）。输出名称的规则（第3章 10.1）由core-sign的`NameSanitizer`叠加在其上。
- `CrashReport`的子进程（`--crash-handler`）由app-client在启动之初建立并传给`init`（第1章 10.3）。
- 本区块不知道存放处（第1章 9.1）（core-store在其上层）。`Logging::init_logging(dir)`、`CrashReport::init`、`Clock::open(state_dir, check, mono)`（`state/clock.json`・`state/seq`）的存放处由app-client从core-store的`Paths`传入。
- 崩溃时的报告的10件・30日的删除（第1章 8.4）为core-store的`Retention::sweep`。
- 第1章 10.10的`import`的值的位置（Downloads或监视的文件夹之下）的确认由app-client进行（知道存放处的一方）。`AppUrl::parse`只看形式。

## 算法（trait之后。选择在`algo.rs`的1处）
|trait|实现|切换|由来|
|---|---|---|---|
|`SkewEstimator`|对1次请求的各应答的区间（genTime ± accuracy，与请求・收到的时刻。RFC 3161 2.4.2；没有accuracy时为RFC 3628的1秒）应用RFC 5905 11.2.1的选择舍去离群值，从剩余的genTime的中位数减去请求的时刻。没有过半交集的一次没有偏差|固定|第1章 10.7|
|`MonotonicSource`|墙上时钟与含休眠的单调时钟（Linux为CLOCK_BOOTTIME、macOS为CLOCK_MONOTONIC、Windows为QueryInterruptTime。`Instant`不规定是否计入休眠，因此不使用）之差，自上次确认起变化超过STEPT（125 ms）＋PHI（15 ppm）×经过时间时为跳跃（RFC 5905的常数）|按OS。测试中注入|第1章 10.7|
|`UrlNormalizer`|WHATWG URL、UTS #46、ClearURLs的规则|规则为参考信息|第1章 10.10|

## 数据设计（本区块写入的记录）
|记录|存放处|形式|栏的定义|
|---|---|---|---|
|操作的记录（日志）|记录位置的`logs/`（10MB切换，合计50MB。90日的删除为core-store的`Retention::sweep`）|JSON Lines（tracing）|[第1章 10.4](../../../../docs/cn/design/01_基本设计书_整体结构.md#104-操作日志)|
|崩溃时的报告|`crashes/<UUID v7>/`：`minidump.dmp`、`extra.json`（`CrashExtra`的4栏）|与Breakpad相同的形式|[第1章 10.3](../../../../docs/cn/design/01_基本设计书_整体结构.md#103-错误)|
|时钟偏差的样本|`state/clock.json`（`nrsd.clock/2`）：`rounds[]`（`requested_at`、`received_at`、`responses[]`（`tsa`、`gen_time`、`accuracy_ms`）、`skew_ms`。最近10次）。读取时与写入前以`RecordCheck`确认，若为比已知更新的版本则不改写。`nrsd.clock/1`以`migrate_clock_1_to_2`迁移（版本1的样本没有接收时刻，无法构成区间，因此不移入回合。2026-12-09）。不符合形式的版本2以`set_aside`移开到`.bad`，从空开始学习（第1章 8.3）|JSON|[第1章 10.7](../../../../docs/cn/design/01_基本设计书_整体结构.md#107-时间)、[第8章 2.1](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#21-配置)|
|单调的编号|`state/seq`|1个十进制数（不是JSON。第8章 2.1的`state/`行）。每次发出编号时经B-017替换，不能保留时不发出编号|[第1章 8.3](../../../../docs/cn/design/01_基本设计书_整体结构.md#83-格式与版本)、[10.7](../../../../docs/cn/design/01_基本设计书_整体结构.md#107-时间)|
|错误的台账（类型的生成源）|`dev/errors.yaml`（P-13）。`Category`与编号在构建时由此生成|YAML|第1章 10.3（与上一行同节）|
- 记录中的值的形式：识别编号为13个字符的显示形式，声明码为28个字符，终端编号为8个字符，时刻为RFC 3339 UTC（推定的时刻带`estimated: true`标记）。
