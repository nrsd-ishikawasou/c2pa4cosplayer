# core-work（業務。テンプレート、作業、履歴、自動配置、書き出しの型）

## 受ける節
- [第3章 8.3 原本を変えない](../../../../docs/jp/design/03_基本設計書_署名処理.md#83-原本を変えない)
- 第4章：[1 設計上の決定の一覧](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#1-設計上の決定の一覧)、[2 可視署名の範囲](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#2-可視署名の範囲)、[3.1 中身と差し込み](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#31-中身と差し込み)、[4.1〜4.4 構造・層・まとまり・上限](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#41-構造)、[5 画像の層](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#5-画像の層)、[6.2 代わりのフォントの並び](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#62-代わりのフォントの並び)、[7.1 位置と大きさ](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#71-位置と大きさ)、[7.2 自動配置](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#72-自動配置)、[7.3 収まらない場合](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#73-収まらない場合)、[7.4 敷き詰め](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#74-敷き詰め)、[8.1〜8.3 テンプレートの管理・版・受け渡し](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#81-管理)、[8.4 既定のテンプレート](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#84-既定のテンプレート)、[9.1 選ぶ・動かす](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#91-選ぶ動かす)、[9.4 プレビュー](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#94-プレビュー)、[10.1〜10.6 履歴](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#101-履歴の単位)、[11.1〜11.9 作業](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#111-作業の単位)、[12.1〜12.4 一括適用](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#121-流れ)、[13.1 画像編集の画面の2つの状態](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#131-画像編集の画面の2つの状態)、[14.1 書き出しの型](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#141-書き出しの型)、[14.2 処理](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#142-処理)、[14.4〜14.6 並行・置き場・再開](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#144-大きな画像と並行の処理)、[15.1 テンプレート](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#151-テンプレートschema-nrsdtemplate2)、[15.2 作業](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#152-作業schema-nrsdsession1)、[16 失敗の扱い](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#16-失敗の扱い)、[17 実測と確認の一覧](../../../../docs/jp/design/04_基本設計書_画像編集と一括適用.md#17-実測と確認の一覧)
- 役割と外部の部品：[第11章 7.1](../../../../docs/jp/design/11_基本設計書_開発基盤.md#71-rust-の部品の分け方)

## 依存
- 下：[core-common](core-common.md)（SHA-256 の B-003）、[core-store](core-store.md)（`AtomicFile`、`SessionLock`、`SafeArchive`、`Space`、`Schema`、`Settings`）、[core-image](core-image.md)（`probe`・`decode`・`Thumbs`・`validate_image`・`DisplayIcc`・`ColorEngine`）、[core-render](core-render.md)（`Fonts`・`Layouter`・`Renderer`・`ContrastRule`）、[core-mark](core-mark.md)（`Onnx::session`：u2netp の推論）、[core-rights](core-rights.md)（`license_short`、`PermittedScope`）、[core-ref](core-ref.md)（`pinned`）。
- core-identity に依存しない：差し込みの値 `InsertContext` は呼ぶ側（app-client・core-sign）が集めて渡す。
- 控え・別の端末との揃えは本ブロックの `merge_remote` が規則を持ち、core-backup・core-sync が呼ぶ。

## クラス図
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
    +String content  %% {差し込み} を含む。中括弧そのものは {{ }}。500文字まで
    +TextStyle style
    +DateFormat date_format  %% iso | ja | en
    +Option~Url~ account_url  %% {account} に使う告知先アカウント（テンプレートが URL で持つ。相手に同じ URL が無ければその行を描かない）
  }
  class ExportPreset {
    +PresetId id  %% X | Instagram | Weibo | Xiaohongshu | Pixiv | Patreon | Delivery | Custom
    +Option~u32~ long_edge  %% X・微博・pixiv 2048、Patreon 1920
    +Option~u32~ width  %% Instagram・小紅書 1080
    +Format format  %% JPEG。受け渡し用は元の形式、自分で決めるは JPEG・PNG
    +Option~u64~ max_bytes  %% X 5MB、微博 20MB、pixiv 32MB
    +Option~(f32, f32)~ aspect_range  %% Instagram 1.91:1〜3:4（外れれば書き出しの前に知らせる）
    +u8 quality_floor  %% 80（SizeFitter の下限）
  }
  class Limits {
    <<module>>
    +MAX_BLOCKS 4
    +MAX_LAYERS 20
    +MAX_TEXT_CHARS 500  %% 第4章 4.4。apply_edit が超える操作を拒む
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
    +save(template)  %% 版を1つ上げ、下書きを消す（第4章 8.2）
    +export_tpl(id, out_dir, include_fonts) Path  %% 持ち込みのフォントを入れるのは自分の端末の揃えだけ（第4章 6.4）
    +import_tpl(path) ImportTplResult
    +draft_autosave(template)
    +draft(id) Option~Template~
    +drafts() [Template]  %% 確定していない下書き（第4章 11.5）
    +add_asset(path) Hash  %% 画像の層の素材を assets/ に写す（第4章 5）
    +set_sample_photo(id, kind, path)
    +save_from_session(session) Template
    +save_as(template, name) Template  %% 別名で保存。下書きと履歴は新しい物へ
    +add_font(path) FontAsset  %% 持ち込みのフォントを assets へ
    +font_assets() [Path]
    +assets_gc_candidates(session_refs: [Hash]) [Hash]  %% どのテンプレート・作業からも参照されない素材（第1章 8.4）。作業の参照は Sessions::referenced_assets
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
    +Option~Path~ dest  %% 書き出し先（端末の場所。第4章 11.2・15.2）
    +RefPin reference  %% 版と、文言のファイルの（path、SHA-256）
    +InsertContext inserts
    +u32 save_seq  %% 保存の連番（版の控えの名前）
    +u32 photo_count
    +bool read_only  %% 記録しない。印を取れず読むだけで開いた（第4章 11.7）
  }
  class Photo {
    +u32 index
    +Path path
    +Hash sha256
    +u64 bytes
    +Rfc3339 mtime
    +u32 width
    +u32 height
    +Option~Rfc3339~ taken_at  %% {shot_date}（core-image の Header）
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
    +Role role  %% cosplayer | photographer | authorized（本ブロックの列挙）
    +[String] accounts
    +Option~WorkParty~ grantor
    +Option~Uuid~ grant_id
    +Option~WorkParty~ coholder
    +Option~Role~ coholder_role
    +Option~String~ shoot
    +String export_date  %% YYYY-MM-DD
    +Option~String~ license_short
    +String work_id  %% 見本 00000-00000-000 または実際（表示の形）
  }
  class Sessions {
    +create(name, photos: [Path], template, presets: [ExportPreset], id_in_filename, ctx: InsertContext) Session  %% 写真を probe し、読めない物は Unreadable
    +probe_photo(index, path) Photo
    +open(id) Opened  %% 作業と、写真の確かめ（無い・変わった・読めない・読めるようになった。第4章 11.4、11.6、12.2）。壊れた記録は控えの版から（STO-014）
    +load(id) Session  %% 確かめずに読む（揃えで受けた作業）
    +photos_of(id) [Photo]  %% 写真の記録（recover は見出しだけ）
    +photo_record(id, index) Option~Photo~
    +snapshot(id) SessionSnapshot  %% 一覧の索引。無ければ作り直す
    +save(session)  %% 直前の版を versions/ に残し、5つを超えた古いものを消す（第4章 11.4）
    +autosave(session, changed_photos: [u32])  %% 操作が止まって2秒、画面を移る時、閉じる時。ヘッダと変わった写真だけ
    +versions(id) [Version]
    +recover() [Session]  %% 最近の順
    +status(id) Option~Stage~
    +lock(id) SessionLock  %% 取れなければ STO-009（読むだけで開く）
    +relink_photo(session, index, path)  %% 同じ SHA-256 の時だけ（STO-015）
    +relink_folder(session, folder) [u32]  %% フォルダーの中で同じ SHA-256 を探す（第4章 11.6）
    +remove_photo(session, index)  %% 番号は詰めない
    +writable(session)  %% 読むだけで開いた作業なら STO-016
    +pin_reference(session, bundle: RefBundle)  %% texts/ を reference/texts/ に写す
    +precheck(session, output_dir: Option~Path~, free: Option~u64~) [Issue]  %% 置く前・要手直し・読めない・位置を見直す・Instagram の縦横比・空きの見積もり（1枚の見積もり×枚数）・原本と同じフォルダー（第4章 12.2、14.5、16）。字の無い写真（3.4）は app-client が足す
    +referenced_assets() [Hash]
  }
  class HistoryTarget {
    <<enumeration>>
    Session  %% 作業ごとに1本（一括適用の画面と「作業を直す」で共通）
    Template  %% テンプレートを直す状態はテンプレートごとに別
  }
  class History {
    +new(limit) History  %% 設定 edit.undo_steps（50〜1,000）
    +set_limit(n)  %% 画面から段数を変えた時（下げた時は次の段で古い段から消す）
    +forget(target)  %% 別名で保存の後に元の対象を除く
    +open(target: HistoryTarget, log: Path)  %% history.log を読む。上限の2倍を超えていれば書き直す
    +record(target, before: Json, after: Json, label: StepLabel, coalesce_key: Option~String~)  %% 差分を1段に。取り消した後の段は消える。作業の文書は写真の記録を含む（第4章 10.1）
    +undo(target, doc: Json) Option~HistoryStep~  %% 履歴の外で変わった・無くなった所は今の値を残す
    +redo(target, doc: Json) Option~HistoryStep~
    +list(target) [(HistoryStep, bool)]  %% 新しい順、説明の文、効いているか
    +goto(target, seq, doc: Json) bool
    +position(target) (usize, usize)
    +clear()  %% 記憶の段を捨てる（控えの取り込みの後に app-client。ファイルは残す）
    %% coalesce：第4章 10.2。同じ coalesce_key（move:<まとまり>、text:<層> 等）が1秒以内に続けば前の段に畳む。一括は1段
  }
  class StepLabel {
    +String key  %% 何を：操作の文言の鍵
    +Map args  %% name：当てる前のまとまり・層の名前
    +StepScope scope  %% どの写真に：template、all、photo（ファイルの名前）、photos（枚数）。第4章 10.3。画面が今の言語で文にする
  }
  class Editor {
    +apply_edit(ctx: RenderCtx, session, target: Target, op: EditOp, history, htarget, background: Option~Pixels8~)  %% 後に Layouter の issues で PhotoStatus を更新（第4章 12.2）。履歴に1段
    +apply_edits(ctx, session, target, ops: [EditOp], history, htarget, background)  %% 操作の列を履歴の1段で（第4章 9.1 の揃え）。断られたら元のまま
    +apply_bulk(ctx, session, photos, op: BulkOp, history, htarget, saliency: Option~SaliencyModel~, placer: Option~Placer~)
    +adopt_template_version(session, template, history, htarget)  %% 手直しは残し、状態を Auto に。履歴の1段（第4章 10.2）
    +recheck(ctx, session, index, background: Option~Pixels8~) bool  %% 写真ごとの背景で状態を求め直す（第4章 12.2、3.2）
    +missing_glyph_photos(ctx, session) [index]  %% 要手直しの写真を背景なしで組み直す（第4章 3.4）
    +recheck_issues(ctx, session, index, background: Option~Pixels8~) (bool, [Issue])  %% recheck の中身。状態を決めた配置の問題（まとまりの名つき）も返す
    +grid_thumbnail(ctx, session, index, cache_dir) (Jpeg, bool, [Issue])  %% 格子の縮小の画像に可視署名を重ねる（第4章 12.1、12.4、11.8）。要手直しの理由も返す（3.2）
    +auto_place(ctx, session, photos, saliency, placer, par, progress, cancel) AutoPlaced  %% par 枚ずつ並べ、進みは1枚ごと、取り消しは束の境（第1章 10.5、第4章 7.2）
    +auto_place_recorded(ctx, session, photos, saliency, placer, history, htarget, par, progress, cancel) AutoPlaced  %% 全体で履歴の1段（第4章 10.2）
    +prepare_batch(photos, saliency, par, cancel, progress) [(index, Prepared)]  %% 束ごとに糸で並べて求め、作業に触れない（第4章 7.2）
    +place_prepared(ctx, session, prepared, placer, only_pending) [index]  %% 置く前の写真だけに置き、段にしない（第4章 7.2）
    +parallelism_for(photos) usize  %% 第4章 14.4 の並行の数（見出しの深さで1画素のバイト数）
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
    Template  %% 作業の写し（または「テンプレートを直す」のテンプレート）
    Photo(index)  %% 写真の手直し
  }
  class SaliencyModel {
    <<trait>>
    +saliency(image: Image) ProbMap  %% 320×320（縦横比を保たず LANCZOS）、平均 (0.485,0.456,0.406)・標準偏差 (0.229,0.224,0.225) で正規化、u2netp（rembg の ONNX。入力 input.1、先頭の出力を最小・最大で 0〜1 に）。地図は 320×320 のまま持ち、読む時に写真の座標を引き延ばす
  }
  class Placer {
    <<trait>>
    +place(blocks: [(w, h, vertical, anchor)], prob_map, photo: Size) [Candidate]  %% 候補（9点＋縦書き4か所）の総当たり。同点は元の基準点の係数の距離
  }
  class TemplateSnapshot {
    +[Block] blocks  %% 作業の写しに photo.overrides と extra_layers を当てた、組み立てに要る形（型は core-render が持つ。Layouter に渡す）
    +[AssetRef] assets
  }
  class Inserts {
    +Map~String,Option~String~~ values  %% {handle} 等の差し込みの値。InsertContext と Photo（shot_date）から作る。無い値は None（その行を描かない）
  }
  class Exporting {
    +export_plan(session, exists: fn(WorkId) bool, next_id: fn() WorkId) [ExportItem]  %% 型ごとに未の写真へ識別番号を振る。exists は WorkIndex（重なれば作り直す）、next_id は呼ぶ側が渡す番号の出どころ
    +presets(custom: [ExportPreset]) [ExportPreset]
    +mark_exported(session, photo, preset, work_id, output_sha256)
    +exported(session) [(index, ExportRecord)]
    +parallelism(photo_sizes: [(w, h, bytes_per_px)], free_memory: Option~u64~) u32  %% 無ければ /proc/meminfo（Linux）
    +render_export(ctx: RenderCtx, session, photo, preset, target: Size, ictx: InsertContext, background: Option~Pixels8~) [(RgbaImage, Pos)]
  }
  class ExportItem {
    +u32 photo
    +PresetId preset
    +WorkId work_id
    +Option~WorkId~ duplicate_of  %% 同じ SHA-256 の2枚目以降（第3章 9）
    +Option~Size~ target
    +String out_stem  %% SNS 用は <元の名前>_<13文字>
  }
  class Merge {
    +merge_remote(templates: Templates, sessions: Sessions, remote_templates: [Template], remote_sessions: [Session]) MergeReport  %% adopted・kept・both。作業の dest はこの端末の値を保ち比べない
  }
  class PreviewFrame {
    +Option~Path~ photo_preview  %% 縮小のプレビューの道（写真と画面の ICC ごとの控え）
    +[u32, u32] photo_px  %% 原本の幅と高さ（画面は倍率を原本の画素で数える）
    +Option~RgbaImage~ region  %% 縮小の画像の倍率を超えた時は見えている範囲の原寸の切り出し（倍率1未満は画面の画素へ縮める）
    +[(BlockId, RgbaImage, Rect)] blocks  %% まとまりごとの透過の画像と枠（app-client が PNG に書いて道を返す）
    +[Issue] issues
    +[BlockFrame] frames  %% まとまりの枠・角度・層の矩形（画面の寄せと当たり）
  }
  class ImportTplResult {
    <<enumeration>>
    Imported(Template)
    AlreadyHave  %% 同じ id で版が同じか古い
    NewVersion(Template)  %% 同じ id で版が新しい
    ImportedAsCopy(Template)  %% 同じ id・同じ版で中身が違う →「（取り込み）」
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

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-140|`Templates`（`assets_gc_candidates` は backup が使う）|app-client・backup|第4章 8、15.1、第1章 8.4|
|B-141|`Sessions`（作成・開く・保存・復旧・差し替え・外し・読むだけの確かめ）|app-client・sign|第4章 11、12.1、15.2|
|B-142|`History`（ファイルの名 `history::LOG_FILE` は core-backup が追記の記録として写すのにも使う）|app-client・backup|第4章 10|
|B-143|`Editor::auto_place`、`auto_place_recorded`|app-client|第4章 7.2、12.3|
|B-144|`Editor::preview`（他のまとまりの枠も返し、吸着の線は ui が計算）、`grid_thumbnail`|app-client|第4章 9.4、12.1|
|B-145|`Editor::apply_edit`、`apply_edits`、`apply_bulk`、`adopt_template_version`、`recheck`、テンプレートを直す状態の `apply_to_template_kept`・`step_label`、`document`・`insert_values`（開いている文書と差し込みの値）、`batch_coalesce_key`|app-client|第4章 4.2、4.3、3.2、9.1、10.2、10.3|
|B-146|`Exporting::export_plan`（各 `ExportItem` に識別番号を振って持つ。番号は呼ぶ側の `next_id` から引く。第3章 9）、`presets`|sign・app-client|第4章 14.1、14.6、第3章 9|
|B-147|`Exporting::mark_exported`、`exported`|sign|第3章 9、第4章 14.6|
|B-148|`Sessions::precheck`、`Editor::missing_glyph_photos`|app-client|第4章 3.4、12.2、14.5、16|
|B-149|`Exporting::parallelism`|sign|第4章 14.4|
|B-150|`Sessions::pin_reference`|app-client|第5章 4、第4章 11.2|
|B-151|`Merge::merge_remote`|sync・backup|第4章 8.2|
|B-152|`Exporting::render_export`|sign|第4章 14.2|
- `EditOp` の種類（選ぶ・動かす・大きさ・回転・揃え・写す・貼る・層の操作・書式・数で入れる）と `coalesce` の規則は第4章 10.2。`BulkOp` は第4章 12.3 の5つ。

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`SaliencyModel`|u2netp（ONNX。core-mark の `Onnx::session`）|モデルのファイルの差し替え（版を記録）|第4章 7.2|
|`Placer`|候補（9点＋縦書き4か所）の総当たり、確率の合計の最小|固定|第4章 7.2|
|`MergePolicy`（core-store と共有）|同じ番号は版・保存の連番の新しい方。両方が変わっていれば両方|固定|第4章 8.2|

## データ設計（このブロックが形を持つ記録）
|記録|形|欄|由来|
|---|---|---|---|
|`templates/<番号>/template.json`（`nrsd.template/2`）|JSON|第4章 15.1 の表（`Template`・`Block`・`Layer`）。値の列挙も 15.1|第4章 15.1|
|`templates/<番号>/local.json`（`nrsd.template_local/1`）|JSON|`sample_photos{kind → path}`、`last_used_at`、`order`（並べ替えた順）。受け渡しのファイルに入れない|第4章 8、9.2|
|`templates/<番号>/draft.json`|JSON|確定前の下書き（同じ形）|第4章 8.2|
|`sessions/<番号>/work.json`（`nrsd.session/1` のヘッダ）|JSON|第4章 15.2 のうち `photos`・`history` を除く欄|第4章 11.3、15.2|
|`sessions/<番号>/photos/<番号>.json`（`nrsd.session_photo/1`）|JSON|`Photo` の欄|第4章 11.3|
|`sessions/<番号>/history.log`|JSON Lines（1段1行。RFC 6902）|`seq`、`at`、`at_ms`、`label`（`StepLabel`）、`forward`、`back`、`coalesce_key`。取り消し・やり直しの後の位置の行 `{position}`|第4章 10.3、11.3|
|`sessions/<番号>/snapshot.json`（`nrsd.session_snapshot/1`）|JSON|一覧の索引（作り直せる）|第4章 11.3|
|`sessions/<番号>/versions/<保存の連番>[-remote].json`（`nrsd.session_version/1`）、`lock`|1つのファイルの写し（work.json と写真の記録の全部。`-remote` は揃えで残した相手の版）、OS の鍵|第4章 11.4、11.7|第4章 11.8|
|`sessions/<番号>/reference/texts/`|写し|固定した文言のファイル（第5章 4）|第4章 11.8|
|`templates/<番号>/versions/<版>.json`|写し|揃えで古い方を残す|第4章 8.2|
|`assets/<SHA-256 の16進>`（拡張子なし）|画像・フォントのファイル|持ち込みの素材|第4章 5、6.4|
|`.nrsdtpl`（受け渡し）|ZIP|`template.json` と画像の層の画像。上限は第4章 8.3|第4章 8.3|
- 縮小の画像は core-image が `thumbs/` に作り、本ブロックは置き場を渡す（第4章 11.8）。
