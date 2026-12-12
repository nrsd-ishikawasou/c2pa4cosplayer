## `nrsd:` 词汇（中文）

随附文件 `00_RIGHTS.json`（ODRL 2.2 的 Offer）中使用的本系统扩展词汇（基本设计 第5章 3.6）。前缀 `nrsd:` 为 `https://c2pa4cosplayer.nrsd.jp/ns/odrl/`。

| 词 | 类型 | 含义 |
|---|---|---|
| `nrsd:commercialUse` | 操作（禁止） | 商业使用（广告、商品化、有偿分发或销售） |
| `nrsd:removeProvenance` | 操作（禁止） | 删除核对数据（C2PA 签名、不可见水印、识别编号） |
| `nrsd:aiTraining` | 操作 | 用于 AI 训练 |
| `nrsd:aiInference` | 操作 | 用于 AI 推理 |
| `nrsd:dataMining` | 操作 | 用于数据挖掘 |
| `nrsd:longEdgePixels` | 约束左操作数 | 图片长边的像素数 |
| `nrsd:personalDeviceStorage` | `purpose` 的值 | 保存到购买者本人的设备 |
| `nrsd:personalUse` | `purpose` 的值 | 私人使用 |
| `nrsd:scope` | 政策项 | 许可范围的简写（`P1`、`P2` 与 `A1`、`A2`、`A3` 用 `+` 连接） |
| `nrsd:grantor` | 政策项（Party） | 被授权者输出的主要权利人（昵称与声明码） |
| `nrsd:coRightsHolder` | 政策项（Party） | 共同权利人（昵称与声明码） |

标识符：政策为 `https://c2pa4cosplayer.nrsd.jp/id/policy/<批处理编号>`，权利人为 `…/id/notice/<声明码>`，对象为 `…/id/work/<识别编号>`。政策的对象是该批处理作品的集合（`AssetCollection`；政策标识符加 `#works`），各作品以 `partOf` 属于该集合。它们只是标识符，没有页面。

机器可读形式：本命名空间的 IRI 是 ODRL 2.2 的 profile，`00_RIGHTS.json` 以 `profile` 声明它。各术语的类型（`odrl:Action`、`odrl:LeftOperand` 等）见 [profile.ttl](profile.ttl)（Turtle）。
