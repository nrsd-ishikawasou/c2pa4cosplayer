# core-mark（业务。隐形水印、ONNX运行时的共享）

## 承担的节
- [第3章 5 隐形水印](../../../../docs/cn/design/03_基本设计书_签名处理.md#5-隐形水印)（方式、8个方向的读出、推理的上限、随附的核对、16位、处理时间）
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)、[DD-11-14](../../../../docs/cn/design/11_基本设计书_开发基础.md#1-设计决定的一览)

## 依赖
- 下层：[core-common](core-common.md)（`WorkId`、`Fault`、`Pixels8`）、[core-image](core-image.md)（`Image`、`ColorEngine::to_8bit`：16位残差的处理）。
- ONNX运行时的加载与共享由本区块持有，core-work的自动布局（u2netp）也使用`Onnx::session`（只加载使用的模型。第3章 5）。

## 类图
```mermaid
classDiagram
  class Watermark {
    <<trait>>
    +embed(pixels: Pixels8, id: WorkId) Result~(Pixels8, SoftBindingValue), Event~
    +extract(pixels: Pixels8, all_orientations: bool) Result~Option~WorkId~, Event~  %% 以长边不超过1024的副本解码
    +model_info() ModelInfo
  }
  class TrustMark {
    +Variant variant  %% Q / P / C
    +String model_version
  }
  class ModelInfo {
    +Variant variant
    +String model_version
    +Hash encoder_sha256
    +Hash decoder_sha256
  }
  class SoftBindingValue {
    +Bytes bits  %% c2pa.soft-binding的值
  }
  class Embedder {
    +embed_image(wm: Watermark, image: Image, id: WorkId) Result~(Image, SoftBindingValue), Event~  %% 16位为残差×257
    +extract_image(wm: Watermark, image: Image, all_orientations: bool) Result~Option~WorkId~, Event~
  }
  class Onnx {
    +watermark() Arc~TrustMark~  %% 编码器与解码器（crate一并加载）。若持有u2netp则先释放
    +session(model: ModelName) Session  %% u2netp。加载的共享、内存的上限、5分钟后释放
    +verify_runtime() Result~(), Fault~  %% 核对随附的3个模型与运行时的SHA-256（watermark・session开始时也核对）
    +release_if_idle(idle: Duration) bool
    +usage() Usage
  }
  class Session {
    +run_f32(inputs: [(name, shape, [f32])]) [(name, shape, [f32])]  %% 同时推理至多2张（与水印共享）。intra-op为u2netp取min(4, 核心数)，TrustMark由crate固定为8
  }
  class ModelName {
    <<enumeration>>
    TrustMark U2netp
  }
  TrustMark ..|> Watermark
  Embedder ..> Watermark
  Embedder ..> Onnx
  Onnx --> Session
  Onnx ..> ModelName
  Watermark --> ModelInfo
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-100|`Embedder::embed_image`、`Watermark::model_info`|sign|第3章 5|
|B-101|`Embedder::extract_image`（比对为8个方向，回读仅原方向）|sign・case|第3章 5、第6章 4|
|B-102|`Onnx::session`|work・app-client（启动时的延迟加载）|第3章 5|
|B-103|`Onnx::verify_runtime`|app-client（启动时通过`watermark()`）|第3章 5、DD-11-14|
|B-104|`cpu::supported`（x86-64-v2的7项特性。同捆的运行时在CI中确认的水平）|app-client（启动时、窗口之前的CPU确认）|第11章 3.1|
- 水印的variant与模型的版本记录在输出的作品数据・案件记录的`app`中（core-sign・core-case从`model_info()`复制）。
- `Onnx::session(model)`不同时持有水印与自动布局的模型（加载使用的一方，释放另一方。第4章 14.4）。ONNX运行时动态加载（ort的`load-dynamic`）。`verify_runtime`不一致则为`Fault`（异常检测），不输出没有水印的内容（第3章 5）。`watermark()`・`session()`返回的`Arc`只在1次处理（1次批量导出、1次比对、1次配置）期间持有（一直持有会使5分钟的释放与模型的互斥失效。第4章 14.4）。

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`Watermark`|TrustMark Q（默认）・P・C|以实测决定，按版本固定（记录在输出中）|第3章 DD-3-2、5|

## 数据设计
- 本区块不写入记录。随附的素材（P-8）：`assets/models/encoder_Q.onnx`・`decoder_Q.onnx`（第11章 4.3）、ONNX运行时的共享库（`assets/runtime/<target triple>/`。不入Git，由`tools/fetch_onnxruntime.sh`从官方发布的归档中取出放置。macOS的分发物中放入`Contents/Frameworks/`。第9章 3.1）。期望的SHA-256在构建时从`REUSE.toml`的素材注记（第11章 6。`nrsd-`键）嵌入。
- 值的形式：`SoftBindingValue`为嵌入的位串（TrustMark BCH_5的数据部分的61位）。向清单的记录为core-sign（第3章 3.1）。
