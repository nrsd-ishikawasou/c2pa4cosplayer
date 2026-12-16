# core-guidance (business; candidate contact points, complaint drafts, deadlines, references to each country's laws, procedure for identifying the operator)

## Sections taken
- Chapter 7: [3.1 Kinds of model texts](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#31-kinds-of-model-text), [3.2 Guidance that personal information reaches the other party](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#32-guidance-that-personal-information-is-passed-to-the-other-party), [3.3 Content of the model texts](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#33-contents-of-the-model-texts) (3.3.4 portrait and privacy, 3.3.5 hosting and CDN), [3.4 Standing of the person filing](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#34-standing-of-the-complainant), [5 Identifying the operator](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#5-identifying-the-operator), [6.3 Display of procedural deadlines](../../../../docs/en/design/07_Basic Design_Legal Action Guidance.md#63-display-of-procedural-deadlines)
- [Chapter 12, 3.2 At the User's discretion (the System only guides)](../../../../docs/en/design/12_Basic Design_Interface with Legal.md#32-optional-for-users-the-system-only-guides)
- Read-only sections (owned by the reference information P-7): Chapter 7, 2.1 “Initial list of contact points”, 3.3.1–3.3.3 (the body of the model texts), 4 “References to each country's laws”. The forms are `platforms.json`, `templates/`, `laws.json`, `deadlines.json`, and `holidays.json` of Chapter 8, 3.4. How calendar days are counted is in Chapter 1, 10.7, and the fields of the status rows are in Chapter 6, 6.1.

## Dependencies
- Below: [core-common](core-common.md) (the insertion rules `{field}`, the message function `text`, language), [core-ref](core-ref.md) (the row types of each reference information file), [core-case](core-case.md) (the case types `CaseView`, `WhoisResult`, status rows, `Standing`), [core-sign](core-sign.md) (the work data type `WorkView`). It only receives types and calls no record reads or writes.
- Above: [app-client](app-client.md). The screens are G-16 (case details), G-17 (response guidance), G-21 (notices), G-24 (clue comparison; no contact points when there is no case).
- The fields the User enters only pass through this block and are written to no record (Chapter 7, 3.1). app-client writes the status appends with core-case's B-186, and the complaint row holds a copy of this block's contact point (Chapter 6, 6.1). What remains in core-case is only the copy of the complaint, already `[REDACTED]`.

## Class diagram
```mermaid
classDiagram
  class Venue {
    +String id  %% platform:copyright|copyright_jp|portrait, rdap:address
    +Text3 name
    +VenueKind kind  %% Platform | Cdn | Hosting
    +NoticeType notice  %% Copyright | Portrait
    +Option~Country~ country  %% the contact point's country; if absent, jp_art22 → JP
    +Method method  %% WebForm(url) | Email(addr) | App | None
    +bool jp_article22  %% contact point by the method of Article 22
    +Option~String~ note
    +[Url] sources
  }
  class Venues {
    +options(case, platforms, whois, standing) [Venue]  %% narrowed to the kind of contact point for the standing, Article 22 contact points first; empty if no case
    +resolve(id, platforms, case_platform) Option~Venue~  %% for old complaint rows without a copy
    +template_kind(venue, standing) String  %% portrait | hosting | jp_form_a(_agent) | dmca | cn_notice(_agent)
  }
  class Standing {
    <<enumeration>>
    CopyrightHolder
    Subject
    Agent
  }
  class Drafter {
    +templates(src: TemplateSource, kind, lang) Template  %% front matter (kind, standing, venue_kinds, version, reviewed_*)
    +draft(src, input: DraftInput) Draft  %% case, work, venue, standing, user_fields, lang, today
    +consent(venue, standing) Consent
    +attachments(kind, standing) [String]  %% message keys
    +weak_match(level) bool  %% the three weak results of Chapter 6, 4.1
  }
  class Consent {
    +[String] privacy  %% the per-country guidance of 3.2 and the guidance on agents; all three countries if no country
    +[String] liability  %% the per-country liability of 3.2.1
    +[String] counter  %% the per-country counter procedures of 3.2.2 and the means after a counter
    +String confirm  %% the per-standing confirmation text of 3.2.1
  }
  class Field {
    +String name
    +Option~String~ label_key  %% core.guidance.field.canonical name
    +FieldKind kind  %% Text | Choice(message keys). The default right claimed to be infringed is public transmission
    +bool required
  }
  class Draft {
    +String text  %% in the language of the contact point's country, including the provider name and the matching text
    +String translation  %% reference translation in the screen language
    +[Warning] warnings  %% the screen draws core.guidance.warning.name
    +Consent consent
    +[Field] user_fields  %% fields left blank
    +[String] attachments  %% message keys
    +String redacted_copy  %% a copy with the User's fields set to REDACTED, for core-case's filings/
  }
  class DeadlineCalendar {
    <<trait>>
    +due(at, days, unit, country, holidays) Date
  }
  class Deadlines {
    +events(view, platforms, day_of) [DeadlineEvent]  %% from the status rows and the copy of the complaint contact point; day_of gives calendar days in the local time of the device
    +deadlines(events, rules, holidays, calendar) [DeadlineDue]  %% the jp_art22 and notice conditions of a rule
    +ics(case_id, deadlines, lang, app_version, now) Bytes  %% the UID is the case number and the deadline number
    +alarms(today, deadlines) [Alarm]  %% the 3-days-before alarm until the day before the deadline, the same-day alarm on the deadline
  }
  class DeadlineDue {
    +String case_id
    +String key  %% the deadline number: device-row number-rule number
    +String id  %% the rule number
    +Date due
    +Trigger trigger
    +String basis
    +Text3 text
  }
  class LawRefs {
    +references(country, laws) [Law]  %% excluding registration rows
    +further_steps(country, laws) [Law]  %% Chapter 12, 3.2: the registration rows of laws.json
  }
  class OperatorSteps {
    +operator_steps(whois, platforms) [OperatorStep]  %% the table in Chapter 7, 5: whois, CDN, ICP with the lookup URL, giving up; empty if not looked up yet
  }
  Venues --> Venue
  Drafter --> Draft
  Draft --> Consent
  Draft --> Field
  Drafter ..> Standing
  Deadlines --> DeadlineDue
  Deadlines ..> DeadlineCalendar
```

## Bridges (operations owned by this block)
|No.|Operation (in the diagram above)|Used by|Origin|
|---|---|---|---|
|B-200|`Venues::options`, `resolve`|app-client|Chapter 7, 2, 3.4 and 5|
|B-201|`Drafter::draft` (a `Draft` including `Consent`), `consent`, `attachments`, `weak_match`|app-client|Chapter 7, 3|
|B-202|`Deadlines::events`, `deadlines`, `ics`, `alarms`|app-client|Chapter 7, 6.3; Chapter 6, 6.1|
|B-203|`LawRefs::references`, `further_steps` (registration rows)|app-client|Chapter 7, 4; Chapter 12, 3.2|
|B-204|`OperatorSteps::operator_steps`|app-client|Chapter 7, 5|

## Algorithms (behind traits)
|Trait|Implementation|Switching|Origin|
|---|---|---|---|
|`DeadlineCalendar`|Calendar days add the number of days. Business days are counted excluding weekends and the country's holidays in `holidays.json`|The `unit` of `deadlines.json`|Chapter 7, 6.3|
|Choosing the model text|Contact point × standing → `templates/<kind>.<language>.md` (a portrait contact point is `portrait`, CDN and hosting are `hosting`; for a platform the contact point's `country` decides: `JP` is `jp_form_a` regardless of the Article 22 mark, `US` is `dmca`, `CN` is `cn_notice`, no country is `hosting`. An authorized agent gets `jp_form_a_agent` or `cn_notice_agent`)|The front matter `standing` and `venue_kinds` of the reference information|Chapter 7, 3.1, 3.3 and 3.4|

## Data design
- This block holds no records on the device. What it reads is the reference information (Chapter 8, 3.4). app-client writes the status appends (B-186).
|Output|Form|Fields|Origin|
|---|---|---|---|
|Complaint text|TXT (original and reference translation)|The model text with its fields filled in. Not saved in the app|Chapter 7, 3.3|
|`.ics`|iCalendar (RFC 5545)|The all-day VEVENT and VALARM of Chapter 7, 6.3|Chapter 7, 6.3|
