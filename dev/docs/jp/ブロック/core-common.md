# core-common（基盤）

## 受ける節
- [第1章 8.2 識別子の体系](../../../../docs/jp/design/01_基本設計書_全体構成.md#82-識別子の体系)、[8.6 多言語のファイル名と文字](../../../../docs/jp/design/01_基本設計書_全体構成.md#86-多言語のファイル名と文字)、[10.2 保存](../../../../docs/jp/design/01_基本設計書_全体構成.md#102-保存) の1〜4（置き換えの手順。10.2 の他は core-store）、[10.3 エラー](../../../../docs/jp/design/01_基本設計書_全体構成.md#103-エラー)、[10.4 操作の記録（ログ）](../../../../docs/jp/design/01_基本設計書_全体構成.md#104-操作の記録ログ)、[10.5 並行処理](../../../../docs/jp/design/01_基本設計書_全体構成.md#105-並行処理)、[10.7 時刻](../../../../docs/jp/design/01_基本設計書_全体構成.md#107-時刻)、[10.10 URL と QR の形](../../../../docs/jp/design/01_基本設計書_全体構成.md#1010-url-と-qr-の形)
- [第2章 2.4 告知コードの作り方](../../../../docs/jp/design/02_基本設計書_署名の情報と照合.md#24-告知コードの作り方)
- 役割と外部の部品：[第11章 7.1](../../../../docs/jp/design/11_基本設計書_開発基盤.md#71-rust-の部品の分け方)

## 依存
- 下：なし。上：全ブロックが依存する。tauri に依存しない。

## クラス図
```mermaid
classDiagram
  class WorkId {
    +u64 bits61
    +from_bits(u64) WorkId
    +parse(text) Result~WorkId, Event~  %% 形と検査の誤りは正常系（INP）
    +display() String  %% 5-5-3 の13文字。CRC-4 を下位に
    +to_bits() u64
  }
  class NoticeCode {
    +from_spki_der(bytes) NoticeCode  %% 第2章 2.4
    +parse(text) Result~NoticeCode, Event~
    +display() String  %% NRSD-XXXXX-XXXXX-XXXXX-XXXXX
  }
  class DeviceId {
    +from_pubkey(Ed25519) DeviceId  %% SHA-256 の先頭40ビット、Base32 8文字
    +display() String  %% 読む側は WorkId と同じ形の parse（INP-004）
  }
  class Base32 {
    <<module>>
    +encode(bits) String
    +decode(text) Result~bits, Event~  %% I・L→1、O→0、小文字→大文字
  }
  class Crc4 {
    <<module>>
    +check61(bits61) u4  %% 第1章 8.2 の CRC-4（反転なし）。reveng の CRC-4/G-704 とは別の物
  }
  class Category {
    <<enumeration>>
    IMG SIG TSA NET STO REF UPD CAS BAK INP SYN AUT
  }
  class Event {
    +Category category
    +u16 number  %% 正常系の事象（台帳の「正常系」の行）
    +Vec~Arg~ args  %% 文言の差し込みの値。文は画面が当てる
    +key() String  %% err.NNN.what / .safe / .next
  }
  class Fault {
    +Category category
    +u16 number  %% 異常検出（台帳の「異常検出」の行。未登録は NNN-000 と検出した場所）
    +String detail  %% 記録にだけ書く
    +raise() Fault  %% 記録に書き、CrashReport::request（子プロセスに minidump を頼む）。原本と記録を守る側に倒すのは呼ぶ側
  }
  class ClockStamp {
    +Rfc3339 wall
    +Option~Duration~ skew
    +u64 mono
    +bool estimated
    +bool jumped  %% 「時計が変わった」印
    +estimated_at() Option~Rfc3339~  %% 壁の時計＋学んだずれ（第1章 10.7 の推定の時刻。画面の印は ui）
  }
  class Clock {
    +open(state_dir, check: RecordCheck, mono: MonotonicSource) Clock  %% App ごとに1つ（Arc）。app-client が開き、身元・連鎖・時刻証明・起動に同じ1つを配る。プロセスの global は持たない
    +report() InitReport  %% 知らない新しい版の clock.json なら知らせ、app-client が更新を促す（第1章 8.3）。移行の済んでいない古い版も知らせる
    +migrate_clock_1_to_2(json) Result~Json, Event~  %% 移行の関数（純粋。第9章 4.4 の登録で使う）
    +now_utc() Rfc3339
    +now() Rfc3339  %% 壁＋試験の進み。全 crate の now() はこれを読む（第17稿 2.5）
    +advance_for_test(by)  %% feature test-support の下だけ。24時間の判定や期限の知らせを進める
    +now_estimated() Estimated  %% ずれで補正。印つき
    +stamp() Result~ClockStamp, Event~  %% 記録の行に入れる値（core-store の Row、第6章 2.4 の clock）。番号を残せなければ Event で、呼び手は行を書かない
    +record_round(round: Round)  %% 1回の時刻証明の応答の全部。core-sign が渡す。直近10回を state/clock.json
    +raise_floor(seq, last_wall)  %% 毎回の起動で、連鎖に行を書く前に app-client が連鎖の最大から渡す（state/ は控えに含まれない）
    +monotonic_seq() Result~u64, Event~  %% state/seq に残せなければ Event。呼び手はその行を書かない
    +detect_jump() Option~Jump~  %% 休止を含む単調な時計と比べた巻き戻り・飛び
    -check_wall() Option~WallAnomaly~  %% stamp の中で。ビルドの日時より前、前回の記録（raise_floor で受けた連鎖の最新）より前
  }
  class Round {
    +Rfc3339 requested_at
    +Rfc3339 received_at
    +[TsaTime] responses  %% tsa、gen_time、accuracy（無ければ1秒。RFC 3628）
  }
  class SkewEstimator {
    <<trait>>
    +estimate(round: Round) Option~Duration~  %% 外れを捨てた残りの genTime の中央値 − 要求の時刻
  }
  class RecordCheck {
    <<trait>>
    +validate(schema_id, json) Result~(), Event~  %% 第1章 8.3。core-store の Schema が実装
    +latest(name) Option~u32~  %% 知っている最新の版。新しい版の記録は書き換えない
    +writable() bool  %% 偽なら移行の失敗の後の読み取り専用。時計は clock.json と seq を書かない
  }
  class LowerRecords {
    <<module>>
    +read_lower(path, name, current, check) LowerRead  %% core-store より下の記録の読み口（時計・core-net の取得の状態）
    +write_lower(path, schema_id, json, check) Result  %% 同じく書き口
  }
  class Hashing {
    <<module>>
    +sha256(bytes) Hash  %% module hash
    +sha256_file(path) Result~Hash~  %% 流し読み（大きな証拠を記憶に載せない）
    +Sha256Stream  %% new・update・finish。読みながら・書きながら数える（控えの項目）
    +hex(bytes) String  %% 小文字の16進
  }
  class Atomic {
    <<module>>
    +replace_file(path, bytes) Result  %% 第1章 10.2 の1〜4。Windows は WRITE_THROUGH も付ける
    +rename_noreplace(from, to) Result  %% 既にあれば AlreadyExists（core-store の rename_final もこれ）
    +set_aside(path) Result~Path~  %% 第1章 8.3 の .bad（重なれば .bad.2…）
    +take_set_aside_under(root) [Path]  %% 退けた道を置き場ごとに取り出す（知らせは app-client）
    +temp_path(path) Path  %% 第1章 10.2 の1の一時の名前（書き手の番号つき）
  }
  class UrlKind {
    <<enumeration>>
    Account  %% 問い合わせと断片を除く
    Repost  %% 入力のままを残し、ClearURLs の規則で正規の形
    Venue  %% 窓口の URL
  }
  class UrlNormalizer {
    <<trait>>
    +normalize(input, kind: UrlKind, rules: TrackingRules) Result~NormalizedUrl, Event~  %% 短縮 URL は展開しない
  }
  class NormalizedUrl {
    +String canonical
    +String as_entered
    +String host_punycode
    +String host_unicode
    +String path
    +bool mixed_script  %% UTS #39。表示に注意を添える
  }
  class PlatformRule {
    +PlatformId id
    +[HostPattern] hosts
    +[PathPattern] paths  %% 投稿・プロフィールの経路の型（第7章 2.1 の行）
  }
  class Platforms {
    <<module>>
    +detect(url: NormalizedUrl, table: [PlatformRule]) Option~(PlatformId, Option~PathKind~)~  %% ホストだけ当たれば経路は None。当たらなければ一般のサイト。表は呼ぶ側が渡す
  }
  class AppUrl {
    <<enumeration>>
    Import(path)  %% OS の URL の方式だけ。QR には載せない
    Contact(code, root_hash, dev_pub)
    Link(dev_pub, nonce16)
    Recovery(age_key)
    +parse(text) Result~AppUrl, Event~  %% 方式・種類・値の形を確かめる
    +to_url() String  %% c2pa4cosplayer://<種類>?<名前>=<値>
  }
  class Qr {
    <<module>>
    +encode(AppUrl) Result~QrCode, Event~  %% ISO/IEC 18004、誤り訂正 M、バイトモード。Import は INP-009
    +decode(pixels: Pixels8) Result~AppUrl, Event~  %% 画像の読み込みと上限（10.6）は呼ぶ側が core-image で
  }
  class QrCode {
    +u32 width
    +[bool] modules  %% 画像の部品を持たないので行列で返す。PNG にするのは呼ぶ側
    +to_svg() String
  }
  class Pixels8 {
    +u32 width
    +u32 height
    +Bytes rgb  %% RGB 8ビット、行の順。画素の面の共通の型（core-hash・core-mark が受ける。core-image の Image が作る）
  }
  class Progress {
    +u32 done
    +u32 total
    +Option~Seconds~ eta
  }
  class Cancel {
    +is_requested() bool
    +request()
  }
  class CrashReport {
    +init(handler: ChildProcess)  %% app-client が --crash-handler の子プロセスを起動して渡す
    +request(extra: CrashExtra) Path  %% 異常検出の時に子プロセスへ要求
    +on_crash(extra)  %% OS の例外。子プロセスが書く
    +pending() [Report]
    +discard(id)
    +keep(id)
    +set_last_operation(kind)  %% 直前の操作の種類
  }
  class CrashExtra {
    +String app_version
    +String os
    +Option~String~ error_number  %% 未登録は NNN-000 と検出した場所
    +String last_operation_kind
  }
  class Secret~T~ {
    +expose() &T  %% zeroize。Debug・ログに出ない
  }
  class Logging {
    <<module>>
    +init_logging(dir)  %% tracing の JSON Lines、英語、info。NRSD_LOG=debug。10MB で切り替え、合計50MB
    +recent_errors(n) [String]  %% 新しい方から n 件（指摘の文面は RECENT_ERRORS の10件。第1章 10.4）。記録の初めは工程に1度で、2度目の呼びは何もしない
    +path_for_log(path) String  %% ファイル名だけ
    +url_for_log(url) String  %% 問い合わせの部分を落とす
    +find_in_logs(dir, needles) [Hit]  %% T-14 の確かめ（試験の設計書 T-L1-17）
  }
  class Wire {
    <<module>>
    +U64  %% 命令の引数の64ビット
    +Num64  %% 戻りの64ビット（feature specta）
    +Unknown  %% serde_json の Value の欄（feature specta）
    +gen  %% 型の生成の描く部分（feature bindgen。2つの殻の生成の道具が使う）
  }
  class Text {
    <<module>>
    +text(key, args, lang) String  %% 文言ファイルの core.<ブロック>.<名前>（第10章 5）。formatjs_icu_messageformat
  }
  class Ids {
    <<module>>
    +case_id() String
    +sanitize_filename(name) String
  }
  WorkId ..> Base32
  WorkId ..> Crc4
  NoticeCode ..> Base32
  DeviceId ..> Base32
  Clock ..> SkewEstimator
  Clock --> ClockStamp
  Qr ..> AppUrl
  Platforms ..> PlatformRule
  UrlNormalizer ..> UrlKind
  Event ..> Category
  Fault ..> Category
  Fault ..> CrashReport
  Clock ..> RecordCheck
  Clock ..> Atomic
  SkewEstimator ..> Round
  Qr --> QrCode
```

## 橋（このブロックが所有する操作。番号は境界の通し番号）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-001|`Event`・`Fault`・`Category`|全部|第1章 10.3|
|B-002|`Logging`、`Secret<T>`|全部|第1章 10.4|
|B-003|`Hash`（SHA-256 の32バイト）と `hash::sha256`・`sha256_file`・流しの `Sha256Stream`・`hex`（2026-12-09。第11章 7.1。各 crate の自前の16進の関数はそれぞれの監査で寄せる）、`Rfc3339`（`time::OffsetDateTime`）|全部|第1章 8.3、10.7、第11章 7.1|
|B-004|`WorkId`、`DeviceId`（形と表示。値は core-identity が B-023 で作る）、`Base32`|sign・work・case・mark・rights・store・identity・sync・app-client|第1章 8.2、第2章 2.4|
|B-005|`NoticeCode`|identity・sign・sync・rights・store・app-client|第2章 2.4|
|B-006|`Clock`、`ClockStamp`（記録の行の `clock`。書くのは core-store）、`record_round`（core-sign が時刻証明の1回ごとに渡す）、`raise_floor`（app-client が起動の時に）、`clock::now()`（全部）、`clock::local_date`・`local_today`（暦の日。端末の地方時。app-client が期限と知らせに。2026-12-10）、地方時の時差 `clock::local_offset`（core-backup の控えの名）|全部|第1章 10.7、8.3|
|B-007|`UrlNormalizer`（`UrlKind` と規則は使う側が渡す）、`Platforms::detect`、`PlatformRule`（`platforms.json` の行の形。core-ref が読んでこの型にする）|identity・case・ref・app-client|第1章 10.10、第7章 2.1|
|B-008|`Ids::case_id`（`C`＋UUID v7）。UUID v7 そのものは各 crate が uuid の crate の `Uuid::now_v7`（RFC 9562）を直に使う（`new_id_v7` は使われていないので外す。2026-12-09）|case・guidance・app-client|第1章 8.2、8.3|
|B-009|`Lang`（言語）、`fill`（差し込みの規則 `{name}`・`{{ }}`、値の無い行を落とす）、`Text::init`・`Text::text`（中心がファイルに書く定型の文を `core.<ブロック>.<名前>` の鍵で文言ファイルから引く。第10章 5）|Lang と fill：rights・case・backup・sign・guidance・work・render・sync・app-client。text：sign（`00_INDEX.txt` の見出し）・case（報告書と検証の手順書）・backup（緊急キット）・rights（訂正版の同封文書の見出し）。init：app-client（2026-12-09 の時点で text と init の呼び手は無い。各ブロックの監査で）|第1章 10.3、第10章 5|
|B-010|`CrashReport`|app-client・app-tauri|第1章 10.3、第10章 9|
|B-011|`Ids::sanitize_filename`|work・sync（core-sign の `OsNameSanitizer` は同じ規則を別に持ち、制御の文字の範囲も違う。core-sign の監査で本橋に寄せる）|第1章 8.6|
|B-012|`Progress`、`Cancel`|app-client・backup・case（第1章 10.5 は全ブロックで共通とする。書き出し・自動配置の区切りと取り消しを誰が持つかは core-sign・core-work の監査で確かめる）|第1章 10.5|
|B-013|`Qr`、`AppUrl`（QR の中身と OS の URL の方式の4種）|backup・sync・app-client|第1章 10.10|
|B-014|`Pixels8`（画素の面の共通の型。core-hash・core-mark は core-image に依存せずこれを受ける）|hash・mark・image・render・work|第3章 5、6|
|B-017|`Atomic::replace_file`・`temp_path`（置き換えの手順そのもの）、`rename_noreplace`（上書きしない置き換え）、`set_aside`（読めない記録を退ける。2026-12-09）|書き手の全部（core-store の B-021 もこれの上に重ねる）|第1章 10.2 の1〜4|
|B-018|`RecordCheck`（定義。形・最新の版・書いてよいか。実装は core-store の `Schema`、`Clock::open` へ渡すのは app-client）。この受け口を使う下の層の記録の口 `read_lower`・`write_lower`（時計と取得の状態が使う。2026-12-09）|store（実装）、net（使う）|第1章 8.3、第9章 4.4、全体実装設計書 4.2|
|B-019|境界の型の写し：`num::U64`、feature `specta` の `Num64`・`Unknown`、`Event`・`Category`・`Arg`・`ClockStamp`・ids の `specta::Type`（`Fault` は境界に出さない。線上は全体実装設計書 5.3 の形で、`detail`・`location` は記録と落ちた時の報告にだけ書く）。feature `bindgen` の `specta::gen`（命令の関数から TypeScript を書く描き方。2026-12-10）|app-client・app-tauri（U64）、derive を持つ core の全部、app-operator（`gen`）|全体実装設計書 5.1・5.5|
- `Ids::sanitize_filename` は NFC に正規化してから OS で使えない文字を `_` にする（第1章 8.6）。出力の名前の規則（第3章 10.1）は core-sign の `NameSanitizer` が上に重ねる。
- `CrashReport` の子プロセス（`--crash-handler`）は app-client が起動の最初に立て、`init` に渡す（第1章 10.3）。
- 本ブロックは置き場（第1章 9.1）を知らない（core-store が上にある）。`Logging::init_logging(dir)`、`CrashReport::init`、`Clock::open(state_dir, check, mono)`（`state/clock.json`・`state/seq`）の置き場は app-client が core-store の `Paths` から渡す。
- 落ちた時の報告の10件・30日の削除（第1章 8.4）は core-store の `Retention::sweep`。
- 第1章 10.10 の `import` の値の場所（Downloads か監視のフォルダーの下）の確かめは app-client（置き場を知る側）。`AppUrl::parse` が見るのは形だけ。

## 算法（trait の後ろ。選択は `algo.rs` の1か所）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`SkewEstimator`|1回の応答ごとの区間（genTime ± accuracy と、要求・受けた時刻。RFC 3161 2.4.2、accuracy が無ければ RFC 3628 の1秒）に RFC 5905 11.2.1 の選択を当てて外れを捨て、残りの genTime の中央値から要求の時刻を引く。過半の交わりが無い回はずれ無し|固定|第1章 10.7|
|`MonotonicSource`|休止を含む単調な時計（Linux は CLOCK_BOOTTIME、macOS は CLOCK_MONOTONIC、Windows は QueryInterruptTime。`Instant` は休止を数えるかを定めないので使わない）と壁の時計の差が、前の確かめから STEPT（125 ms）＋PHI（15 ppm）×経過を超えて変われば飛び（RFC 5905 の定数）|OS ごと。試験は差し込み|第1章 10.7|
|`UrlNormalizer`|WHATWG URL、UTS #46、ClearURLs の規則|規則は参照情報|第1章 10.10|

## データ設計（このブロックが書く記録）
|記録|置き場|形|欄の定義|
|---|---|---|---|
|操作の記録（ログ）|記録の場所の `logs/`（10MB で切り替え、合計50MB。90日の削除は core-store の `Retention::sweep`）|JSON Lines（tracing）|[第1章 10.4](../../../../docs/jp/design/01_基本設計書_全体構成.md#104-操作の記録ログ)|
|落ちた時の報告|`crashes/<UUID v7>/`：`minidump.dmp`、`extra.json`（`CrashExtra` の4欄）|Breakpad と同じ形|[第1章 10.3](../../../../docs/jp/design/01_基本設計書_全体構成.md#103-エラー)|
|時計のずれの標本|`state/clock.json`（`nrsd.clock/2`）：`rounds[]`（`requested_at`、`received_at`、`responses[]`（`tsa`、`gen_time`、`accuracy_ms`）、`skew_ms`。直近10回）。読む時と書く前に `RecordCheck` で確かめ、知っている版より新しければ書き換えない。`nrsd.clock/1` からは `migrate_clock_1_to_2` で移す（版1の標本は受け取りの時刻が無く区間を作れないので回には移さない。2026-12-09）。形の合わない版2は `set_aside` で `.bad` に移して空から（第1章 8.3）|JSON|[第1章 10.7](../../../../docs/jp/design/01_基本設計書_全体構成.md#107-時刻)、[第8章 2.1](../../../../docs/jp/design/08_基本設計書_リポジトリとデータ管理.md#21-配置)|
|単調な番号|`state/seq`|10進の数字1つ（JSON でない。第8章 2.1 の `state/` の行）。番号を出すたびに B-017 で置き換え、残せなければ番号を出さない|[第1章 8.3](../../../../docs/jp/design/01_基本設計書_全体構成.md#83-形式と版)、[10.7](../../../../docs/jp/design/01_基本設計書_全体構成.md#107-時刻)|
|エラーの台帳（型の生成元）|`dev/errors.yaml`（P-13）。`Category` と番号はビルド時にここから生成|YAML|第1章 10.3（上の行と同じ節）|
- 記録の中の値の形：識別番号は13文字の表示、告知コードは28文字、端末の番号は8文字、時刻は RFC 3339 UTC（推定の時刻は `estimated: true` の印）。
