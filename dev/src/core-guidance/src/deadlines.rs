// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

//! 手続の期限（第7章 6.3。B-202）。`deadlines.json` の規則、暦日・営業日、VTODO の `.ics`。

use std::collections::BTreeMap;

use core_ref::bundle::{Deadline as Rule, Text3};
use serde::{Deserialize, Serialize};
use time::{Date, Duration, Weekday};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Filed,
    CounterNotice,
    Response,
}

impl Trigger {
    pub fn key(self) -> &'static str {
        match self {
            Trigger::Filed => "filed",
            Trigger::CounterNotice => "counter_notice",
            Trigger::Response => "response",
        }
    }
    pub fn parse(s: &str) -> Option<Trigger> {
        match s {
            "filed" => Some(Trigger::Filed),
            "counter_notice" => Some(Trigger::CounterNotice),
            "response" => Some(Trigger::Response),
            _ => None,
        }
    }
}

/// 期限を数える起点（呼ぶ側が状況の行から作る）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadlineEvent {
    pub trigger: Trigger,
    pub at: Date,
    pub country: String,
    /// `platform`・`cdn`・`hosting`。規則の `venue_kind` が `*` なら何でも合う。
    pub venue_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DeadlineDue {
    pub id: String,
    pub due: Date,
    pub trigger: Trigger,
    pub country: String,
    pub days: u32,
    pub unit: String,
    pub basis: String,
    pub text: Text3,
    /// 過ぎた時の対応の文言の鍵（事業者への問い合わせ、専門家への相談。6.3）。
    pub overdue_advice_key: String,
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

impl Deadlines {
    /// B-202：規則は `country` と `trigger` が合い、`venue_kind` が合うか `*` の行。
    pub fn deadlines(
        events: &[DeadlineEvent],
        rules: &[Rule],
        holidays: &BTreeMap<String, Vec<String>>,
        calendar: &dyn DeadlineCalendar,
    ) -> Vec<DeadlineDue> {
        let mut out = Vec::new();
        for e in events {
            for r in rules {
                let trig = Trigger::parse(&r.trigger);
                if trig != Some(e.trigger)
                    || !r.country.eq_ignore_ascii_case(&e.country)
                    || !(r.venue_kind == "*" || r.venue_kind == e.venue_kind)
                {
                    continue;
                }
                out.push(DeadlineDue {
                    id: r.id.clone(),
                    due: calendar.due(e.at, r.days, &r.unit, &r.country, holidays),
                    trigger: e.trigger,
                    country: r.country.clone(),
                    days: r.days,
                    unit: r.unit.clone(),
                    basis: r.basis.clone(),
                    text: r.text.clone(),
                    overdue_advice_key: format!("guidance.deadline.overdue.{}", r.id),
                });
            }
        }
        out.sort_by(|a, b| a.due.cmp(&b.due).then(a.id.cmp(&b.id)));
        out
    }

    /// B-202：iCalendar（VTODO と VALARM の3日前・当日）。
    pub fn ics(
        case_id: &str,
        deadlines: &[DeadlineDue],
        lang: core_common::text::Lang,
        app_version: &str,
        now: time::OffsetDateTime,
    ) -> Vec<u8> {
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
            lines.push("BEGIN:VTODO".into());
            lines.push(format!("UID:{case_id}-{}@c2pa4cosplayer.nrsd.jp", d.id));
            lines.push(format!("DTSTAMP:{stamp}"));
            lines.push(format!("DUE;VALUE=DATE:{}", date_text(d.due)));
            lines.push(format!("SUMMARY:{}", ics_escape(summary)));
            lines.push(format!("DESCRIPTION:{}", ics_escape(&d.basis)));
            for trig in ["-P3D", "PT0S"] {
                lines.push("BEGIN:VALARM".into());
                lines.push("ACTION:DISPLAY".into());
                lines.push(format!("TRIGGER;RELATED=END:{trig}"));
                lines.push(format!("DESCRIPTION:{}", ics_escape(summary)));
                lines.push("END:VALARM".into());
            }
            lines.push("END:VTODO".into());
        }
        lines.push("END:VCALENDAR".into());
        let mut s = String::new();
        for l in lines {
            s.push_str(&fold(&l));
            s.push_str("\r\n");
        }
        s.into_bytes()
    }

    /// B-202：当日と3日前に当たる期限。
    pub fn alarms_due(today: Date, deadlines: &[DeadlineDue]) -> Vec<(DeadlineDue, AlarmKind)> {
        let mut out = Vec::new();
        for d in deadlines {
            if d.due == today {
                out.push((d.clone(), AlarmKind::Today));
            } else if d.due - Duration::days(3) == today {
                out.push((d.clone(), AlarmKind::ThreeDaysBefore));
            }
        }
        out
    }

    /// 「期限まで〇日」（負なら過ぎた日数）。
    pub fn days_left(today: Date, due: Date) -> i64 {
        (due - today).whole_days()
    }
}
