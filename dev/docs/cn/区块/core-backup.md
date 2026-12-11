# core-backup（业务。备份的创建・恢复・存放处・自动备份・紧急套件）

## 承担的节
- [第2章 7.3 多台终端](../../../../docs/cn/design/02_基本设计书_签名信息与比对.md#73-多个终端)
- 第8章：[5.1 格式](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#51-格式)、[5.2 创建方法](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#52-制作方法)、[5.3 恢复方法（导入）](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#53-恢复方法导入)、[5.5 备份的存放处与自动备份](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#55-备份的存放处与自动备份)、[5.6 备份放置方法的指引](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#56-备份存放方式的指引)、[8 失败的处理](../../../../docs/cn/design/08_基本设计书_仓库与数据管理.md#8-失败的处理)
- 只读：第8章 2.1“配置”的“包含在备份中”列（放入什么）、5.4的对齐方法（整合由core-work的`Merge`与core-store的`Chain`进行）。

## 依赖
- 下层：[core-common](core-common.md)（`Qr`・`AppUrl::Recovery`、`Clock`（名称的当地时间`local_offset`）、错误编号、SHA-256的B-003（流式的`Sha256Stream`）、文字`text`）、[core-store](core-store.md)（`Chain`（对齐・验证・只报告的`inspect`）、快照的口B-035、ZIP的流式口`zip_entries`（B-027）、记录的读口・写口B-024、`Space`、`Settings`（`merge_remote`・`adopt_remote`）、`Retention::sweep_assets`）、[core-identity](core-identity.md)（`current`、`export_keys`／`import_keys`、`reload`）、[core-render](core-render.md)（紧急套件的PDF/A-2u＋PDF/UA-1）、[core-work](core-work.md)（`Merge::merge_remote`（模板・作业的整合）、`Templates::assets_gc_candidates`・`Sessions::referenced_assets`、追加记录的名称`history::LOG_FILE`）、[core-sign](core-sign.md)（`Works`：原图差分的估算）。
- 上层：[app-client](app-client.md)（G-05、G-06、G-07主页的“最后的备份”与备份停止的通知、G-20设置、启动时的`run_due`、关闭时的`run_all`、导入前的OS本人确认`os_user_verify`、交接窗口）。`Device`的存放处由app-client以[core-sync](core-sync.md)的`backup_folder`连接（本区块不依赖core-sync）。
- 外部：OS的可移除介质的检测与Cloud同步文件夹的默认位置（第8章 5.5。直接调用OS的API的是本区块）。

## 类图
```mermaid
classDiagram
  class BackupOutcome {
    <<enumeration>>
    Written(BackupFile)
    UpToDate  %% 没有变化（不写入）
    Skipped  %% 制作的锁被其他制作持有，后台的制作跳过本次
  }
  class Job {
    +Option~ProgressSink~ progress  %% 以MB计的进度。内层ZIP的每1项
    +Option~Cancel~ cancel  %% 每1项检查。导入只在触及当前记录之前接受（BAK-015）
    +bool wait_for_lock  %% 是否等待制作的锁state/backup-create/lock（后台的制作不等待）
  }
  class BackupFile {
    +Path path  %% backup-<YYYYMMDD-HHMMSS>-<seq>.nrsdbak（日期时间为终端的当地时间）
    +Manifest manifest
    +[WorkId] originals_skipped  %% 与作品数据的值不同的原图（不放入）
  }
  class Manifest {
    +String schema  %% nrsd.backup/1。内层ZIP的最后一项
    +Rfc3339 created_at
    +Version app_version
    +Map~String,u32~ record_versions
    +NoticeCode notice_code
    +DeviceId device
    +BackupKind kind  %% Full | Diff
    +Uuid chain_id
    +u32 seq
    +Option~Hash~ parent_sha256
    +bool include_originals
    +[FileEntry] files  %% path, size, sha256
  }
  class RecoveryKey {
    +AgePublicKey public  %% 公钥与以口令包裹的私钥为不依赖终端的设置。私钥在各终端OS的密钥保管与紧急套件
    +generate() (RecoveryKey, AgeSecretKey)
    +setup(env) (RecoveryKey, AgeSecretKey)
    +ready(env) (RecoveryKey, AgeSecretKey)  %% 密钥保管的私钥与设置的公钥不符则BAK-013
    +unlock(env, passphrase)  %% 打开设置中的包裹放入密钥保管
    +recreate(env, passphrase) AgeSecretKey  %% 重新制作。下一次在各存放处为完整备份
    +adopt(env, secret, recovery_blob) bool  %% 继承恢复时打开的密钥
    +set_passphrase(env, passphrase)
  }
  class Writer {
    +with_job(job) Writer
    +create(dest, kind) BackupOutcome  %% 5.2的顺序1〜5。从快照（B-035）直接写入age的流，不留明文。没有变化则不写入
    +cleanup_after_crash(env) [Path]  %% 按中断的阶段恢复或完成创建与导入
  }
  class Reader {
    +with_job(job) Reader
    +open(path, secret: Passphrase | RecoveryKey) Opened  %% 只读目录。scrypt 2^22的上限，新版本为BAK-005
    +plan_chain(picked, secret) (ChainPlan, AgeSecretKey)  %% 同一位置同一链到所选文件为止。最初的缺失
    +restore(picked, secret, chosen: Option~MergePolicy~, stop_at_gap) RestoreReport  %% 5.3的顺序1〜7。展开并对照，验证链后应用，密钥最后
    +open_as_successor(picked, recovery_key) RestoreReport  %% 在交接窗口中。不放入密钥
  }
  class MergePolicy {
    <<enumeration>>
    Fresh
    SameRoot
    ReplaceAfterBackup
    Cancel
  }
  class Destinations {
    +detect() [Dest]  %% Removable（UDisks2，不可达则sysfs。GetDriveType / DiskArbitration未实现：BAK-012）| CloudFolder（Dropbox的info.json、环境变量OneDrive、Google Drive的名称、iCloud的位置）（首次）、Device（链接后）
    +add(kind, path) (Dest, Option~AgeSecretKey~)
    +remove(id)
    +verified() [DestVerified]  %% 只有存放处与最后一次验证通过的时间（不读取备份文件夹。主页的上端）
    +list() [DestStatus]  %% reachable, last_verified, backups, prunable（同一根的完整备份有3个以上时最旧的）
  }
  class Scheduler {
    +with_job(job) Scheduler  %% 后台的标记（使用者的备份处理开始则停止）
    +schedule(on)  %% 自动备份不能关闭（第10章 10）
    +run_due(now) [(DestId, BackupOutcome)]  %% 每小时
    +run_all() [(DestId, BackupOutcome)]  %% 关闭时（不看间隔）
    +status(now) BackupHealth  %% 备份7天未成为最新、没有存放处时附理由为stale
    +verify_monthly(now) [VerifyReport]  %% 实际恢复到临时位置（空余2倍。不写入密钥）
    +consolidate() [BackupFile]  %% 每月1次。制作完整备份，删除最后的完整备份之前自己的差分。从core-work收集素材清理的候选交给core-store的Retention::sweep_assets（第1章 8.4）
  }
  class PassphrasePolicy {
    <<trait>>
    +check(p, has_kit) Strength  %% too_short, common, zxcvbn, crack_time
  }
  class EmergencyKit {
    +emergency_kit(recovery_secret, dests, fonts, app_version) Pdf  %% PDF/A-2u + PDF/UA-1、QR recovery、3种语言
  }
  Writer --> BackupFile
  Writer ..> Job
  Reader ..> Job
  Scheduler ..> Job
  BackupFile --> Manifest
  Writer ..> RecoveryKey
  Writer ..> PassphrasePolicy
  Reader ..> MergePolicy
  Scheduler ..> Writer
  Scheduler ..> Destinations
  EmergencyKit ..> RecoveryKey
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-240|`Writer::create`（`BackupOutcome`。以`with_job`给出进度・取消・制作锁的等待方式。第1章 10.5）、`Scheduler::schedule`、`run_due`、`run_all`（关闭时）、`status`（备份停止的通知）、启动时的`Writer::cleanup_after_crash`与设置名称的迁移`migrate_settings`|app-client|第8章 5.2、5.5、8|
|B-241|`Reader::plan_chain`、`restore`（`stop_at_gap`。以`with_job`给出进度与取消）|app-client|第8章 5.3、第1章 10.5|
|B-242|`Reader::open_as_successor`（只在交接窗口中）|app-client|第8章 5.3、第1章 13|
|B-243|`EmergencyKit::emergency_kit`|app-client|第8章 5.1|
|B-244|`Destinations`（`detect`・`add`・`remove`・`list`（`prunable`）・`verified`（主页）。最初的`add`时`RecoveryKey::setup`）|app-client|第8章 5.5、5.1、5.6|
|B-245|`PassphrasePolicy::check`|app-client|第8章 5.2|
|B-246|`Scheduler::verify_monthly`、`consolidate`|app-client|第8章 5.5、5.6|
|B-247|`RecoveryKey`（`ready`・`unlock`・`recreate`・`secret`（紧急套件的打印）・`set_passphrase`。`adopt`在`restore`之中）|app-client|第8章 5.1|

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`PassphrasePolicy`|zxcvbn的方式、随附的一览（10万条）、长度（15字。打印了紧急套件的人为8字）|初始值的常量|第8章 5.2|
|备份的加密|age（scrypt 2^18、向恢复密钥的X25519的加密，以及用口令包裹秘密密钥的附件）|固定|第8章 5.1|
|差分的选法|与存放处`state.json`的`known`（链中已放入之物）比较大小与更新时间，只读取不同之物。`settings.json`以除去备份账簿（`device.backup.*`）的哈希比较。原图在`known`中已有名称的不重新读取。Cloud的存放处不含原图|`Dest.kind`|第8章 5.2、5.5|

## 数据设计
|记录・输出|形式|栏|由来|
|---|---|---|---|
|`backup-<日期时间>-<seq>.nrsdbak`（日期时间为终端的当地时间）|ZIP（不压缩）：`README.txt`、`recovery.age`（以口令包裹的恢复密钥的私钥）、`payload.age`（对恢复密钥的age。内为流式写入的ZIP：`keys/`（`root.pkcs8`・`signing.pkcs8`・`tsa/<编号>`）、`data/`（原图为`data/originals/<SHA-256>.<扩展名>`）、最后一项为`manifest.json`）|`Manifest`的栏|第8章 5.1、5.6|
|紧急套件|PDF/A-2u＋PDF/UA-1、1页、3种语言|第8章 5.1的紧急套件的内容|第8章 5.1|
|设置（core-store的`Settings`。不依赖终端的`backup.*`）|—|恢复密钥的公钥`recovery_public_key`、以口令包裹的私钥`recovery_wrapped`、是否包含原图`include_originals`、是否打印了紧急套件`has_kit`|第8章 5.1、5.5、第10章 10|
|设置（按终端的`device.backup.*`。备份的账簿，从差分的判定中除去）|—|存放处的一览`destinations`、备份成为最新的日期时间`last_backup_at`、最后的失败`last_error`、按存放处的最后确认`last_verified`、整合的日期时间`last_consolidated_at`。旧名称在启动时由`migrate_settings`迁移|第8章 5.5、第10章 10|
|OS密钥保管的项目`backup-recovery-key`|—|恢复密钥的私钥（按终端。service来自密钥保管的构成。交接窗口为另一个service）|第8章 5.1、第2章 7.5|
|`state/backup-progress.json`（`nrsd.backup_progress/1`）|JSON|创建中：临时名称、快照的位置。导入中：临时位置、阶段（`staged`・`moved_aside`・`applied`・`keys_imported`）、应用方式、移开的位置`state/replaced-<作业>`（中断后按阶段恢复或完成）|第8章 5.3、8、第1章 7.8|
|`state/backup/<存放处的id>/state.json`（`nrsd.backup_dest_state/1`）|JSON|开始链时的恢复密钥公钥`chain_public`（与设置的公钥不同则下一次为完整备份）、最后的目录及其SHA-256、本终端写入的备份一览（整合时删除）、链中已放入之物`known`（名称 → 大小・更新时间・SHA-256。用于判定差分，写入完整备份时重建）、打开过的目录要点`seen`（名称与大小。用于`prunable`）|第8章 5.5、5.6|
|`state/backup-create/lock`|OS的文件锁（core-store的B-030）|使制作保持为1个（内容为空。应用停止则OS解除）|第1章 10.5|
|`state/backup-snap/<作业>/`、`state/restore-stage/`|文件夹|备份时点的快照（core-store的B-035）、导入的展开位置。完成后删除|第8章 5.2、5.3|
