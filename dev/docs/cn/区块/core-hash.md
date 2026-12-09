# core-hash（业务）

## 承担的节
- [第3章 6 比对用哈希](../../../../docs/cn/design/03_基本设计书_签名处理.md#6-比对用哈希)（PDQ、ISCC、距离的参考、8个方向、画质的分数）
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：[core-common](core-common.md)。

## 类图
```mermaid
classDiagram
  class Pdq {
    +hash(pixels: &Pixels) Result~PdqHash, Event~  %% 原方向。边不足5像素为IMG-001
    +hash_all_orientations(pixels) Result~[PdqHash; 8], Event~  %% 原版的dihedral的8种
    +distance(a, b) u32  %% 汉明距离
  }
  class PdqHash {
    +[u8; 32] bits
    +u8 quality  %% 0〜100
    +to_hex() String  %% 16进制64字符（与原版相同的顺序。作品数据的栏）
    +from_hex(hex, quality) Option~PdqHash~
  }
  class Iscc {
    +compute(pixels, bytes) Result~IsccCode, Event~  %% iscc-lib的错误为IMG-002（由本区块作为异常检测记录）
    +content_match(a, b) bool  %% Content-Code的完全一致
  }
  class IsccCode {
    +String content
    +String data
    +String instance
    +String composite  %% 三者组成的ISCC-CODE
  }
  Pdq --> PdqHash
  Iscc --> IsccCode
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-050|（空号。SHA-256及其16进制为core-common的B-003。2026-12-09）|—|—|
|B-051|`Pdq`|sign・case|第3章 6、第6章 4|
|B-052|`Iscc`|sign・case|第3章 6|
- 阈值（距离15・31、画质50）不由本区块持有。判定为core-case的`MatchPolicy`。
- `Pixels`为core-common的`Pixels8`（B-014）。由core-image的`Image`生成，由调用方传入（core-hash不依赖core-image）。

## 算法（trait之后）
- 无（没有整体实现设计书 9.1 所说的选择）：PDQ（pdq-rs。同捆原版的C++。pdqhash因画质值不一致而弃用。第11章 DD-11-4）与ISCC（iscc-lib。规范化由本区块持有，与iscc-sdk相同的PIL灰度与bicubic）不切换而是两者都计算，阈值与判定为core-case的`MatchPolicy`。

## 数据设计
- 本区块不写入记录。值的形式：PDQ为256位（16进制64个字符）与画质的分数，ISCC为ISO 24138的3个字符串。记录处为作品数据（第3章 7.2。core-sign的页面）与案件记录（第6章 2.4。core-case的页面）。
