# core-guidance（業務。窓口の候補、申立ての下書き、期限、各国法の参照先、運営者の特定の手順）

## 受ける節
- 第7章：[3.1 ひな形の種類](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#31-ひな形の種類)、[3.2 個人情報が相手に渡ることの案内](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#32-個人情報が相手に渡ることの案内)、[3.3 ひな形の中身](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#33-ひな形の中身)（3.3.4 肖像・プライバシー、3.3.5 ホスティング・CDN）、[3.4 申し出る者の立場](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#34-申し出る者の立場)、[5 運営者の特定](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#5-運営者の特定)、[6.3 手続の期限の表示](../../../../docs/jp/design/07_基本設計書_法的対応ガイダンス.md#63-手続の期限の表示)
- [第12章 3.2 利用者の任意（本システムは案内のみ）](../../../../docs/jp/design/12_基本設計書_法務との接点.md#32-利用者の任意本システムは案内のみ)
- 読むだけの節（所有は参照情報 P-7）：第7章 2.1「初版の窓口の一覧」、3.3.1〜3.3.3（ひな形の本文）、4「各国法の参照先」。形は第8章 3.4 の `platforms.json`・`templates/`・`laws.json`・`deadlines.json`・`holidays.json`。暦の日の数え方は第1章 10.7、状況の行の項目は第6章 6.1。

## 依存
- 下：[core-common](core-common.md)（差し込みの規則 `{field}`、文言の口 `text`、言語）、[core-ref](core-ref.md)（参照情報の各ファイルの行の型）、[core-case](core-case.md)（事件の型 `CaseView`・`WhoisResult`・状況の行・`Standing`）、[core-sign](core-sign.md)（作品データの型 `WorkView`）。どれも型を受けるだけで、記録の読み書きは呼ばない。
- 上：[app-client](app-client.md)。画面は G-16（事件の詳細）、G-17（対処の案内）、G-21（お知らせ）、G-24（手がかりの比較。事件が無い時は窓口なし）。
- 利用者が入れる欄は本ブロックを通るだけで、どの記録にも書かない（第7章 3.1）。状況の追記は app-client が core-case の B-186 で書き、申立ての行に本ブロックの窓口の写しを持たせる（第6章 6.1）。core-case に残るのは `[REDACTED]` 済みの申立ての写しだけ。

## クラス図
```mermaid
classDiagram
  class Venue {
    +String id  %% platform:copyright|copyright_jp|portrait、rdap:宛先
    +Text3 name
    +VenueKind kind  %% Platform | Cdn | Hosting
    +NoticeType notice  %% Copyright | Portrait
    +Option~Country~ country  %% windows の country、無ければ jp_art22 → JP
    +Method method  %% WebForm(url) | Email(addr) | App | None
    +bool jp_article22  %% 第22条の方法による窓口
    +Option~String~ note
    +[Url] sources
  }
  class Venues {
    +options(case, platforms, whois, standing) [Venue]  %% 立場の窓口の種類で絞り、第22条の窓口を先に。事件が無ければ空
    +resolve(id, platforms, case_platform) Option~Venue~  %% 写しの無い古い申立ての行のため
    +template_kind(venue, standing) String  %% portrait | hosting | jp_form_a(_agent) | dmca | cn_notice(_agent)
  }
  class Standing {
    <<enumeration>>
    CopyrightHolder
    Subject
    Agent
  }
  class Drafter {
    +templates(src: TemplateSource, kind, lang) Template  %% 前書き（kind, standing, venue_kinds, version, reviewed_*）
    +draft(src, input: DraftInput) Draft  %% case、work、venue、standing、user_fields、lang、today
    +consent(venue, standing) Consent
    +attachments(kind, standing) [String]  %% 文言の鍵
    +weak_match(level) bool  %% 第6章 4.1 の弱い3つ
  }
  class Consent {
    +[String] privacy  %% 3.2 の国ごとの案内と代理人の案内。国が無ければ3か国
    +[String] liability  %% 3.2.1 の国ごとの責任
    +[String] counter  %% 3.2.2 の国ごとの反論の手続と反論の後の手段
    +String confirm  %% 3.2.1 の立場ごとの確認の文
  }
  class Field {
    +String name
    +Option~String~ label_key  %% core.guidance.field.正式の名前
    +FieldKind kind  %% Text | Choice(文言の鍵)。侵害されたとする権利の既定は公衆送信権
    +bool required
  }
  class Draft {
    +String text  %% 窓口の国の言語。事業者の名と照合の文もその言語
    +String translation  %% 画面の言語の参考の訳
    +[Warning] warnings  %% 画面は core.guidance.warning.名前 で描く
    +Consent consent
    +[Field] user_fields  %% 空けた欄
    +[String] attachments  %% 文言の鍵
    +String redacted_copy  %% 利用者の欄を REDACTED にした写し。core-case の filings/ 用
  }
  class DeadlineCalendar {
    <<trait>>
    +due(at, days, unit, country, holidays) Date
  }
  class Deadlines {
    +events(view, platforms, day_of) [DeadlineEvent]  %% 状況の行と申立ての窓口の写しから。day_of は端末の地方時の暦の日
    +deadlines(events, rules, holidays, calendar) [DeadlineDue]  %% 規則の jp_art22・notice の条件
    +ics(case_id, deadlines, lang, app_version, now) Bytes  %% UID は事件の番号と期限の番号
    +alarms(today, deadlines) [Alarm]  %% 3日前は期限の前の日まで、当日は期限の日
  }
  class DeadlineDue {
    +String case_id
    +String key  %% 期限の番号：端末-行の番号-規則の番号
    +String id  %% 規則の番号
    +Date due
    +Trigger trigger
    +String basis
    +Text3 text
  }
  class LawRefs {
    +references(country, laws) [Law]  %% 登録の行を除く
    +further_steps(country, laws) [Law]  %% 第12章 3.2：laws.json の登録の行
  }
  class OperatorSteps {
    +operator_steps(whois, platforms) [OperatorStep]  %% 第7章 5 の表：whois、CDN、ICP と照会の URL、断念。調べていなければ空
  }
  Venues --> Venue
  Drafter --> Draft
  Draft --> Consent
  Draft --> Field
  Drafter ..> Standing
  Deadlines --> DeadlineDue
  Deadlines ..> DeadlineCalendar
```

## 橋（このブロックが所有する操作）
|番号|操作（上の図）|使う側|由来|
|---|---|---|---|
|B-200|`Venues::options`、`resolve`|app-client|第7章 2、3.4、5|
|B-201|`Drafter::draft`（`Consent` を含む `Draft`）、`consent`、`attachments`、`weak_match`|app-client|第7章 3|
|B-202|`Deadlines::events`、`deadlines`、`ics`、`alarms`|app-client|第7章 6.3、第6章 6.1|
|B-203|`LawRefs::references`、`further_steps`（登録の行）|app-client|第7章 4、第12章 3.2|
|B-204|`OperatorSteps::operator_steps`|app-client|第7章 5|

## 算法（trait の後ろ）
|trait|実装|切り替え|由来|
|---|---|---|---|
|`DeadlineCalendar`|暦日は日数を足す。営業日は土日と `holidays.json` の国の祝日を除いて数える|`deadlines.json` の `unit`|第7章 6.3|
|ひな形の選び方|窓口 × 立場 → `templates/<種類>.<言語>.md`（肖像の窓口は `portrait`、CDN・ホスティングは `hosting`、投稿先は窓口の `country`：`JP` は第22条の印によらず `jp_form_a`、`US` は `dmca`、`CN` は `cn_notice`、国なしは `hosting`。代理を任された者は `jp_form_a_agent`・`cn_notice_agent`）|参照情報の前書き `standing`・`venue_kinds`|第7章 3.1、3.3、3.4|

## データ設計
- 本ブロックは端末に記録を持たない。読む形は参照情報（第8章 3.4）。状況の追記（B-186）を書くのは app-client。
|出力|形|欄|由来|
|---|---|---|---|
|申立ての文面|TXT（原文と参考の訳）|ひな形の欄を埋めたもの。アプリに保存しない|第7章 3.3|
|`.ics`|iCalendar（RFC 5545）|第7章 6.3 の終日の VEVENT と VALARM|第7章 6.3|
