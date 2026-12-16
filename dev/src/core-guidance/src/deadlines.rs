// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手続の期限（第7章 6.3。B-202）。起点は事件の状況の行から作り（段1設計 決め16）、`deadlines.json` の規則を当て
//! （決め17）、暦日・営業日で数え、期限の番号（決め18）、終日の予定（VEVENT）の `.ics`（決め34）、知らせの日（決め19）を出す。

use std::collections::BTreeMap;

use core_case::cases::CaseView;
use core_case::model::{Filing, ResponseResult, StatusKind};
use core_ref::bundle::{Deadline as Rule, PlatformRow, Text3};
use serde::{Deserialize, Serialize};
use time::format_description::well_known::Rfc3339;
use time::{Date, Duration, OffsetDateTime, Weekday};

use crate::venues::{NoticeType, Venues};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Filed,
    CounterNotice,
    Response,
}

impl Trigger {
    pub(crate) fn parse(s: &str) -> Option<Trigger> {
        match s {
            "filed" => Some(Trigger::Filed),
            "counter_notice" => Some(Trigger::CounterNotice),
            "response" => Some(Trigger::Response),
            _ => None,
        }
    }
}

/// 期限を数える起点（`Deadlines::events` が状況の行から作る）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadlineEvent {
    pub case_id: String,
    /// 起点の状況の行の書き手の端末と行の番号（連鎖は端末ごと。第1章 8.3）。期限の番号に使う。
    pub device: String,
    pub seq: u64,
    pub trigger: Trigger,
    /// 起点の日（端末の地方時の暦の日。段1設計 決め31）。
    pub at: Date,
    pub country: String,
    /// `platform`・`cdn`・`hosting`。規則の `venue_kind` が `*` なら何でも合う。
    pub venue_kind: String,
    pub notice: NoticeType,
    pub jp_art22: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeadlineDue {
    pub case_id: String,
    /// 期限の番号（`<端末>-<行の番号>-<規則の番号>`。事件の中で一意。`.ics` の UID と画面の一覧の鍵）。
    pub key: String,
    /// 規則の番号（`deadlines.json` の `id`）。
    pub id: String,
    pub due: Date,
    pub trigger: Trigger,
    pub country: String,
    pub days: u32,
    pub unit: String,
    pub basis: String,
    pub text: Text3,
}

pub trait DeadlineCalendar: Send + Sync {
    fn due(
        &self,
        at: Date,
        days: u32,
        unit: &str,
        country: &str,
        holidays: &BTreeMap<String, Vec<String>>,
    ) -> Date;
}

/// 暦日は日数を足す。営業日は土日と国の祝日を除いて数える。
pub struct StandardCalendar;

fn is_holiday(d: Date, country: &str, holidays: &BTreeMap<String, Vec<String>>) -> bool {
    let key = format!("{:04}-{:02}-{:02}", d.year(), u8::from(d.month()), d.day());
    holidays.get(country).is_some_and(|v| v.contains(&key))
}

