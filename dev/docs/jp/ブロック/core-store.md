# core-store（基盤）

## 受ける節
- [第1章 8.1 データの一覧](../../../../docs/jp/design/01_基本設計書_全体構成.md#81-データの一覧)、[8.3 形式と版](../../../../docs/jp/design/01_基本設計書_全体構成.md#83-形式と版)、[8.4 保持と削除](../../../../docs/jp/design/01_基本設計書_全体構成.md#84-保持と削除)、[9.1 OS ごとの置き場所](../../../../docs/jp/design/01_基本設計書_全体構成.md#91-os-ごとの置き場所)、[10.1 データのモデル](../../../../docs/jp/design/01_基本設計書_全体構成.md#101-データのモデル)、[10.2 保存](../../../../docs/jp/design/01_基本設計書_全体構成.md#102-保存)、[10.8 言語と国](../../../../docs/jp/design/01_基本設計書_全体構成.md#108-言語と国)、[10.9 版の互換性](../../../../docs/jp/design/01_基本設計書_全体構成.md#109-版の互換性)
- [第8章 2.1 配置](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#21-配置)、[2.2 端末の外に出ないこと](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#22-端末の外に出ないこと)、[4 完全性](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#4-完全性)、[6.1 端末の容量の目安](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#61-端末の容量の目安)
- [第9章 4.4 記録の形式の移行](../../../../docs/jp/design/09_基本設計書_配布と更新.md#44-記録の形式の移行)、[第10章 10 設定](../../../../docs/jp/design/10_基本設計書_画面とデザイン.md#10-設定)
- 役割と外部の部品：[第11章 7.1](../../../../docs/jp/design/11_基本設計書_開発基盤.md#71-rust-の部品の分け方)

## 依存
- 下：[core-common](core-common.md)（置き換え B-017、SHA-256 と16進 B-003、時計 B-006、エラー番号）。
- 依存の逆転：`RecordSigner` を本ブロックが定義し、core-identity が実装して渡す（署名・自分のルート・端末の番号）。記録の移行の関数も同じ形で、本文を定めるブロックが `Schema::register_migration` で登録し、本ブロックは版の順に呼ぶだけ（第9章 4.4。2026-10-11）。逆向きに、core-common が定義する記録の検証の受け口 `RecordCheck`（B-018）を本ブロックの `Schema` が実装する（2026-12-09）。

## クラス図
```mermaid
classDiagram
  class Paths {
    +data_dir() Path
    +cache_dir() Path
    +log_dir() Path
    +state_dir() Path  %% data の下の state/
    +ensure_layout()  %% 第8章 2.1 のフォルダーを作る
  }
  class AtomicFile {
    <<module>>
    +rename_final(temp, final) Result  %% 既にあれば STO-011。OS の上書きしない置き換え（Linux は RENAME_NOREPLACE、macOS は RENAME_EXCL、使えなければ hard link、Windows は REPLACE_EXISTING 無しの MoveFileExW と WRITE_THROUGH。core-common B-017）
  }
  class Jcs {
    <<module>>
    +canonicalize(json) Bytes  %% RFC 8785。部品（serde_json_canonicalizer）
    +canonicalize_ref(json) Bytes  %% 自前の最小の実装。CI で両者の一致と RFC の試験ベクトル
  }
  class Minisign {
    +PublicKey::parse(text) PublicKey  %% tauri の pubkey と同じ形（ファイルの全文の base64）
    +SignatureBox::parse(text) SignatureBox  %% Ed（生）と ED（BLAKE2b-512 の前ハッシュ）
    +verify(pk, sig, content) Result  %% 鍵の番号・本文・trusted comment の3つ（UPD-003）
    +sign(secret, key_id, content, trusted_comment) String  %% app-operator と試験
  }
  class Jws {
    +Header protected  %% alg: ES256、x5c（署名用と個人のルート）、sigT（JAdES）
    +Bytes signature  %% detached。本文は JCS の出力
    +x5c_der(jws) [Cert]  %% 見出しの証明書の連なり
    +spki_der_of(cert) Bytes  %% 証明書の公開鍵（告知コードの元）
    +cert_signed_by(cert, issuer) bool  %% 署名用が個人のルートから発行されたか
  }
  class RecordSigner {
    <<trait>>
    +sign(bytes) Jws
    +own_roots() [Cert]
    +device_id() DeviceId
  }
  class ChainRead {
    +[Row] rows
    +Option~u64~ broken_after  %% 「連鎖が切れた」印（prev が合わない、または隔離した最初の行の seq。以後の行も読める）
    +bool newer  %% 自分より新しい版の本文の行がある（確かめずに残す。その stream には足さない）
  }
  class Chain {
    +with_clock(paths, signer, schema, clock: ClockSource) Chain
    +append(stream, body: Json) Row  %% 移行の失敗の後は断る（STO-013）。時計の番号を残せなければ書かない
    +read(stream) ChainRead  %% 古い版の本文は登録の移行で読む時に直し、最新の形で確かめる（合わなければ隔離）
    +head(stream) Hash
    +verify(stream) ChainReport  %% 起動の時は先端から（第8章 4。Startup の中で検証済みの行から先だけ）。隔離は署名・形の不正だけ、prev の不一致は印
    +read_merged(streams: [stream]) MergedRead  %% 別の端末の写しを含む複数の連鎖を時計と単調な番号で1本に。並べた行と「切れた」印の有無（事件の状況の行。core-case）
    +all_streams() [stream]
    +inspect(stream) ChainReport  %% 隔離せず報告だけ（取り込みの一時の場所で）
    +snapshot_stream(stream, into) [SnapFile]  %% B-035。組を stream の鍵の下で写す
    +own_tip(device) Option~OwnTip~  %% その端末の行で単調な番号（clock.mono）が最大の行（app-client が Clock::raise_floor へ）
    +quarantine(stream, seq)
    +merge_rows(stream, rows: [Row]) MergeReport  %% 別の端末の行はその端末の stream へ。先端に続かない行は足さない
    +sign_embedded(json) Json
    +verify_embedded(json) EmbeddedSigner
  }
  class ClockSource {
    <<enum>>
    Shared(Arc~Clock~)  %% App ごとに1つの時計（core-common B-006）
    Own(Clock)  %% 試験と道具
  }
  class OwnTip {
    +u64 mono  %% 端末ごとの単調な番号（行の seq は stream の中の番号で別物）
    +Rfc3339 wall
  }
  class Row {
    +Hash prev
    +u64 seq
    +DeviceId device
    +ClockStamp clock  %% core-common B-006
    +Json body
    +Jws sig
    +stored_bytes() Bytes  %% 保存したバイト列（同期で送る）
  }
  class Head {
    +u64 seq
    +Hash last_bytes_sha256
    +Jws sig
  }
  class EmbeddedSigner {
    +Cert signer_root
    +NoticeCode notice_code
  }
  class MergeReport {
    +u32 added
    +[Conflict] conflicts
  }
  class MergePolicy {
    <<trait>>
    +resolve(local: Row, remote: Row) Resolution
  }
  class Schema {
    +read_record(path, name) Option~RecordRead~  %% 記録の読み口（全体実装設計書 4.2）。古い版は記憶の上で最新へ、読めない物は .bad へ退けて STO-002
    +write_record(path, schema_id, json) Result  %% 記録の書き口。最新の版だけ、形の検証、新しい版の上には書かない（STO-005）、移行の失敗の後は断る
    +RecordCheck  %% core-common B-018 の実装（形の確かめ・最新の版・書いてよいか）
    +version_of(json) Version
    +register_migration(name, from, to, f)  %% 持ち主が登録（第9章 4.4）
    +missing_migrations() [(name, from)]  %% 最新まで届かない古い版。app-client の試験が空を見る
    +migrate_all(paths, app_version) MigrationReport  %% 第9章 4.4：途中で落ちた写しを戻す → 登録の漏れの確かめ → 古い版の形の確かめ（合わない物は .bad へ） → 空き → 1回ごとの写し → 移行 → 検証 → 済みの印と state/last-version。失敗はその回の写しだけ戻し、以後は読み取り専用
    +schema_json(schema_id) bytes
    +list() [SchemaId]
  }
  class RecordRead {
    +Json value
    +u32 from  %% 読んだ時の版
    +bool newer  %% 自分より新しい版。読むだけ
  }
  class SettingEntry {
    +Value value
    +Rfc3339 updated_at
    +DeviceId device
  }
  class Settings {
    +get(key) Value
    +set(key, value)  %% updated_at と device を付けて保存
    +all() Map  %% 保存された項目の全部（控え・同期・設定の画面）
    +is_device_scoped(key) bool  %% device. の接頭辞
    +merge_remote(entries: [SettingEntry])  %% 端末に依らない項目は新しい方（第10章 10）
    +adopt_remote(entries: [SettingEntry])  %% 端末に依らない項目を相手の物に（控えの新しい端末・置き換えの取り込み）
    +KEYS [key]  %% defaults の表の鍵の全部
    +default_for(key) Value  %% 第10章 10 の表の固定の既定
  }
  class RunMarker {
    +start()
    +clean_exit()
    +last_exit_was_clean() bool
  }
  class SafeArchive {
    +zip_write(entries, limits) Path
    +zip_write_paths(files, limits) Path  %% 記憶に載せずファイルから流し込む
    +zip_read(path, limits) [Entry]
    +zip_entries(reader: Read+Seek, limits, f)  %% 流しの口。項目を1つずつ f へ（記憶に載せない）
  }
  class Snapshot {
    <<module>>
    +take(chain, into, want, append_only) Snapshot  %% B-035。先端の一覧 → 連鎖の組 → ほか。固い結び、無理なら写し。追記の記録は最後の改行まで
    +[SnapFile] files  %% rel, path, size, mtime_ns, linked
  }
  class ZipLimits {
    +u32 max_entries
    +u64 max_total_bytes
  }
  class Retention {
    +sweep() [Removed]  %% 起動の時：ログ90日、落ちた時の報告10件・30日、縮小の画像1GB超、移行の写し（済みの印から30日。印の無い物は消さない）、残った一時のファイル（~$*.tmp。sessions/ と出力フォルダーは対象外）
    +sweep_assets(unreferenced: [Hash]) [Removed]  %% 控えのまとめ直しの時だけ（第1章 8.4）。候補は core-backup が core-work から集める
  }
  class WorkIndex {
    +open(chain) WorkIndex  %% 記憶は最初に使う時に写しを読み、大きさの変わった stream を連鎖から畳み込む
    +add(entry)  %% 作品データを追記した後に core-sign が呼ぶ。記憶だけを変える
    +lookup(work_id) Location  %% 行は連鎖の行の seq
    +lookup_by_hash(sha256) [WorkId]
    +lookup_by_text_hash(sha256) [WorkId]  %% 使った文言のファイルから（訂正版の列挙。第5章 2.4）
    +flush()  %% 足した stream を連鎖から読み直して写しを書く（書き出しの一括の終わりに app-client）
    +invalidate()  %% 記憶を捨てる（復元の後と、同期で行を受けた後に app-client）
    +verify() IndexReport  %% 全件の検証の時に連鎖と照らす（全体実装設計書 4.1）。連鎖を読む間は鎖を持たない
    +rebuild() u64
  }
  class SessionLock {
    +acquire(dir) Lock  %% 落とすと OS が解く（第1章 10.2。is_stale は持たない）
  }
  class Space {
    <<module>>
    +free_space(path) u64
    +low(paths) Option~u64~  %% 第8章 6.1 の空き1GB を下回れば空きのバイト数（知らせは app-client）
  }
  class Startup {
    <<module>>
    +verify_all_on_startup(paths, chain, index) StartupReport  %% index は呼び手の索引（控えの確かめは一時の写しの物）。先端から。state/last-verify に日時を置き、1日1回まで。全件の時は WorkIndex::verify も（第8章 4。2026-10-11）
  }
  Chain --> Row
  Chain --> Head
  Chain --> ChainRead
  Chain --> ClockSource
  Chain --> OwnTip
  Chain ..> RecordSigner
  Chain ..> Jcs
  Chain ..> Jws
  Chain ..> MergePolicy
  Chain ..> Schema
  Schema --> RecordRead
  Settings --> SettingEntry
  Settings ..> Schema
  WorkIndex --> Chain
  Startup ..> Chain
  Startup ..> WorkIndex
  Retention ..> Paths
  SafeArchive ..> ZipLimits
  Snapshot ..> Chain
```

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-020|`Paths`|書き手の全部、app-client|第1章 9.1、第8章 2.1|
|B-021|`AtomicFile::rename_final`（出力の確定。既にあれば上書きしない。2026-12-09）。記録を検証せずに置き換える `atomic_write` は橋から外した：記録は B-024 の書き口、記録でないファイルは core-common の B-017。2026-12-10 に最後の呼び手（app-operator・sync）を移して消した|sign|第1章 10.2|
|B-022|`Chain`（追記・読み・検証・先端・隔離・揃え・JSON の中の署名、全 stream の列挙 `all_streams`、その端末の最後の行 `own_tip`、隔離しない確かめ `inspect`、流れの組を錠の下で最後の改行まで写す `copy_stream`（証拠一式。2026-12-11）。時計は `ClockSource` で受ける）|sign・case・identity・sync・backup・rights、app-client（`own_tip` を `Clock::raise_floor` へ）|第1章 8.3、10.2、10.7、第8章 4、第2章 DD-2-10|
|B-023|`RecordSigner`（定義。実装は core-identity）|identity|第1章 8.3|
|B-024|`Schema`（記録の読み口・書き口 `read_record`・`write_record`、移行の登録と実行、`RecordCheck` の実装）|記録の読み手と書き手の全部、app-client（登録と `migrate_all`）|第1章 8.3、10.9、第9章 4.4、全体実装設計書 4.2・4.3|
|B-025|`Settings`（`defaults` の鍵と既定を含む。相手の設定は `merge_remote`（同期・同じルートの控え）と `adopt_remote`（新しい端末・置き換えの控え））|読み手の全部|第10章 10、第1章 10.8|
|B-026|`RunMarker`|app-client|第8章 2.1|
|B-027|`SafeArchive`（流しの口 `zip_entries` は backup が age の流しの中の ZIP を読むのに使う）|work・backup・case・sync・ref・app-client|第1章 10.2|
|B-028|`Retention::sweep`（起動の時。残った一時のファイルの掃除もこの中）、`sweep_assets(unreferenced)`（控えのまとめ直しの時。候補は core-backup が core-work の `assets_gc_candidates` から渡す）|app-client・backup|第1章 8.4、第8章 6.1|
|B-033|`Jcs`、`Jws`（記録の電子署名の形。承認書の `signatures`・WACZ の署名も同じ形。証明書の補助 `x5c_der`・`spki_der_of`・`cert_signed_by`。個人のルートを鍵で見る `root_fingerprint`・`same_root`。作り直しの宣言の確かめとたどり `transition`（`open`・`follow`・`transition_path`、上限16）。2026-12-10）|identity・case・sign・rights・sync・backup、app-client|第1章 8.3、第2章 2.4・3.6|
|B-034|`Minisign`（更新の電子署名の形。検証は app-client、署名は app-operator）|app-client・app-operator|第9章 4.1・4.3、DD-9-4|
|B-035|`snapshot::take`、`Chain::snapshot_stream`（控えの時点を揃える写し。写しの置き場を作るのも消すのも呼ぶ側）|backup|第8章 5.2|
|B-029|`WorkIndex`（`open_with(chain, fold)`：作品の行の意味は畳み方 `WorkFold` で受ける（core-sign の `WorkSummaryFold`。2026-12-11）、`apply` で追記を当て、`summaries` で一覧の要約を引く。`open(chain)` は何も取らない既定。`flush`・`invalidate` を呼ぶのは app-client）|case・sign、app-client（`lookup_by_text_hash` は訂正版の列挙で使う側。今は呼び手が無く、app-client・core-case の監査で確かめる）|第8章 2.1、第5章 2.4|
|B-030|`SessionLock`|work|第1章 10.2|
|B-031|`Space::free_space`、`Space::low`（第8章 6.1 の空きのしきい値と判定はここ。知らせは app-client）|backup、app-client|第8章 6.1|
|B-032|`Startup::verify_all_on_startup(paths, chain, index)`（戻りは `StartupReport { chains: ChainReport, index: Option<IndexReport> }`。索引の照合は全件の時だけ）|app-client、backup（控えの確かめ）|第8章 4|
- `verify_embedded` が返すルートと告知コードを誰のものと見るかは使う側（core-identity B-085・B-089）。

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`MergePolicy`|第1章 8.3 の揃えの規則|固定|第1章 8.3|

## データ設計（このブロックが形を持つ記録）
- 置き場と書き手は第8章 2.1 の表、`schema` の名前と JSON Schema の置き場は第1章 8.3。他のブロックが本文を定義する記録は、そのブロックの頁。

|記録|形|欄|由来|
|---|---|---|---|
|連鎖の行（全 `.jsonl`）|JSON Lines。1行 = `Row`|`prev`、`seq`、`device`、`clock`（core-common の `ClockStamp`。時刻証明は本文か `timestamped` の行）、本文、`sig`|第1章 8.3、10.7|
|先端の記録 `<stream>.sig`|JSON|`seq`、`sha256`、`sig`（`Head`）|第1章 8.3|
|隔離 `<stream>/quarantine/`|元の行のまま|—|第1章 8.3|
|衝突 `<stream>/conflict/`|揃えで `device`・`seq` が同じで中身が違った行のまま|—|第1章 8.3「両方を残して違いを示す」|
|`settings.json`（`nrsd.settings/1`）|JSON|第10章 10 の表の `区分.項目` → `{value, updated_at, device}`。端末ごとの項目は `device.` の接頭辞|第10章 10|
|`works/index.json`（`nrsd.work_index/1`）|JSON|`by_work_id{識別番号 → file, line（seq）}`、`by_sha256{ハッシュ → [識別番号]}`、`by_text_sha256{文言のファイルのハッシュ → [識別番号]}`、`streams{stream → 畳み込んだ時点の .jsonl の大きさ}`、`summaries{stream → [seq と一覧の要約]}`、`summary_fold`（畳み方の名と版）|第8章 2.1|
|`state/running`、`state/seq`、`state/last-verify.json`（`nrsd.last_verify/1`）|印、整数、JSON（全件の検証の日時と stream ごとの検証済みの行）|`seq` は core-common の `Clock::monotonic_seq` が書く（置き場は app-client が `Clock::open(state_dir, ..)` で渡す。時計は App ごとに1つ）|第8章 2.1|
|`state/last-version`|文字列|移行を終えた最後のアプリの版（写しの名前の `<元の版>`）|第9章 4.4|
|`migration-backup/<元の版>/`|1回の移行の元のファイルの写し（data からの相対のパスのまま）と済みの印 `done`|印の無い物は途中で落ちた移行（次の起動で元に戻す）|第9章 4.4|
|`<記録の名前>.bad`|読めなかった記録のまま（同じフォルダー。重なれば `.bad.2`…）|—|全体実装設計書 4.2|
|`state/` の他のファイル|JSON・印|欄は持ち主の頁（common・net・sign・app-client）|第8章 2.1|
- 上限の初期値は第1章 8.4 と第8章 6.1。
- 作業の版の控え（5つを超えた古いもの。第1章 8.4、第4章 11.4）は `sessions/` の中の事柄なので core-work の `Sessions` が消す。本ブロックの `sweep` は `sessions/` に触れない。
