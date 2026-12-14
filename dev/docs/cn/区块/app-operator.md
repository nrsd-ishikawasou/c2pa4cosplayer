# app-operator（外壳。运营者工具M-01・M-02。不分发给使用者的另一个可执行文件）

## 承担的节
- [第1章 19 运营者工具](../../../../docs/cn/design/01_基本设计书_整体结构.md#19-运营者工具)（M-01 参考信息、M-02 发布的电子签名、原稿的形式、从离线PC带出）
- 只读：第8章 3.4（信息包的形式。所有为core-ref）、3.5（主分支的规则）、第9章 4.3（TUF的元数据）、6.1（发布的步骤）、DD-9-4（密钥的存放处）、第11章 7（`reference/`、`site/`、`tools/`）、7.1。

## 依赖
- 使用的下层区块：core-common（SHA-256的B-003、替换的B-017、类型生成的`specta::gen`）、core-store（记录的写入入口`Schema::write_record` B-024、`Minisign` B-034）、core-net（IANA引导的获取。仅M-01的PC）、[core-ref](core-ref.md)（`Writer::write_bundle`・`diff_bundle`・`iana_bootstrap_diff`・`budget_check`・`mark_errata`、`BundleSigner`的trait、`SignerAdapter`、TUF的验证）、core-guidance（`placeholders`。原稿的插入的确认）。
- 依赖的反转：`BundleSigner`由core-ref定义，本区块实现（`SoftSigner`：密钥文件，`PivSigner`：yubikey的PIV。每次签名输入PIN）。
- 外部：git・gh（带电子签名的提交与拉取请求）、硬件令牌（pcsclite）、USB（M-02不联网）。不使用tauri-cli（更新的电子签名由本区块以相同形式附加）。
- 上层：无。crate有2个：`app-operator`（library与CLI `nrsd-operator`）与`app-operator-tauri`（界面的外壳。标识符`jp.nrsd.c2pa4cosplayer.operator`。workspace之外）。界面M-01・M-02・设置的源在`ui/operator/`（本区块所有）。CLI与外壳都调用`commands`，界面的类型由`gen-operator-bindings`生成（整体实现设计书 5.1）。

## 类图
```mermaid
classDiagram
  class Workspace {
    +open(clone) Workspace  %% 无reference/src则REF-014
    +src() Path  %% reference/src/
    +src_file(rel) Path  %% 仅接受成分全为普通名称的相对路径（..・绝对・. 为REF-013）
    +site() Path  %% site/（公开页面的源。reference/・tuf/・update/）
    +sources() Sources  %% 表为YAML → JSON（补schema），Markdown・原格式原样
  }
  class Editor {
    +edit_table(ws, file, row_id, field, lang, value)  %% 行以id（无则L・url）
    +edit_text(ws, file, body)  %% 保留前言
    +validate(ws, schema) [Issue]  %% schema、3种语言齐全、前言、插入、terms的版本、位置
  }
  class BundleBuilder {
    +build(ws, schema, signer, issued_at, corrections) BuildReport  %% 版本+1。继承前一版本的订正行。Writer::write_bundle → diff_bundle → budget_check
    +mark_errata(ws, signer, issued_at, items: [ErrataItem]) BuildReport  %% 重写同一版本的目录。fixed为该版本。since为0、在该版本以上、未知文件则为REF-017
    +write_dev_bundle(repo_root, out, issued_at) DevBundle  %% 开发·测试用。用固定种子的密钥从原稿生成包与TUF链（root·targets·release·snapshot·timestamp）。CI的测试（L4·L5）的壳的resources（正式版·预览版不使用）
  }
  class IanaBootstrap {
    +fetch(http, app_version) [(name, Json)]
    +diff(ws, fetched) [(name, Diff)]
    +accept(ws, fetched) [path]
  }
  class KeyFile {
    +key_id, signing
    +generate() KeyFile
    +save(path, password, comment, force)  %% minisign私钥的形式（与tauri signer generate相同）。path.pub为公钥。已存在时仅在force时替换（否则STO-011）
    +load(path, password) KeyFile  %% UPD-006
  }
  class SoftSigner {
    +new(key: KeyFile)  %% BundleSigner（Ed25519）
  }
  class PivSigner {
    +open(serial, pin)  %% feature piv。9c、ECC P-256、attest
  }
  class TufRepo {
    +init_root(keys: RoleKeySet, signers, days)
    +rotate_root(keys, signers, days)  %% 以旧密钥与新密钥两者签名
    +sign_targets(keys, signers, days)  %% 仅委托reference・release
    +sign_release(signers, days, dist: [ReleaseTarget])  %% 从前一release保留另一方流程（正式版·预览版）的target（第9章 5.1）
    +sign_online(signers, expiry)  %% snapshot・timestamp（tuf-online）
    +tuf_set() TufSet
  }
  class ReleaseSigner {
    +verify_hashes(dir, sums) [name]  %% UPD-008
    +sign_update(key, artifact, version, unix) sig  %% Minisign::sign（B-034）。注记timestamp/file/version
    +make_app_tar_gz(app_dir, dest) Path
    +make_update_json_pair(schema, version, notes, pub_date, github, mirror, artifacts) (Json, Json)
  }
  class Publisher {
    +export_usb(src, dest) Path  %% release/与manifest-sha256.txt
    +verify_usb(dest) [path]  %% UPD-007
    +clear_usb(dest)
    +commit_and_pr(ws, message, opts) hash  %% git add・commit -S・push・gh pr create
  }
  class commands {
    <<module>>
    +get_config・set_config・keygen
    +validate・source_files・read_table・read_text・edit_table・edit_text・build・errata・iana・commit  %% M-01
    +tuf_init・tuf_rotate・tuf_targets・tuf_release・verify_hashes・sign_update・app_tar・update_json・usb_export・usb_verify・usb_clear  %% M-02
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
  commands ..> Editor
  commands ..> BundleBuilder
  commands ..> TufRepo
  commands ..> ReleaseSigner
  commands ..> Publisher
```

## 桥（本区块所有的操作）
|编号|操作|对方|由来|
|---|---|---|---|
|B-310|`SoftSigner`・`PivSigner`（`BundleSigner`的实现）。M-01调用core-ref的`write_bundle`・`diff_bundle`・`iana_bootstrap_diff`・`budget_check`・`mark_errata`，TUF的root・targets・release・snapshot・timestamp由`TufRepo`签名|core-ref|第8章 3.4、第9章 4.3|
|B-311|`ReleaseSigner`（更新的电子签名为core-store的`Minisign`、`.app.tar.gz`、更新清单）|core-store|第9章 4.3、6.1|

## 算法
- 本区块不持有算法。信息包的形式・TUF的验证为core-ref，哈希为core-common的B-003，密钥文件的KDF原样使用minisign的定义（scrypt。系数为libsodium的pickparams）。

## 数据设计
|记录・输出|形式|栏|由来|
|---|---|---|---|
|`reference/src/`（仓库）|YAML（表。1表1文件，行的键为`id`（无则`L`・`url`），`ja:`・`zh:`・`en:`）、Markdown（长文。1文档1语言1文件。前言有`version`，模板还有`kind`）、原格式（RDAP的引导、ClearURLs、VEX）|第1章 19|第1章 19|
|`site/`（仓库。公开页面的源）|`reference/<版本>/`・`reference/latest.json`・`tuf/N.<角色>.json`・`tuf/timestamp.json`・`update/latest.json`（GitHub用）・`update/mirror/latest.json`（镜像用。复制到镜像的`update/`）・预览版为`update/preview/latest.json`・`update/mirror/preview/latest.json`（第9章 5.1）|core-ref的形式、第9章 4.3|第8章 3.4、第11章 7|
|密钥文件（更新的密钥、TUF的离线密钥、在线密钥）|minisign私钥形式的base64（tauri的形式）。旁边有`.pub`|`Ed`・`Sc`・`B2`、盐、opslimit、memlimit、密钥编号、私钥、校验值（以口令XOR）|第9章 DD-9-4|
|USB的带出|`release/`（`.sig`・更新清单・`N.release.json`）、`manifest-sha256.txt`（`<hex>  release/<相对路径>`）|第1章 19|第1章 19|
|界面`ui/operator/`（M-01・M-02・设置）|Svelte（用`ui/`的工具构建，输出到`ui/operator-dist`，即外壳的`frontendDist`）。类型在生成物`bindings.ts`，文字在`text.ts`|`commands`的命令与类型（失败为`OpError`）|第1章 19|
|运营者PC的设置`operator.json`（`jp.nrsd.c2pa4cosplayer.operator`之下）|JSON|clone的位置、令牌的选择（主・备用）与序列号、更新的密钥・离线密钥・在线密钥文件的位置|第1章 19、第9章 DD-9-4|