impl DeadlineCalendar for StandardCalendar {
    fn due(
        &self,
        at: Date,
        days: u32,
        unit: &str,
        country: &str,
        holidays: &BTreeMap<String, Vec<String>>,
    ) -> Date {
        if unit != "business" {
            return at + Duration::days(days as i64);
        }
        let mut d = at;
        let mut left = days;
        while left > 0 {
            d += Duration::days(1);
            let weekend = matches!(d.weekday(), Weekday::Saturday | Weekday::Sunday);
            if !weekend && !is_holiday(d, country, holidays) {
                left -= 1;
            }
        }
        d
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AlarmKind {
    ThreeDaysBefore,
    Today,
}

/// 知らせ（第7章 6.3 の VALARM と同じ日。`on` は知らせの日）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alarm {
    pub deadline: DeadlineDue,
    pub kind: AlarmKind,
    pub on: Date,
}

pub struct Deadlines;

fn ics_escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// RFC 5545 3.1：75オクテットで折り返し、続きの行は空白で始める。
fn fold(line: &str) -> String {
    let mut out = String::new();
    let mut cur = 0usize;
    let mut first = true;
    for ch in line.chars() {
        let n = ch.len_utf8();
        let limit = if first { 75 } else { 74 };
        if cur + n > limit {
            out.push_str("\r\n ");
            cur = 0;
            first = false;
        }
        out.push(ch);
        cur += n;
    }
    out
}

fn date_text(d: Date) -> String {
    format!("{:04}{:02}{:02}", d.year(), u8::from(d.month()), d.day())
}

/// 起点に使う窓口の事柄（申立ての行の写し、無ければ今の参照情報）。
struct VenueFacts {
    kind: String,
    notice: NoticeType,
    country: Option<String>,
    jp_art22: bool,
}

fn facts_of(
    f: &Filing,
    platforms: &[PlatformRow],
    case_platform: Option<&str>,
) -> Option<VenueFacts> {
    if let Some(i) = &f.venue_info {
        return Some(VenueFacts {
            kind: i.kind.clone(),
            notice: if i.notice == "portrait" {
                NoticeType::Portrait
            } else {
                NoticeType::Copyright
            },
            country: i.country.clone(),
            jp_art22: i.jp_article22,
        });
    }
    let v = Venues::resolve(&f.venue, platforms, case_platform)?;
    Some(VenueFacts {
        kind: v.kind.key().to_string(),
        notice: v.notice,
        country: v.country,
        jp_art22: v.jp_article22,
    })
}

/// 記録の日時（RFC 3339）を暦の日に。日付だけの値（`YYYY-MM-DD`。利用者が選んだ日）はその日のまま。
fn day_of_text(s: &str, day_of: &dyn Fn(OffsetDateTime) -> Date) -> Option<Date> {
    if let Ok(t) = OffsetDateTime::parse(s, &Rfc3339) {
        return Some(day_of(t));
    }
    Date::parse(s, time::macros::format_description!("[year]-[month]-[day]")).ok()
}

impl Deadlines {
    /// 事件の状況の行から期限の起点を作る（段1設計 決め16）。取り下げた事件は空。申立ての行は起点 `filed`（日は送った
    /// 日）。応答の行は、反論の転送なら `counter_notice`、受付・その他なら `response`（日は応答の日）、削除・拒否は
    /// 起点にしない。窓口は申立ての行の写し（無ければ今の参照情報）で、応答の行はその窓口（無ければ前の最後の申立て）。
    /// 国の無い窓口は起点にしない。`day_of` は日時を暦の日にする（app-client は端末の地方時。決め31）。
    pub fn events(
        view: &CaseView,
        platforms: &[PlatformRow],
        day_of: &dyn Fn(OffsetDateTime) -> Date,
    ) -> Vec<DeadlineEvent> {
        if view.withdrawn {
            return Vec::new();
        }
        let case_platform = view.case.platform.as_deref();
        let mut filings: Vec<&Filing> = Vec::new();
        let mut out = Vec::new();
        for s in &view.status {
            let (trigger, filing, at) = match s.row.kind {
                StatusKind::Filed => {
                    let Some(f) = &s.row.filing else {
                        continue;
                    };
                    filings.push(f);
                    let at =
                        day_of_text(&f.sent_at, day_of).or_else(|| day_of_text(&s.row.at, day_of));
                    (Trigger::Filed, Some(f), at)
                }
                StatusKind::Response => {
                    let Some(r) = &s.row.response else {
                        continue;
                    };
                    let trigger = match r.result {
                        ResponseResult::CounterForwarded => Trigger::CounterNotice,
                        ResponseResult::Accepted | ResponseResult::Other => Trigger::Response,
                        ResponseResult::Removed | ResponseResult::Rejected => continue,
                    };
                    let filing = match &r.venue {
                        Some(v) => filings.iter().rev().find(|f| f.venue == *v).copied(),
                        None => filings.last().copied(),
                    };
                    let at = day_of_text(&r.responded_at, day_of)
                        .or_else(|| day_of_text(&s.row.at, day_of));
                    (trigger, filing, at)
                }
                _ => continue,
            };
            let (Some(f), Some(at)) = (
                filing.and_then(|f| facts_of(f, platforms, case_platform)),
                at,
            ) else {
                continue;
            };
            let Some(country) = f.country else {
                continue;
            };
            out.push(DeadlineEvent {
                case_id: view.case.case_id.clone(),
                device: s.device.clone(),
                seq: s.seq,
                trigger,
                at,
                country,
                venue_kind: f.kind,
                notice: f.notice,
                jp_art22: f.jp_art22,
            });
        }
        out
    }

