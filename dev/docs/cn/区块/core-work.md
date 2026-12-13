# core-work（业务。模板、作业、履历、自动布局、导出的预设）

## 承担的节
- [第3章 8.3 不改变原图](../../../../docs/cn/design/03_基本设计书_签名处理.md#83-不改变原图)
- 第4章：[1 设计上的决定的一览](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#1-设计决定的一览)、[2 可见签名的范围](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#2-可见签名的范围)、[3.1 内容与插入](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#31-内容与插入字段)、[4.1〜4.4 结构・图层・组・上限](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#41-结构)、[5 图片的图层](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#5-图像图层)、[6.2 备用字体的序列](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#62-备用字体的序列)、[7.1 位置与大小](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#71-位置与大小)、[7.2 自动布局](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#72-自动布局)、[7.3 放不下时](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#73-放不下时)、[7.4 平铺](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#74-平铺)、[8.1〜8.3 模板的管理・版本・交接](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#81-管理)、[8.4 默认的模板](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#84-默认的模板)、[9.1 选择、移动](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#91-选择移动)、[9.4 预览](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#94-预览)、[10.1〜10.6 履历](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#101-历史的单位)、[11.1〜11.9 作业](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#111-作业的单位)、[12.1〜12.4 批量套用](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#121-流程)、[13.1 图片编辑界面的两种状态](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#131-图片编辑界面的两种状态)、[14.1 导出的预设](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#141-导出的预设)、[14.2 处理](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#142-处理)、[14.4〜14.6 并行・存放处・继续](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#144-大的图像与并行的处理)、[15.1 模板](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#151-模板schema-nrsdtemplate2)、[15.2 作业](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#152-作业schema-nrsdsession1)、[16 失败的处理](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#16-失败的处理)、[17 实测与确认的一览](../../../../docs/cn/design/04_基本设计书_图片编辑与批量套用.md#17-实测与确认的一览)
- 职责与外部的组件：[第11章 7.1](../../../../docs/cn/design/11_基本设计书_开发基础.md#71-rust组件的划分)

## 依赖
- 下层：[core-common](core-common.md)（SHA-256的B-003）、[core-store](core-store.md)（`AtomicFile`、`SessionLock`、`SafeArchive`、`Space`、`Schema`、`Settings`）、[core-image](core-image.md)（`probe`・`decode`・`Thumbs`・`validate_image`・`DisplayIcc`・`ColorEngine`）、[core-render](core-render.md)（`Fonts`・`Layouter`・`Renderer`・`ContrastRule`）、[core-mark](core-mark.md)（`Onnx::session`：u2netp的推理）、[core-rights](core-rights.md)（`license_short`、`PermittedScope`）、[core-ref](core-ref.md)（`pinned`）。
- 不依赖core-identity：插入的值`InsertContext`由调用方（app-client・core-sign）收集后传入。
- 与备份・其他终端的对齐由本区块的`merge_remote`持有规则，core-backup・core-sync调用。

## 类图
```mermaid
classDiagram
  class Template {
    +Uuid id
    +String name
    +u32 version
    +Rfc3339 created_at
    +Rfc3339 updated_at
    +bool delivery_too
    +[Block] blocks
    +[AssetRef] assets
  }
  class Block {
    +Uuid id
    +String name
    +Anchor anchor
    +(f32, f32) inset
    +f32 rotation
    +bool auto_place
    +Placement placement
    +Option~Tile~ tile
    +[Layer] layers
  }
  class Layer {
    +Uuid id
    +String name
    +LayerKind kind
    +bool visible
    +bool locked
    +f32 opacity
    +(f32, f32) offset
    +f32 rotation
    +Option~TextLayer~ text
    +Option~ImageLayer~ image
  }
  class TextLayer {
    +String content  %% 含{插入}。花括号本身为{{ }}。至多500字
    +TextStyle style
    +DateFormat date_format  %% iso | ja | en
    +Option~Url~ account_url  %% {account}所用的声明所在账号（模板以URL持有。对方没有同一URL则不绘制该行）
  }
  class ExportPreset {
    +PresetId id  %% X | Instagram | Weibo | Xiaohongshu | Pixiv | Patreon | Delivery | Custom
    +Option~u32~ long_edge  %% X・微博・pixiv 2048、Patreon 1920
    +Option~u32~ width  %% Instagram・小红书 1080
    +Format format  %% JPEG。交付用为原格式，自定义为JPEG・PNG
    +Option~u64~ max_bytes  %% X 5MB、微博20MB、pixiv 32MB
    +Option~(f32, f32)~ aspect_range  %% Instagram 1.91:1〜3:4（超出则在导出前通知）
    +u8 quality_floor  %% 80（SizeFitter的下限）
  }
  class Limits {
    <<module>>
    +MAX_BLOCKS 4
    +MAX_LAYERS 20
    +MAX_TEXT_CHARS 500  %% 第4章 4.4。apply_edit拒绝超过的操作
  }
  class ImageLayer {
    +Hash asset
    +f32 width
    +Recolor recolor
  }
  class Templates {
    +list() [Template]
    +create(lang) Template
    +duplicate(id) Template
    +rename(id, name)
    +delete(id)
    +reorder(ids)
    +bundled_templates() [Template]
    +load(id) Template
    +save(template)  %% 版本加1并删除草稿（第4章 8.2）
    +export_tpl(id, out_dir, include_fonts) Path  %% 仅在同步自己的设备时放入自带的字体（第4章 6.4）
    +import_tpl(path) ImportTplResult
    +draft_autosave(template)
    +draft(id) Option~Template~
    +drafts() [Template]  %% 未确定的草稿（第4章 11.5）
    +add_asset(path) Hash  %% 把图片图层的素材复制到assets/（第4章 5）
    +set_sample_photo(id, kind, path)
    +save_from_session(session) Template
    +save_as(template, name) Template  %% 另存为。草稿与历史移到新的模板
    +add_font(path) FontAsset  %% 把导入的字体放入 assets
    +font_assets() [Path]
    +assets_gc_candidates(session_refs: [Hash]) [Hash]  %% 任何模板・作业都不引用的素材（第1章 8.4）。作业的引用来自Sessions::referenced_assets
  }
  class Session {
    +Uuid id
    +String name
    +Stage stage
    +TemplateCopy template
    +[Photo] photos
    +[ExportPreset] export_presets
    +bool id_in_filename
    +Option~PermittedScope~ rights
    +Option~WorkParty~ coholder
    +Option~Uuid~ grant
    +Option~Path~ dest  %% 导出位置（终端上的位置。第4章 11.2・15.2）
    +RefPin reference  %% 版本与文字文件的（path、SHA-256）
    +InsertContext inserts
    +u32 save_seq  %% 保存的连号（版本副本的名称）
    +u32 photo_count
    +bool read_only  %% 不记录。因无法取得锁而以只读方式打开（第4章 11.7）
  }
  class Photo {
    +u32 index
    +Path path
    +Hash sha256
    +u64 bytes
    +Rfc3339 mtime
    +u32 width
    +u32 height
    +Option~Rfc3339~ taken_at  %% {shot_date}（core-image的Header）
    +PhotoStatus status  %% Pending | Auto | Edited | NeedsFix | Reposition | Unreadable（第4章 12.2）
    +Overrides overrides
    +[ExportRecord] exports
  }
  class Overrides {
    +Map~BlockId, BlockOverride~ blocks  %% anchor・inset・scale・rotation
    +Map~LayerId, LayerOverride~ layers  %% visible・color
    +[Layer] extra_layers
  }
  class InsertContext {
    +String handle
    +Role role  %% cosplayer | photographer | authorized（本区块的枚举）
    +[String] accounts
    +Option~WorkParty~ grantor
    +Option~Uuid~ grant_id
    +Option~WorkParty~ coholder
    +Option~Role~ coholder_role
    +Option~String~ shoot
    +String export_date  %% YYYY-MM-DD
    +Option~String~ license_short
    +String work_id  %% 样本00000-00000-000或实际值（显示形式）
  }
  class Sessions {
    +create(name, photos: [Path], template, presets: [ExportPreset], id_in_filename, ctx: InsertContext) Session  %% 探测照片，读不出的为Unreadable
    +probe_photo(index, path) Photo
    +open(id) Opened  %% 作业与照片的确认（不存在・已改变・无法读取・变得可读。第4章 11.4、11.6、12.2）。损坏的记录从备份的版本恢复（STO-014）
    +load(id) Session  %% 不确认即读取（同步收到的作业）
    +photos_of(id) [Photo]  %% 照片的记录（recover 只读头部）
    +photo_record(id, index) Option~Photo~
    +snapshot(id) SessionSnapshot  %% 一览的索引。没有则重新生成
    +save(session)  %% 把前一版本留在versions/，删除超过5个的旧版本（第4章 11.4）
    +autosave(session, changed_photos: [u32])  %% 操作停止2秒后、切换界面时、关闭时。仅头部与改变了的照片
    +versions(id) [Version]
    +recover() [Session]  %% 最近的顺序
    +status(id) Option~Stage~
    +lock(id) SessionLock  %% 取不到则STO-009（只读打开）
    +relink_photo(session, index, path)  %% 仅当SHA-256相同（STO-015）
    +relink_folder(session, folder) [u32]  %% 在文件夹中查找相同的SHA-256（第4章 11.6）
    +remove_photo(session, index)  %% 编号不前移
    +writable(session)  %% 以只读方式打开的作业则为STO-016
    +pin_reference(session, bundle: RefBundle)  %% 把texts/复制到reference/texts/
    +precheck(session, output_dir: Option~Path~, free: Option~u64~) [Issue]  %% 摆放前・需调整・读不出・重新确认位置・Instagram的纵横比・空余的估算（1张的估算×张数）・与原图同一文件夹（第4章 12.2、14.5、16）。缺字的照片（3.4）由 app-client 添加
    +referenced_assets() [Hash]
  }
  class HistoryTarget {
    <<enumeration>>
    Session  %% 每个作业1条（批量套用的界面与“修改作业”共用）
    Template  %% 修改模板的状态按模板分别
  }
  class History {
    +new(limit) History  %% 设置edit.undo_steps（50〜1,000）
    +set_limit(n)  %% 在界面上更改步数时（调低时在下一步删除最旧的步）
    +forget(target)  %% 另存为之后去除原来的对象
    +open(target: HistoryTarget, log: Path)  %% 读history.log。超过上限2倍则重写
    +record(target, before: Json, after: Json, label: StepLabel, coalesce_key: Option~String~)  %% 差分作为1步。撤销之后的步被丢弃。作业的文档包含照片的记录（第4章 10.1）
    +undo(target, doc: Json) Option~HistoryStep~  %% 在历史之外改变・消失之处保留当前的值
    +redo(target, doc: Json) Option~HistoryStep~
    +list(target) [(HistoryStep, bool)]  %% 从新到旧，说明的文字，是否生效
    +goto(target, seq, doc: Json) bool
    +position(target) (usize, usize)
    +clear()  %% 丢弃内存中的步（导入备份后由app-client调用。文件保留）
    %% coalesce：第4章 10.2。同一coalesce_key（move:<区块>、text:<图层>等）在1秒内连续则并入前一步。批量为1步
  }
  class StepLabel {
    +String key  %% 做了什么：操作的文案的键
    +Map args  %% name：操作前的组・图层的名称
    +StepScope scope  %% 对哪些照片：template、all、photo（文件名）、photos（张数）。第4章 10.3。界面以当前的语言组成句子
  }
  class Editor {
    +apply_edit(ctx: RenderCtx, session, target: Target, op: EditOp, history, htarget, background: Option~Pixels8~)  %% 之后以Layouter的issues更新PhotoStatus（第4章 12.2）。历史记1步
    +apply_edits(ctx, session, target, ops: [EditOp], history, htarget, background)  %% 把操作的列作为历史的1步（第4章 9.1 的对齐）。被拒绝则保持原样
    +apply_bulk(ctx, session, photos, op: BulkOp, history, htarget, saliency: Option~SaliencyModel~, placer: Option~Placer~)
    +adopt_template_version(session, template, history, htarget)  %% 保留调整，状态变为Auto。历史的1步（第4章 10.2）
    +recheck(ctx, session, index, background: Option~Pixels8~) bool  %% 以每张照片的背景重新求状态（第4章 12.2、3.2）
    +missing_glyph_photos(ctx, session) [index]  %% 不带背景重新排版需调整的照片（第4章 3.4）
    +recheck_issues(ctx, session, index, background: Option~Pixels8~) (bool, [Issue])  %% recheck的本体。也返回决定状态的布局问题（带组的名称）
    +grid_thumbnail(ctx, session, index, cache_dir) (Jpeg, bool, [Issue])  %% 在网格的缩略图上叠加可视签名（第4章 12.1、12.4、11.8）。也返回需调整的理由（3.2）
    +auto_place(ctx, session, photos, saliency, placer, par, progress, cancel) AutoPlaced  %% 每次par张并行，进度按每张，取消在批的边界（第1章 10.5、第4章 7.2）
    +auto_place_recorded(ctx, session, photos, saliency, placer, history, htarget, par, progress, cancel) AutoPlaced  %% 整体为历史的1步（第4章 10.2）
    +prepare_batch(photos, saliency, par, cancel, progress) [(index, Prepared)]  %% 按批用线程并行求出，不接触作业（第4章 7.2）
    +place_prepared(ctx, session, prepared, placer, only_pending) [index]  %% 只对布局前的照片布局，不作为历史的步骤（第4章 7.2）
    +parallelism_for(photos) usize  %% 第4章 14.4 的并行数（按文件头的位深决定每像素的字节数）
    +preview(ctx, session, photo, viewport: Viewport, cache_dir, display_icc: Option~Bytes~) PreviewFrame
  }
  class RenderCtx {
    +Fonts fonts
    +Shaper shaper
    +ContrastRule contrast
    +Lang lang
    +Path assets_dir
  }
  class Target {
    <<enumeration>>
    Template  %% 作业的副本（或“修改模板”的模板）
    Photo(index)  %% 照片的调整
  }
  class SaliencyModel {
    <<trait>>
    +saliency(image: Image) ProbMap  %% 320×320（不保持纵横比的LANCZOS），以均值(0.485,0.456,0.406)・标准差(0.229,0.224,0.225)归一化，u2netp（rembg的ONNX。输入input.1，首个输出以最小・最大归一到0〜1）。地图保持320×320，读取时拉伸照片的坐标
  }
  class Placer {
    <<trait>>
    +place(blocks: [(w, h, vertical, anchor)], prob_map, photo: Size) [Candidate]  %% 候选（9点＋竖排4处）的穷举。同分取距原基准点系数最近者
  }
  class TemplateSnapshot {
    +[Block] blocks  %% 把photo.overrides与extra_layers套用到作业的副本上、组合所需的形式（类型由core-render持有。传给其Layouter）
    +[AssetRef] assets
  }
  class Inserts {
    +Map~String,Option~String~~ values  %% {handle}等插入的值。由InsertContext与Photo（shot_date）生成。没有的值为None（不绘制该行）
  }
  class Exporting {
    +export_plan(session, exists: fn(WorkId) bool, next_id: fn() WorkId) [ExportItem]  %% 按预设为未导出的照片分配识别编号。exists为WorkIndex（重复则重新生成），next_id为调用方传入的编号来源
    +presets() [ExportPreset]
    +mark_exported(session, photo, preset, work_id, output_hash)
    +exported(session) [ExportRecord]
    +parallelism(photo_sizes: [(w, h, bytes_per_px)], free_memory: Option~u64~) u32  %% 没有则读/proc/meminfo（Linux）
    +render_export(ctx: RenderCtx, session, photo, preset, target: Size, ictx: InsertContext, background: Option~Pixels8~) [(RgbaImage, Pos)]
  }
  class ExportItem {
    +u32 photo
    +PresetId preset
    +WorkId work_id
    +Option~WorkId~ duplicate_of  %% 同一SHA-256的第2张及以后（第3章 9）
    +Option~Size~ target
    +String out_stem  %% SNS用为<原名>_<13字符>
  }
  class Merge {
    +merge_remote(templates: Templates, sessions: Sessions, remote_templates: [Template], remote_sessions: [Session]) MergeReport  %% adopted・kept・both。作业的 dest 保持本终端的值且不比较
  }
  class PreviewFrame {
    +Option~Path~ photo_preview  %% 缩小的预览的路径（按照片与屏幕的ICC保存）
    +[u32, u32] photo_px  %% 原图的宽与高（界面以原图的像素计算倍率）
    +Option~RgbaImage~ region  %% 超过缩小图片的倍率时为可见范围的原尺寸裁切（倍率不足1时缩到屏幕的像素）
    +[(BlockId, RgbaImage, Rect)] blocks  %% 按组的透明图片与框（app-client写成PNG并返回路径）
    +[Issue] issues
    +[BlockFrame] frames  %% 组的框・角度・图层的矩形（界面的吸附与命中）
  }
  class ImportTplResult {
    <<enumeration>>
    Imported(Template)
    AlreadyHave  %% 同一id且版本相同或更旧
    NewVersion(Template)  %% 同一id且版本更新
    ImportedAsCopy(Template)  %% 同一id・同一版本而内容不同 →“（导入）”
    Rejected(Event)
  }
  Template --> Block
  Block --> Layer
  Session --> ExportPreset
  History ..> HistoryTarget
  History ..> StepLabel
  Editor ..> Limits
  Layer --> TextLayer
  Layer --> ImageLayer
  Session --> Photo
  Session --> InsertContext
  Photo --> Overrides
  Templates --> Template
  Sessions --> Session
  Editor ..> SaliencyModel
  Editor ..> Placer
  Exporting ..> Session
  Exporting --> TemplateSnapshot
  Exporting --> Inserts
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-140|`Templates`（`assets_gc_candidates`由backup使用）|app-client・backup|第4章 8、15.1、第1章 8.4|
|B-141|`Sessions`（创建・打开・保存・恢复・替换・移除・只读的确认）|app-client・sign|第4章 11、12.1、15.2|
|B-142|`History`（文件名`history::LOG_FILE`也由core-backup用于作为追加的记录复制）|app-client・backup|第4章 10|
|B-143|`Editor::auto_place`、`auto_place_recorded`|app-client|第4章 7.2、12.3|
|B-144|`Editor::preview`（也返回其他组的框，吸附的线由ui计算）、`grid_thumbnail`|app-client|第4章 9.4、12.1|
|B-145|`Editor::apply_edit`、`apply_edits`、`apply_bulk`、`adopt_template_version`、`recheck`、编辑模板状态的`apply_to_template_kept`・`step_label`、`document`・`insert_values`（打开中的文档与插入字段的值）、`batch_coalesce_key`|app-client|第4章 4.2、4.3、3.2、9.1、10.2、10.3|
|B-146|`Exporting::export_plan`（为各`ExportItem`编识别编号并持有，编号取自调用方的`next_id`。第3章 9）、`presets`|sign・app-client|第4章 14.1、14.6、第3章 9|
|B-147|`Exporting::mark_exported`、`exported`|sign|第3章 9、第4章 14.6|
|B-148|`Sessions::precheck`、`Editor::missing_glyph_photos`|app-client|第4章 3.4、12.2、14.5、16|
|B-149|`Exporting::parallelism`|sign|第4章 14.4|
|B-150|`Sessions::pin_reference`|app-client|第5章 4、第4章 11.2|
|B-151|`Merge::merge_remote`|sync・backup|第4章 8.2|
|B-152|`Exporting::render_export`|sign|第4章 14.2|
- `EditOp`的种类（选择・移动・大小・旋转・对齐・复制・粘贴・图层的操作・格式・数值输入）与`coalesce`的规则依第4章 10.2。`BulkOp`为第4章 12.3的5种。

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`SaliencyModel`|u2netp（ONNX。core-mark的`Onnx::session`）|模型文件的替换（记录版本）|第4章 7.2|
|`Placer`|候选（9点＋竖排4处）的穷举，概率合计的最小|固定|第4章 7.2|
|`MergePolicy`（与core-store共用）|同一编号取版本・保存连号较新者。两者都有变更则两者都保留|固定|第4章 8.2|

## 数据设计（本区块持有形式的记录）
|记录|形式|栏|由来|
|---|---|---|---|
|`templates/<编号>/template.json`（`nrsd.template/2`）|JSON|第4章 15.1的表（`Template`・`Block`・`Layer`）。值的枚举也在15.1|第4章 15.1|
|`templates/<编号>/local.json`（`nrsd.template_local/1`）|JSON|`sample_photos{kind → path}`、`last_used_at`、`order`（排序后的位置）。不放入交接的文件|第4章 8、9.2|
|`templates/<编号>/draft.json`|JSON|确定前的草稿（同一形式）|第4章 8.2|
|`sessions/<编号>/work.json`（`nrsd.session/1`的头部）|JSON|第4章 15.2中除`photos`・`history`以外的栏|第4章 11.3、15.2|
|`sessions/<编号>/photos/<编号>.json`（`nrsd.session_photo/1`）|JSON|`Photo`的栏|第4章 11.3|
|`sessions/<编号>/history.log`|JSON Lines（1步1行。RFC 6902）|`seq`、`at`、`at_ms`、`label`（`StepLabel`）、`forward`、`back`、`coalesce_key`。撤销・重做之后的位置的行`{position}`|第4章 10.3、11.3|
|`sessions/<编号>/snapshot.json`（`nrsd.session_snapshot/1`）|JSON|一览的索引（可重新生成）|第4章 11.3|
|`sessions/<编号>/versions/<保存的连号>[-remote].json`（`nrsd.session_version/1`）、`lock`|1个文件的副本（work.json与全部照片的记录。`-remote`为同步时保留的对方的版本）、OS的锁|第4章 11.4、11.7|第4章 11.8|
|`sessions/<编号>/reference/texts/`|副本|固定的文字文件（第5章 4）|第4章 11.8|
|`templates/<编号>/versions/<版本>.json`|副本|对齐时保留较旧的一方|第4章 8.2|
|`assets/<SHA-256的16进制>`（无扩展名）|图片・字体的文件|自带的素材|第4章 5、6.4|
|`.nrsdtpl`（交接）|ZIP|`template.json`与图片图层的图片。上限依第4章 8.3|第4章 8.3|
- 缩小图像由core-image在`thumbs/`生成，本区块传入存放处（第4章 11.8）。
