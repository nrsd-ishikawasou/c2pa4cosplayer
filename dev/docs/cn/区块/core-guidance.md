# core-guidance（业务。窗口的候选、申诉的草稿、期限、各国法律的参照处、运营者的识别步骤）

## 承担的节
- 第7章：[3.1 范本的种类](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#31-范本的种类)、[3.2 个人信息会传给对方的提示](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#32-关于个人信息会被交给对方的指引)、[3.3 范本的内容](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#33-范本的内容)（3.3.4 肖像・隐私、3.3.5 托管・CDN）、[3.4 申请者的立场](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#34-申请人的立场)、[5 运营者的识别](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#5-运营者的确定)、[6.3 程序期限的显示](../../../../docs/cn/design/07_基本设计书_法律应对指引.md#63-程序期限的显示)
- [第12章 3.2 使用者的自愿（本系统仅作指引）](../../../../docs/cn/design/12_基本设计书_与法务的接点.md#32-使用者的任意本系统仅作指引)
- 只读的节（所有为参考信息P-7）：第7章 2.1“初版的窗口一览”、3.3.1〜3.3.3（范本的正文）、4“各国法律的参照处”。形式为第8章 3.4的`platforms.json`・`templates/`・`laws.json`・`deadlines.json`・`holidays.json`。日历日的计数方法见第1章 10.7，状况行的项目见第6章 6.1。

## 依赖
- 下层：[core-common](core-common.md)（插入的规则`{field}`、文字的接口`text`、语言）、[core-ref](core-ref.md)（参考信息各文件的行的类型）、[core-case](core-case.md)（事件的类型`CaseView`・`WhoisResult`・状况行・`Standing`）、[core-sign](core-sign.md)（作品数据的类型`WorkView`）。都只接收类型，不调用记录的读写。
- 上层：[app-client](app-client.md)。界面为G-16（案件的详情）、G-17（应对的指引）、G-21（通知）、G-24（线索的比较。无案件时没有窗口）。
- 使用者填写的栏只经过本区块，不写入任何记录（第7章 3.1）。状况追记由app-client通过core-case的B-186写入，已申诉的行持有本区块窗口的副本（第6章 6.1）。core-case中留下的只有已`[REDACTED]`的申诉副本。

## 类图
```mermaid
classDiagram
  class Venue {
    +String id  %% platform:copyright|copyright_jp|portrait、rdap:地址
    +Text3 name
    +VenueKind kind  %% Platform | Cdn | Hosting
    +NoticeType notice  %% Copyright | Portrait
    +Option~Country~ country  %% windows的country，无则jp_art22 → JP
    +Method method  %% WebForm(url) | Email(addr) | App | None
    +bool jp_article22  %% 第22条规定方式的窗口
    +Option~String~ note
    +[Url] sources
  }
  class Venues {
    +options(case, platforms, whois, standing) [Venue]  %% 按立场的窗口种类筛选，第22条的窗口在前。无案件时为空
    +resolve(id, platforms, case_platform) Option~Venue~  %% 用于没有副本的旧申诉行
    +template_kind(venue, standing) String  %% portrait | hosting | jp_form_a(_agent) | dmca | cn_notice(_agent)
  }
  class Standing {
    <<enumeration>>
    CopyrightHolder
    Subject
    Agent
  }
  class Drafter {
    +templates(src: TemplateSource, kind, lang) Template  %% 前言（kind, standing, venue_kinds, version, reviewed_*）
    +draft(src, input: DraftInput) Draft  %% case、work、venue、standing、user_fields、lang、today
    +consent(venue, standing) Consent
    +attachments(kind, standing) [String]  %% 文字的键
    +weak_match(level) bool  %% 第6章 4.1的三种较弱结果
  }
  class Consent {
    +[String] privacy  %% 3.2的各国提示与代理人的提示。无国家时为三国
    +[String] liability  %% 3.2.1的各国责任
    +[String] counter  %% 3.2.2的各国反驳程序与反驳之后的手段
    +String confirm  %% 3.2.1的按立场的确认文字
  }
  class Field {
    +String name
    +Option~String~ label_key  %% core.guidance.field.正式名称
    +FieldKind kind  %% Text | Choice(文字的键)。主张被侵害的权利默认为公众传输权
    +bool required
  }
  class Draft {
    +String text  %% 窗口所在国的语言。事业者名称与比对文字也用该语言
    +String translation  %% 界面语言的参考译文
    +[Warning] warnings  %% 界面以core.guidance.warning.名称显示
    +Consent consent
    +[Field] user_fields  %% 留空的栏
    +[String] attachments  %% 文字的键
    +String redacted_copy  %% 把使用者的栏设为REDACTED的副本。用于core-case的filings/
  }
  class DeadlineCalendar {
    <<trait>>
    +due(at, days, unit, country, holidays) Date
  }
  class Deadlines {
    +events(view, platforms, day_of) [DeadlineEvent]  %% 取自状况行与申诉窗口的副本。day_of为终端当地时间的日历日
    +deadlines(events, rules, holidays, calendar) [DeadlineDue]  %% 规则的jp_art22・notice条件
    +ics(case_id, deadlines, lang, app_version, now) Bytes  %% UID为事件编号与期限编号
    +alarms(today, deadlines) [Alarm]  %% 3天前的提醒到期限前一天，当天的提醒在期限当天
  }
  class DeadlineDue {
    +String case_id
    +String key  %% 期限的编号：终端-行号-规则编号
    +String id  %% 规则的编号
    +Date due
    +Trigger trigger
    +String basis
    +Text3 text
  }
  class LawRefs {
    +references(country, laws) [Law]  %% 除去登记的行
    +further_steps(country, laws) [Law]  %% 第12章 3.2：laws.json的登记的行
  }
  class OperatorSteps {
    +operator_steps(whois, platforms) [OperatorStep]  %% 第7章 5的表：whois、CDN、ICP与查询的URL、放弃。尚未调查时为空
  }
  Venues --> Venue
  Drafter --> Draft
  Draft --> Consent
  Draft --> Field
  Drafter ..> Standing
  Deadlines --> DeadlineDue
  Deadlines ..> DeadlineCalendar
```

## 桥（本区块所有的操作）
|编号|操作（上图）|使用方|由来|
|---|---|---|---|
|B-200|`Venues::options`、`resolve`|app-client|第7章 2、3.4、5|
|B-201|`Drafter::draft`（含`Consent`的`Draft`）、`consent`、`attachments`、`weak_match`|app-client|第7章 3|
|B-202|`Deadlines::events`、`deadlines`、`ics`、`alarms`|app-client|第7章 6.3、第6章 6.1|
|B-203|`LawRefs::references`、`further_steps`（登记的行）|app-client|第7章 4、第12章 3.2|
|B-204|`OperatorSteps::operator_steps`|app-client|第7章 5|

## 算法（trait之后）
|trait|实现|切换|由来|
|---|---|---|---|
|`DeadlineCalendar`|日历日加天数。工作日除去周六日与`holidays.json`中该国的节假日计算|`deadlines.json`的`unit`|第7章 6.3|
|范本的选法|窗口 × 立场 → `templates/<种类>.<语言>.md`（肖像的窗口为`portrait`，CDN・托管为`hosting`；发布网站取窗口的`country`：`JP`不论第22条的标记为`jp_form_a`，`US`为`dmca`，`CN`为`cn_notice`，无国家为`hosting`。受托代理者为`jp_form_a_agent`・`cn_notice_agent`）|参考信息的前言`standing`・`venue_kinds`|第7章 3.1、3.3、3.4|

## 数据设计
- 本区块在终端不持有记录。读取的形式为参考信息（第8章 3.4）。状况追记（B-186）由app-client写入。
|输出|形式|栏|由来|
|---|---|---|---|
|申诉的文字|TXT（原文与参考译文）|填入范本的栏之物。不保存在应用中|第7章 3.3|
|`.ics`|iCalendar（RFC 5545）|第7章 6.3的全天VEVENT与VALARM|第7章 6.3|