    /// B-202：規則は `country` と `trigger` が合い、`venue_kind` が合うか `*`、第22条の印の条件と通知の種類の条件
    /// （決め17）を満たす行。
    pub fn deadlines(
        events: &[DeadlineEvent],
        rules: &[Rule],
        holidays: &BTreeMap<String, Vec<String>>,
        calendar: &dyn DeadlineCalendar,
    ) -> Vec<DeadlineDue> {
        let mut out = Vec::new();
        for e in events {
            for r in rules {
                if Trigger::parse(&r.trigger) != Some(e.trigger)
                    || !r.country.eq_ignore_ascii_case(&e.country)
                    || !(r.venue_kind == "*" || r.venue_kind == e.venue_kind)
                    || (r.jp_art22 && !e.jp_art22)
                    || r.notice.as_deref().is_some_and(|n| n != e.notice.key())
                {
                    continue;
                }
                out.push(DeadlineDue {
                    case_id: e.case_id.clone(),
                    key: format!("{}-{}-{}", e.device, e.seq, r.id),
                    id: r.id.clone(),
                    due: calendar.due(e.at, r.days, &r.unit, &r.country, holidays),
                    trigger: e.trigger,
                    country: r.country.clone(),
                    days: r.days,
                    unit: r.unit.clone(),
                    basis: r.basis.clone(),
                    text: r.text.clone(),
                });
            }
        }
        out.sort_by(|a, b| a.due.cmp(&b.due).then(a.key.cmp(&b.key)));
        out
    }

    /// B-202：iCalendar。期限ごとに期限の日の終日の予定（VEVENT。翌日の DTEND）と、3日前の VALARM を1つ。Google・
    /// Outlook・Apple のカレンダーの取り込みは予定（VEVENT）だけで、Outlook の変換は予定ごとに VALARM を1つまでとする
    /// （段1設計 決め34）。当日の知らせはアプリの知らせ（`alarms`）が担う。UID は事件の番号と期限の番号。
    pub fn ics(
        case_id: &str,
        deadlines: &[DeadlineDue],
        lang: core_common::text::Lang,
        app_version: &str,
        now: OffsetDateTime,
    ) -> Vec<u8> {
        let now = now.to_offset(time::UtcOffset::UTC);
        let stamp = format!(
            "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
            now.year(),
            u8::from(now.month()),
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        );
        let mut lines: Vec<String> = vec![
            "BEGIN:VCALENDAR".into(),
            "VERSION:2.0".into(),
            format!("PRODID:-//NRSD//c2pa4cosplayer {app_version}//JA"),
            "CALSCALE:GREGORIAN".into(),
        ];
        for d in deadlines {
            let summary = match lang {
                core_common::text::Lang::Ja => &d.text.ja,
                core_common::text::Lang::ZhHans => &d.text.zh,
                core_common::text::Lang::En => &d.text.en,
            };
            lines.push("BEGIN:VEVENT".into());
            lines.push(format!("UID:{case_id}-{}@c2pa4cosplayer.nrsd.jp", d.key));
            lines.push(format!("DTSTAMP:{stamp}"));
            lines.push(format!("DTSTART;VALUE=DATE:{}", date_text(d.due)));
            // 終日の予定の終わりは翌日（RFC 5545 の 3.6.1。翌日の無い日だけ省き、1日の予定のまま）
            if let Some(end) = d.due.next_day() {
                lines.push(format!("DTEND;VALUE=DATE:{}", date_text(end)));
            }
            lines.push("TRANSP:TRANSPARENT".into());
            lines.push(format!("SUMMARY:{}", ics_escape(summary)));
            lines.push(format!("DESCRIPTION:{}", ics_escape(&d.basis)));
            lines.push("BEGIN:VALARM".into());
            lines.push("ACTION:DISPLAY".into());
            lines.push("TRIGGER:-P3D".into());
            lines.push(format!("DESCRIPTION:{}", ics_escape(summary)));
            lines.push("END:VALARM".into());
            lines.push("END:VEVENT".into());
        }
        lines.push("END:VCALENDAR".into());
        let mut s = String::new();
        for l in lines {
            s.push_str(&fold(&l));
            s.push_str("\r\n");
        }
        s.into_bytes()
    }

    /// B-202：知らせ（段1設計 決め19）。3日前の知らせは3日前の日から期限の前の日まで、当日の知らせは期限の日に、
    /// 今日に当たる物を返す（起動していなかった日の分も、期限の前なら残る）。
    pub fn alarms(today: Date, deadlines: &[DeadlineDue]) -> Vec<Alarm> {
        let mut out = Vec::new();
        for d in deadlines {
            let three = d.due - Duration::days(3);
            if three <= today && today < d.due {
                out.push(Alarm {
                    deadline: d.clone(),
                    kind: AlarmKind::ThreeDaysBefore,
                    on: three,
                });
            }
            if today == d.due {
                out.push(Alarm {
                    deadline: d.clone(),
                    kind: AlarmKind::Today,
                    on: d.due,
                });
            }
        }
        out
    }
}
