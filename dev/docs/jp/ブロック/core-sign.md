# core-sign（業務。C2PA署名、時刻証明と ERS、書き出しの流れ、作品データ）

## 受ける節
- [第2章 4.2 原本](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#42-原本)、[4.6 他人の C2PA署名がある画像を書き出す場合](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#46-他人の-c2pa署名がある画像を書き出す場合)
- 第3章：[1 設計上の決定の一覧](../../../../docs/jp/design/03_基本設計書_署名処理.md#1-設計上の決定の一覧)、[2 入力](../../../../docs/jp/design/03_基本設計書_署名処理.md#2-入力)、[3.1 記録する項目](../../../../docs/jp/design/03_基本設計書_署名処理.md#31-記録する項目)、[3.2 記録しない項目](../../../../docs/jp/design/03_基本設計書_署名処理.md#32-記録しない項目)、[3.3 権利表示の言語](../../../../docs/jp/design/03_基本設計書_署名処理.md#33-権利表示の言語)、[3.4 操作の記録](../../../../docs/jp/design/03_基本設計書_署名処理.md#34-操作の記録)、[3.5 時刻証明の置き場](../../../../docs/jp/design/03_基本設計書_署名処理.md#35-時刻証明の置き場)、[3.6 ファイルの権利の記載](../../../../docs/jp/design/03_基本設計書_署名処理.md#36-ファイルの権利の記載iptc-の写真のメタデータ)、[3.7 形式ごとの埋め込み](../../../../docs/jp/design/03_基本設計書_署名処理.md#37-形式ごとの埋め込み)、[3.8 素材のマニフェストの墨消し](../../../../docs/jp/design/03_基本設計書_署名処理.md#38-素材のマニフェストの墨消し)、[4 時刻証明](../../../../docs/jp/design/03_基本設計書_署名処理.md#4-時刻証明)、[5 不可視透かし](../../../../docs/jp/design/03_基本設計書_署名処理.md#5-不可視透かし)、[6 照合用ハッシュ](../../../../docs/jp/design/03_基本設計書_署名処理.md#6-照合用ハッシュ)、[7.1 識別番号](../../../../docs/jp/design/03_基本設計書_署名処理.md#71-識別番号)、[7.2 作品データの項目](../../../../docs/jp/design/03_基本設計書_署名処理.md#72-作品データの項目o-10作品データの記録の形式-の決定)、[8.1 順序](../../../../docs/jp/design/03_基本設計書_署名処理.md#81-順序)、[8.2 系統の差](../../../../docs/jp/design/03_基本設計書_署名処理.md#82-系統の差)、[8.3 原本を変えない](../../../../docs/jp/design/03_基本設計書_署名処理.md#83-原本を変えない)、[8.4 撮影情報の除去](../../../../docs/jp/design/03_基本設計書_署名処理.md#84-撮影情報の除去)、[8.5 受け渡し用の書き出しの品質](../../../../docs/jp/design/03_基本設計書_署名処理.md#85-受け渡し用の書き出しの品質)、[9 一括処理](../../../../docs/jp/design/03_基本設計書_署名処理.md#9-一括処理)、[10.1 名前と構成](../../../../docs/jp/design/03_基本設計書_署名処理.md#101-名前と構成)、[10.2 利用者による確認](../../../../docs/jp/design/03_基本設計書_署名処理.md#102-利用者による確認)、[11 失敗の扱い](../../../../docs/jp/design/03_基本設計書_署名処理.md#11-失敗の扱い)
- 役割と外部の部品：[第11章 7.1](../../../../docs/jp/design/11_基本設計書_開発基盤.md#71-rust-の部品の分け方)

## 依存
- 下：[core-common](core-common.md)、[core-store](core-store.md)（`Chain`、`AtomicFile`、`WorkIndex`、`Space`）、[core-net](core-net.md)（`post_timestamp`、`Scheduler`）、[core-hash](core-hash.md)、[core-image](core-image.md)、[core-identity](core-identity.md)（`current`、`with_signing_key`、`PastRoots`、`Grants::fits`・`is_revoked`、`skeleton`、`expected_notice_code`）、[core-mark](core-mark.md)、[core-render](core-render.md)（`composite`）、[core-rights](core-rights.md)（`EnclosureBuilder::build`、`RightsText::rights_fields`、`EnclosureVerifier::verify`）、[core-work](core-work.md)（`export_plan`、`render_export`、`mark_exported`、`parallelism`）。
- 外部との境界 B-332（TSA。core-net 経由）。
- 承認書の取り消しの確かめ（第2章 5.4「一括の書き出しの開始の時」）は app-client が `Grants::is_revoked` で開始の時に1回行い、本ブロックは写真ごとに `Grants::fits`（期限・範囲。取り消しは見ない。撮影日の無い写真は書き出しの日）だけを確かめる（途中で届いた取り消しは次の書き出しから効く）。
- `InsertContext`（差し込み）は本ブロックが作品の識別番号を足して core-work に渡す。TSA の一覧 `tsa.json` は呼ぶ側が参照情報から渡す（本ブロックは core-ref に依存しない。`TsaEntry` を `TsaCredential` に写す）。権利の記載の値（`RightsFields`）も呼ぶ側が core-rights で1回作って `ExportEnv` に入れる。
- 境界に出る型（`Changed`・`Published`・`Query`・`Inspection`・`WorkView` とその入れ子）は feature `specta` の下で `specta::Type` を derive する（全体実装設計書 第17稿 5。既定は切り、配布物に入らない）。64ビットの欄は core-common の `Num64`、`serde_json::Value` の欄は `Unknown`、識別番号・告知コードは文字に写す。

## クラス図
```mermaid
classDiagram
  class WorkData {
    +WorkId id
    +Stream stream
    +Original original
    +Output output
    +Bytes manifest
    +Rights rights
    +Option~CoRights~ co_rights
    +Signer signer
    +Tsa tsa
    +AppInfo app
    +Rfc3339 created_at
    +ClockStamp clock
    +Option~WorkId~ duplicate_of
    +[Ingredient] ingredients
  }
  class Original {
    +Hash sha256
    +Format format
    +Size px
    +Option~PdqHash~ pdq
    +Path path
    +[OriginalVersion] versions  %% 現像し直し、現像前の RAW
    +Option~Rfc3339~ date_time_original
  }
  class Output {
    +Hash sha256
    +Format format
    +Size px
    +PdqHash pdq
    +IsccCode iscc
    +String file_name
    +String original_name
    +Option~NameFix~ name_fix
    +[Path] locations
  }
  class Tsa {
    +TsaState state  %% Attached | Pending
    +[TsResponse] responses  %% 各項目は tsa_id・gen_time・response_b64・root_sha256（照合に使った根の証明書の SHA-256。第3章 4。古い行には無い）
  }
  class Rights {
    +ScopeId scope_id
    +u32 scope_version
    +Option~[(String, Hash)]~ enclosure_hashes  %% 受け渡し用だけ
    +u32 ref_version
    +[(String, Hash)] text_file_hashes  %% 使った文言のファイル（第5章 4）
  }
  class NrsdRights {
    +WorkId work_id
    +IsccCode iscc
    +Hash original_sha256
    +Size original_px
    +ScopeId scope_id
    +u32 scope_version
    +Option~Hash~ enclosure_sha256
    +Option~String~ co_rights_holder  %% 共同の権利の書面がある時だけ記名
    +Option~Hash~ co_rights_document_sha256  %% 共同の権利の書面のファイルの SHA-256（第2章 5.1）
    +Option~String~ grantor
    +Option~GrantSummary~ grant  %% 承認書の要旨（第2章 5.1）。承認書は素材（inputTo）として添える
    +u32 ref_version
    +[(String, Hash)] text_file_hashes
    +Option~String~ shoot  %% 撮影名（元のファイル名は入れない）
  }
  class ExistingSignature {
    <<enumeration>>
    None
    OwnRoot  %% ①今か過去の個人のルート → 素材として取り込む
    ToolOnly  %% ②カメラ・現像ソフト（身元の記録なし）→ parentOf、墨消し
    KnownParty  %% ③承認書・共同の権利の書面のある相手 → 記名
    Stranger  %% ④関係のない他人の身元 → 処理しない
    Tampered  %% ⑤改ざんの番号 → 処理しない
  }
  class Exporter {
    +export_one(env: ExportEnv, queue: ExportQueue, session: Session, item: ExportItem, planned: PlannedName, scope: PermittedScope, enclosure: Option~Enclosure~) Result~Exported, ExportFailure~  %% Exported は作品データと処理の一覧の知らせ（第3章 2・8.4）。承認書が合わなければ SIG-008（第2章 5.4）  %% 8.1 の段1〜14。失敗は段と事象。session は読むだけ（済みの記録は呼ぶ側が core-work の mark_exported で書く）。写真ごとに並行して呼べる（ExportEnv・ExportQueue は Sync）
    +cleanup_after_crash(queue: ExportQueue) [Path]
  }
  class ExportEnv {
    +Paths paths
    +Chain chain
    +WorkIndex work_index
    +IdentityStore identity
    +Keystore keystore
    +Watermark watermark
    +ColorEngine color
    +Fonts fonts
    +KeepFields keep
    +Option~Http~ http
    +[TsaCredential] tsa_set  %% tsa.json の行を呼ぶ側が写す（id・url・roots・order・auth・retired）
    +Timestamps timestamps  %% 時計を持つ時刻証明の口
    +Uuid batch_id  %% 一括処理の ID（書き出しの1回ごと。作品の連鎖の名前。第1章 8.3）
    +Option~RightsFields~ rights_fields  %% core-rights で呼ぶ側が1回作る
    +[Hash] known_roots  %% 承認書・共同の権利の書面の発行者の個人のルート
  }
  class ExportQueue {
    +[QueueItem] items  %% session、preset、batch_id
    +[Path] temps  %% 一時の名前（作る前に書く）
    +new(paths, schema) ExportQueue  %% 記録の書き口（B-024）
    +push(session, preset, batch_id)
    +pop_next() Option~QueueItem~
    +add_temp(path)
    +remove_temp(path)
  }
  class Inspector {
    +inspect(path, identity: Option~IdentityStore~, watermark: Option~Watermark~, known_roots: [Hash], own_handle: Option~String~) Inspection  %% 検証の番号、署名者、期待される告知コード、自分のルートか、素材、透かし、PDQ
    +status_word_key(code) String
    +verify_readback(temp_path, expected: WorkData, watermark: Watermark) Result  %% SIG-006（引数に通らなかった確かめの名）
  }
  class Inspection {
    +ExistingSignature existing  %% 第3章 2 の表の①〜⑤（outsideValidity は止めずに印）
    +[StatusCode] validation_codes
    +Map status_words  %% 番号→言葉の鍵（第3章 10.2）
    +Option~String~ own_grant  %% 手元の承認書による出力ならその番号
    +bool own_grant_revoked  %% その承認書が取り消し済み（第13章 H-23）
    +Option~SignerInfo~ signer
    +Option~NoticeCode~ expected_notice_code
    +Option~Period~ own_root
    +[IngredientInfo] ingredients
    +Option~WorkId~ watermark_id
    +Option~PdqHash~ pdq
    +Option~u8~ pdq_quality  %% PDQ の画質の点（手がかりが第3章 6 の50未満の決まりに使う）
    +bool similar_handle  %% UTS #39 skeleton の一致
  }
  class Timestamps {
    +new(paths, clock: Clock, schema) Timestamps  %% ers.json・chain-heads.json は記録の書き口（B-024）
    +timestamp(http, message, tsa_set: [TsaCredential]) [TsResponse]  %% order の先頭3つに並行。確かめに通った応答。無ければ TSA-001。応答の全部を時計に（第1章 10.7）
    +attach_pending_timestamps(http, targets: [PendingTarget], tsa_set, on_attached) AttachReport
    +timestamp_chain_head(http, tsa_set) ChainHeads  %% chain-heads.json を書き、根の時刻証明を ERS の新しい連なりに
    +ers_update(http, tsa_set, today) u32  %% 期限の1年前を過ぎた連なりに更新の ATS
    +ers_for(leaf: Hash) Option~Der~  %% その葉を含む連なりの EvidenceRecord
    +verify_record(record: Der, leaf, roots_pem) [TsInfo]
  }
  class TsaStrategy {
    <<trait>>
    +pick(tsa_set) [TsaCredential]  %% retired の行は選ばない（検証の roots には残す。第3章 4）
  }
  class Rfc3161 {
    <<module>>
    +request(message, nonce) Der  %% SHA-256、certReq 真
    +verify(response: Der, message, nonce: Option, roots_pem) TsInfo  %% der・x509-cert・spki。SignedData の形も自前
    +verify_token(token: ContentInfo, message, nonce, roots_pem) TsInfo
  }
  class Ers {
    <<module>>
    +archive_timestamp(leaves, leaf, token: Der) ArchiveTimeStamp  %% RFC 4998（部分木つき）
    +renewal(prev: ArchiveTimeStamp, token: Der) ArchiveTimeStamp
    +record(chains) EvidenceRecord
    +verify_chain(chain, leaf, roots_pem) [TsInfo]
  }
  class ManifestBuilder {
    +build(input: ManifestInput) Builder  %% 3.1 のアサーション、3.4 の操作（allActionsIncluded 真）、3.8 の墨消し、claim_generator、title は可搬の名前。cawg.identity は NrsdSigner の dynamic_assertions（撮影者 cawg.creator、コスプレイヤー jp.nrsd.subject、承認を受けた者 cawg.publisher）
    +sign_with_timestamp(builder, signer: NrsdSigner, format, bytes) (output, manifest)  %% c2pa の Signer の send_timestamp_request に Rfc3161 を渡す（3.5 の sigTst2）
    +redaction_uris(original) [String]
  }
  class Works {
    +works(query: Query) [WorkView]  %% 識別番号・原本の SHA-256・撮影名・期間
    +work(id) WorkData
    +summaries(query: Query) [WorkSummary]  %% 一覧の要約（索引の写しから。撮影名は訂正の後）
    +match_keys() [MatchKey]  %% 照合の候補の値（要約から。core-case の照合）
    +errata_keys() [ErrataKey]  %% 訂正版の判定の値（要約から。app-client の訂正版の列挙）
    +is_output_location(dir) bool  %% 記録した出力の場所か（訂正の行で足した場所も）
    +correct(id, changed: [Changed], app_version)  %% kind: correction の行
    +record_timestamps(id, responses: [TsResponse])  %% kind: timestamp の行
    +pending() [(id, output_sha256)]
    +record_published(id, published: Published)
    +link_original(id, path) Result
    +pending_timestamps_count() u32
    +verify_originals(own, now) [OriginalIssue]  %% 自分の端末が記録した原本だけ（第2章 4.2。決め50）
    +original_issues(own) [OriginalIssue]  %% 端末の記録から（G-12 の印）
    +own_original_files(own) [OriginalFile]  %% 要約から（控え）
    +link_original(id, path)  %% SHA-256 が合えば原本の新しい版として記録
    +paired_raw(photo) Option~Path~  %% 同じ基底の名前の RAW（第2章 4.2）
    +missing_originals(own) [OriginalFile]  %% 端末の記録で問題のある原本（決め51）
    +find_originals(dir, wanted, cancel) [Path]  %% 大きさで絞って SHA-256 で合わせる（決め51）
  }
  class OriginalIssue {
    +WorkId work_id
    +IssueKind kind  %% Missing | Changed（SHA-256 が違う）| Unreadable
    +Path recorded_path
  }
  class Naming {
    +plan_names(out_root, session, items, date, sanitizer: NameSanitizer) [PlannedName]  %% 10.1、3つの OS の検査、連番、一時の名前。フォルダーの衝突は _2、_3。入れ子のフォルダーは呼ぶ側が out_root で分ける（第3章 9）
    +write_index(folder, rows) Path  %% 00_INDEX.txt（3言語の見出し。連番・識別番号・元の名前・撮影名）
  }
  class NameSanitizer {
    <<trait>>
    +fix(path) (Path, Option~NameFix~)
  }
  class SizeFitter {
    <<trait>>
    +fit(image, format, settings, max_bytes, quality_floor, tiff) Fitted  %% 5MB 超は品質を2ずつ、下限80。下限でも超えれば INP-018 の印
  }
  Exporter --> WorkData
  Exporter ..> ManifestBuilder
  Exporter ..> Timestamps
  Exporter ..> Naming
  Exporter ..> Inspector
  Exporter ..> SizeFitter
  Exporter --> ExportQueue
  Timestamps ..> Rfc3161
  Timestamps ..> Ers
  Timestamps ..> TsaStrategy
  Naming ..> NameSanitizer
  Works --> WorkData
  WorkData --> Original
  WorkData --> Output
  WorkData --> Tsa
  WorkData --> Rights
  ManifestBuilder --> NrsdRights
  Inspection --> ExistingSignature
  Inspector --> Inspection
```

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-160|`Inspector::inspect`|app-client・case|第3章 10.2、第2章 4.6|
|B-161|`Exporter::export_one`（`session` は読むだけ。写真ごとに並行して呼べる）|app-client|第3章 8.1、7.2|
|B-162|`Timestamps::timestamp`（`tsa_set` は呼ぶ側が参照情報から）|case|第3章 4、第1章 10.7|
|B-163|`Timestamps::attach_pending_timestamps(targets, tsa_set)`（作品データの保留と、事件の状況の追記の保留。対象は呼ぶ側が `Works`・core-case の `Cases` から集めて渡す）|app-client|第3章 4、第6章 3.2|
|B-164|`Timestamps::timestamp_chain_head`、`ers_update`|app-client|第3章 4|
|B-165|`Timestamps::ers_for`|case|第3章 4|
|B-166|`Inspector::status_word_key`|app-client|第3章 10.2|
|B-167|`Works`（検索・詳細・訂正・元の投稿・原本の結び付け・保留の数、一覧の要約 `summaries`。索引の畳み方 `WorkSummaryFold`。2026-12-11。全部の作品について問う道の値 `match_keys`・`errata_keys`・`is_output_location` と、作品について問う口 `WorkSource`（照合の値と1件の引き。core-case が受ける）。2026-12-11）|app-client・backup・case|第3章 7.2、第2章 4.2|
|B-168|`Exporter::cleanup_after_crash`|app-client|第3章 9|
|B-169|`Works::verify_originals`、`link_original`、`missing_originals`、`find_originals`|app-client・case・backup|第2章 4.2|

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`TsaStrategy`|`tsa.json` の順に3つへ並行、最初の1つを `sigTst2`、残りを作品データ|`tsa.json` の順|第3章 4|
|`NameSanitizer`|3つの OS の上限・予約語・NFC/NFD の衝突|固定|第3章 10.1|
|`SizeFitter`|品質を2ずつ下げる（下限80）|初期値の定数|第4章 14.1|

## データ設計（このブロックが形を持つ記録と出力）
|記録|形|欄|由来|
|---|---|---|---|
|`works/<年>/<一括処理の番号>.jsonl`＋`.sig`（`nrsd.work/1`。連鎖）。後から足す行は端末ごとの追記の連鎖（第3章 7.2）|JSON Lines|第3章 7.2 の表（`WorkData`。行は `kind` で分ける：`work`・`correction`・`published`・`timestamp`（保留の後付け）・`original_version`）|第3章 7.2|
|`state/export-queue.json`（`nrsd.export_queue/1`）|JSON|`items[]`（`session`、`preset`、`batch_id`（再開で同じ一括処理の ID））、`temps[]`（一時の名前の絶対パス）|第3章 9|
|`state/ers.json`（`nrsd.ers/1`）|JSON|`chains[].ats[]`（`der_b64`、`leaves_hex`、`tsa_id`、`gen_time`、`tsa_not_after`）、`next_renewal`|第3章 4|
|`chain-heads.json`（`nrsd.chain_heads/1`）|JSON|`at`、`heads[]`（`stream`、`seq`、`last_bytes_sha256`）。葉は `last_bytes_sha256` の SHA-256|第3章 4、第8章 2.1|
|出力：受け渡し用のフォルダー|`<日付>_<撮影名>_delivery/`：画像（`<撮影名>-<連番>-<識別番号>.<拡張子>`）、同封文書（core-rights）、`00_INDEX.txt`|第3章 10.1|第3章 10.1|
|出力：SNS 用のフォルダー|`<日付>_<撮影名>_sns/<型>/<元の名前>_<識別番号>.<拡張子>`|第3章 10.1|第3章 10.1|
|マニフェスト（出力の中）|JUMBF（c2pa）|第3章 3.1 のアサーション、3.4 の操作、`sigTst2` の時刻証明|第3章 3|
- `app` 欄に残す算法の記録：透かしの variant とモデルの版（core-mark の `model_info`）、色の変換の部品と版、PDQ のしきい値（第3章 7.2）。
