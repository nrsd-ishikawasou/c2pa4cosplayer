# core-work (business; templates, work sessions, history, auto-placement, export presets)

## Sections taken
- [Chapter 3, 8.3 The Original is not changed](../../../../docs/en/design/03_Basic Design_Signing.md#83-the-original-is-not-changed)
- Chapter 4: [1 List of design decisions](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#1-list-of-design-decisions), [2 Scope of the Visible Signature](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#2-scope-of-the-visible-signature), [3.1 Content and insertions](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#31-content-and-placeholders), [4.1–4.4 Structure, layers, blocks, limits](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#41-structure), [5 Image layers](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#5-image-layers), [7.2 Auto-placement](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#72-auto-placement), [8.1–8.3 Managing, versioning, and handing over templates](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#81-management), [9.4 Preview](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#94-preview), [10.1–10.6 History](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#101-unit-of-history), [11.1–11.9 Work sessions](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#111-unit-of-a-work-session), [12.1–12.4 Batch application](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#121-flow), [14.1 Export presets](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#141-export-presets), [14.2 Processing](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#142-processing), [14.4–14.6 Concurrency, locations, resuming](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#144-large-images-and-parallel-processing), [15.1 Templates](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#151-template-schema-nrsdtemplate2), [15.2 Work sessions](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#152-work-session-schema-nrsdsession1), [16 Handling of failures](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#16-handling-failures), [17 List of measurements and confirmations](../../../../docs/en/design/04_Basic Design_Image Editing and Batch Application.md#17-list-of-measurements-and-checks)
- Roles and external components: [Chapter 11, 7.1](../../../../docs/en/design/11_Basic Design_Development Base.md#71-how-the-rust-components-are-divided)

## Dependencies
- Below: [core-common](core-common.md), [core-store](core-store.md) (`AtomicFile`, `SessionLock`, `SafeArchive`, `Space`, `Schema`, `Settings`), [core-hash](core-hash.md), [core-image](core-image.md) (`probe`, `decode`, `Thumbs`, `validate_image`, `DisplayIcc`, `ColorEngine`), [core-render](core-render.md) (`Fonts`, `Layouter`, `Renderer`, `ContrastRule`), [core-mark](core-mark.md) (`Onnx::session`: u2netp inference), [core-rights](core-rights.md) (`license_short`, `PermittedScope`), [core-ref](core-ref.md) (`pinned`).
- Does not depend on core-identity: the insertion values `InsertContext` are gathered and passed by the caller (app-client, core-sign).
- Reconciliation with backups and other devices: this block's `merge_remote` holds the rules; core-backup and core-sync call it.

## Class diagram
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
    +String content  %% contains {insertions}. Literal braces are {{ }}. Up to 500 characters
    +TextStyle style
    +DateFormat date_format  %% iso | ja | en
    +Option~Url~ account_url  %% the Notice account used for {account} (the template holds it as a URL; if the recipient has no identical URL, that line is not drawn)
  }
  class ExportPreset {
    +PresetId id  %% X | Instagram | Weibo | Xiaohongshu | Pixiv | Patreon | Delivery | Custom
    +Option~u32~ long_edge  %% X, Weibo, pixiv 2048; Patreon 1920
    +Option~u32~ width  %% Instagram, Xiaohongshu 1080
    +Format format  %% JPEG. Delivery is the original format; Custom is JPEG or PNG
    +Option~u64~ max_bytes  %% X 5 MB, Weibo 20 MB, pixiv 32 MB
    +Option~(f32, f32)~ aspect_range  %% Instagram 1.91:1 to 3:4 (notified before export if outside)
    +u8 quality_floor  %% 80 (the floor of SizeFitter)
  }
  class Limits {
    <<module>>
    +MAX_BLOCKS 4
    +MAX_LAYERS 20
    +MAX_TEXT_CHARS 500  %% Chapter 4, 4.4. apply_edit refuses operations that exceed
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
    +save(template)  %% raises the version by one and removes the draft (Chapter 4, 8.2)
    +export_tpl(id, out_dir) Path
    +import_tpl(path) ImportTplResult
    +draft_autosave(template)
    +draft(id) Option~Template~
    +drafts() [Template]  %% unconfirmed drafts (Chapter 4, 11.5)
    +add_asset(path) Hash  %% copies an image-layer asset into assets/ (Chapter 4, 5)
    +set_sample_photo(id, kind, path)
    +save_from_session(session) Template
    +assets_gc_candidates(session_refs: [Hash]) [Hash]  %% assets referenced by no template or work session (Chapter 1, 8.4); the sessions' references come from Sessions::referenced_assets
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
    +RefPin reference  %% the version and the text files' (path, SHA-256)
    +InsertContext inserts
    +u32 save_seq  %% save sequence (the name of the kept version)
    +u32 photo_count
  }
  class Photo {
    +u32 index
    +Path path
    +Hash sha256
    +u64 bytes
    +Rfc3339 mtime
    +u32 width
    +u32 height
    +Option~Rfc3339~ taken_at  %% {shot_date} (core-image's Header)
    +PhotoStatus status  %% Auto | Edited | NeedsFix | Reposition | Unreadable (Chapter 4, 12.2)
    +Overrides overrides
    +[ExportRecord] exports
  }
  class Overrides {
    +Map~BlockId, BlockOverride~ blocks  %% anchor, inset, scale, rotation
    +Map~LayerId, LayerOverride~ layers  %% visible, color
    +[Layer] extra_layers
  }
  class InsertContext {
    +String handle
    +Role role  %% cosplayer | photographer | authorized (this block's enumeration)
    +[String] accounts
    +Option~WorkParty~ grantor
    +Option~Uuid~ grant_id
    +Option~WorkParty~ coholder
    +Option~Role~ coholder_role
    +Option~String~ shoot
    +String export_date  %% YYYY-MM-DD
    +Option~String~ license_short
    +String work_id  %% the sample 00000-00000-000 or the real one (display form)
  }
  class Sessions {
    +create(name, photos: [Path], template, presets: [ExportPreset], id_in_filename, ctx: InsertContext) Session  %% probes the photos; unreadable ones become Unreadable
    +probe_photo(index, path) Photo
    +open(id) Session
    +save(session)  %% keeps the previous version in versions/ and deletes old ones beyond five (Chapter 4, 11.4)
    +autosave(session)  %% 2 seconds after operations stop, when leaving the screen, when closing
    +versions(id) [Version]
    +recover() [Session]
    +status(id) Stage
    +adopt_template_version(session)
    +relink_photo(session, photo, path_or_folder)
    +remove_photo(session, photo)
    +set_insert_context(session, ctx)
    +pin_reference(session, bundle: RefBundle)
    +snapshot(id) SessionSnapshot  %% the index for the list; regenerated if absent
    +lock(id) SessionLock  %% STO-009 when not available (opened read-only)
    +precheck(session, output_dir: Option~Path~, free: Option~u64~) [Issue]  %% needs fixing, unreadable, reposition, Instagram aspect ratio, free space estimate (one photo's estimate x count), same folder as the Original (Chapter 4, 14.5 and 16)
    +referenced_assets() [Hash]
  }
  class HistoryTarget {
    <<enumeration>>
    Session  %% one per work session (shared by the batch application screen and "Edit work session")
    Template  %% the template editing state is separate per template
  }
  class History {
    +new(limit) History  %% setting edit.undo_steps (50 to 1,000)
    +open(target: HistoryTarget, log: Path)  %% reads history.log; rewritten when over twice the limit
    +record(target, before: Json, after: Json, label, coalesce_key: Option~String~)  %% the diff becomes one step; steps after an undo are discarded
    +undo(target, doc: Json) Option~HistoryStep~
    +redo(target, doc: Json) Option~HistoryStep~
    +list(target) [(HistoryStep, bool)]  %% newest first, with a description and whether it is in effect
    +goto(target, seq, doc: Json) bool
    +position(target) (usize, usize)
    %% coalesce: Chapter 4, 10.2. Consecutive steps with the same coalesce_key (move:<block>, text:<layer>, ...) within 1 second fold into the previous step; a batch is one step
  }
  class Editor {
    +apply_edit(ctx: RenderCtx, session, target: Target, op: EditOp, history, htarget, background: Option~Pixels8~)  %% afterwards updates PhotoStatus from the Layouter's issues (Chapter 4, 12.2); one history step
    +apply_bulk(ctx, session, photos, op: BulkOp, history, htarget, saliency: Option~SaliencyModel~, placer: Option~Placer~)
    +auto_place(ctx, session, photos, saliency: SaliencyModel, placer: Placer)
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
    Template  %% the session's copy (or the template in “edit the template”)
    Photo(index)  %% per-photo adjustments
  }
  class SaliencyModel {
    <<trait>>
    +saliency(image: Image) ProbMap  %% 320x320 (LANCZOS without keeping the aspect ratio), normalized with mean (0.485,0.456,0.406) and std (0.229,0.224,0.225), u2netp (rembg's ONNX; input input.1; the first output min-max scaled to 0..1). The map stays 320x320 and photo coordinates are stretched when reading it
  }
  class Placer {
    <<trait>>
    +place(blocks: [(w, h, vertical, anchor)], prob_map, photo: Size) [Candidate]  %% exhaustive over the candidates (9 points plus 4 vertical positions); ties go to the candidate nearest the original anchor's factors
  }
  class TemplateSnapshot {
    +[Block] blocks  %% the work session's copy with photo.overrides and extra_layers applied, in the form needed for composition (the type is owned by core-render; passed to its Layouter)
    +[AssetRef] assets
  }
  class Inserts {
    +Map~String,Option~String~~ values  %% insertion values such as {handle}. Made from InsertContext and Photo (shot_date). A missing value is None (that line is not drawn)
  }
  class Exporting {
    +export_plan(session, exists: fn(WorkId) bool) [ExportItem]  %% assigns identification numbers to the photos not yet exported per preset; exists is the WorkIndex (regenerated on a clash)
    +presets() [ExportPreset]
    +mark_exported(session, photo, preset, work_id, output_hash)
    +exported(session) [ExportRecord]
    +parallelism(photo_sizes: [(w, h, bytes_per_px)], free_memory: Option~u64~) u32  %% /proc/meminfo (Linux) when absent
    +render_export(ctx: RenderCtx, session, photo, preset, target: Size, ictx: InsertContext, background: Option~Pixels8~) [(RgbaImage, Pos)]
  }
  class ExportItem {
    +u32 photo
    +PresetId preset
    +WorkId work_id
    +Option~WorkId~ duplicate_of  %% the second and later copies of the same SHA-256 (Chapter 3, 9)
    +Option~Size~ target
    +String out_stem  %% for SNS, <original name>_<13 characters>
  }
  class Merge {
    +merge_remote(templates: Templates, sessions: Sessions, remote_templates: [Template], remote_sessions: [Session]) MergeReport  %% adopted, kept, both
  }
  class PreviewFrame {
    +Option~Path~ photo_preview  %% the reduced preview (first time only)
    +Option~RgbaImage~ region  %% beyond the magnification, a full-size crop of the visible area
    +[(BlockId, RgbaImage, Rect)] blocks  %% a transparent image and frame per block (binary as is via tauri::ipc::Response)
    +[Issue] issues
  }
  class ImportTplResult {
    <<enumeration>>
    Imported(Template)
    AlreadyHave  %% same id with the same or older version
    NewVersion(Template)  %% same id with a newer version
    ImportedAsCopy(Template)  %% same id and version with different content, then "(imported)"
    Rejected(Event)
  }
  Template --> Block
  Block --> Layer
  Session --> ExportPreset
  History ..> HistoryTarget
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

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-140|`Templates` (`assets_gc_candidates` is used by backup)|app-client, backup|Chapter 4, 8 and 15.1; Chapter 1, 8.4|
|B-141|`Sessions` (create, open, save, recover, relink, insertions)|app-client, sign|Chapter 4, 11, 12.1, and 15.2|
|B-142|`History`|app-client|Chapter 4, 10|
|B-143|`Editor::auto_place`|app-client|Chapter 4, 7.2 and 12.3|
|B-144|`Editor::preview` (also returns the frames of the other blocks; ui computes the snap guides)|app-client|Chapter 4, 9.4|
|B-145|`Editor::apply_edit`, `apply_bulk`|app-client|Chapter 4, 4.2, 4.3, 3.2, and 10.2|
|B-146|`Exporting::export_plan` (assigns and holds an identification number per `ExportItem`; Chapter 3, 9), `presets`|sign, app-client|Chapter 4, 14.1 and 14.6; Chapter 3, 9|
|B-147|`Exporting::mark_exported`, `exported`|sign|Chapter 3, 9; Chapter 4, 14.6|
|B-148|`Sessions::precheck`|app-client|Chapter 4, 12.2, 14.5, and 16|
|B-149|`Exporting::parallelism`|sign|Chapter 4, 14.4|
|B-150|`Sessions::pin_reference`|app-client|Chapter 5, 4; Chapter 4, 11.2|
|B-151|`Merge::merge_remote`|sync, backup|Chapter 4, 8.2|
|B-152|`Exporting::render_export`|sign|Chapter 4, 14.2|
- The kinds of `EditOp` (select, move, size, rotate, align, copy, paste, layer operations, formatting, numeric entry) and the `coalesce` rules are Chapter 4, 10.2. `BulkOp` is the five of Chapter 4, 12.3.

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`SaliencyModel`|u2netp (ONNX; core-mark's `Onnx::session`)|Replacing the model file (the version is recorded)|Chapter 4, 7.2|
|`Placer`|Exhaustive over the candidates (9 points plus 4 vertical positions), minimum sum of probabilities|Fixed|Chapter 4, 7.2|
|`MergePolicy` (shared with core-store)|The same number takes the newer version or save sequence. If both changed, both are kept|Fixed|Chapter 4, 8.2|

## Data design (records whose form this block holds)
|Record|Form|Fields|Origin|
|---|---|---|---|
|`templates/<number>/template.json` (`nrsd.template/2`)|JSON|The table in Chapter 4, 15.1 (`Template`, `Block`, `Layer`). The enumerated values are also 15.1|Chapter 4, 15.1|
|`templates/<number>/local.json` (`nrsd.template_local/1`)|JSON|`sample_photos{kind → path}`, `last_used_at`, `order` (the reordered position). Not put into the handover file|Chapter 4, 8 and 9.2|
|`templates/<number>/draft.json`|JSON|The draft before confirmation (the same form)|Chapter 4, 8.2|
|`sessions/<number>/work.json` (the header of `nrsd.session/1`)|JSON|The fields of Chapter 4, 15.2 except `photos` and `history`|Chapter 4, 11.3 and 15.2|
|`sessions/<number>/photos/<number>.json` (`nrsd.session_photo/1`)|JSON|The fields of `Photo`|Chapter 4, 11.3|
|`sessions/<number>/history.log`|JSON Lines (one step per line; RFC 6902)|`seq`, `at`, `label`, `forward`, `back`, `coalesce_key`|Chapter 4, 10.3 and 11.3|
|`sessions/<number>/snapshot.json` (`nrsd.session_snapshot/1`)|JSON|Index for the list (can be regenerated)|Chapter 4, 11.3|
|`sessions/<number>/versions/<save sequence>.json`, `lock`|Copies (work.json), the OS lock|Chapter 4, 11.4 and 11.7|Chapter 4, 11.8|
|`sessions/<number>/reference/texts/`|Copies|The pinned text files (Chapter 5, 4)|Chapter 4, 11.8|
|`templates/<number>/versions/<version>.json`|Copies|The older side kept on reconciliation|Chapter 4, 8.2|
|`assets/<SHA-256 hex>` (no extension)|Image and font files|Assets brought in|Chapter 4, 5 and 6.4|
|`.nrsdtpl` (handover)|ZIP|`template.json` and the images of image layers. Limits are Chapter 4, 8.3|Chapter 4, 8.3|
- Thumbnails are made by core-image in `thumbs/`; this block passes the location (Chapter 4, 11.8).
