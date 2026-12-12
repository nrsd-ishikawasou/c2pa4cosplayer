// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 日付・時刻・数値の表示（第10章 5）。記録は UTC の ISO 8601、表示は Intl。証拠に関わる時刻は時差を必ず添える。

import { LOCALE } from './i18n';
import type { Lang } from '$lib/lang';

/** `UTC+9`・`UTC-5:30` の形。 */
export function offsetLabel(date: Date, timeZone?: string): string {
  const tz = timeZone ?? Intl.DateTimeFormat().resolvedOptions().timeZone;
  const parts = new Intl.DateTimeFormat('en-US', { timeZone: tz, timeZoneName: 'longOffset' }).formatToParts(
    date,
  );
  const raw = parts.find((p) => p.type === 'timeZoneName')?.value ?? 'GMT';
  // "GMT+09:00" → "UTC+9"、"GMT" → "UTC+0"、"GMT-05:30" → "UTC-5:30"
  const m = /GMT([+-])(\d{2}):(\d{2})/.exec(raw);
  if (!m) return 'UTC+0';
  const h = String(Number(m[2]));
  return m[3] === '00' ? `UTC${m[1]}${h}` : `UTC${m[1]}${h}:${m[3]}`;
}

/** 暦の日の字（`2026-12-01`。期限・効力の日。時刻を持たない）。 */
const CALENDAR_DATE = /^(\d{4})-(\d{2})-(\d{2})$/;

/** 日時（証拠に関わる物は `withOffset`）。読めない文字列はそのまま返す。 */
export function formatDate(
  lang: Lang,
  iso: string | null | undefined,
  opts: { withOffset?: boolean; dateOnly?: boolean; timeZone?: string } = {},
): string {
  if (!iso) return '';
  // 暦の日は中心が端末の地方時の日で作った字。どの時刻帯でもその日のまま描く（第1章 10.7。段1設計 決め109 (d)）
  const day = CALENDAR_DATE.exec(iso);
  if (day) {
    const at = new Date(Date.UTC(Number(day[1]), Number(day[2]) - 1, Number(day[3])));
    return new Intl.DateTimeFormat(LOCALE[lang], { dateStyle: 'medium', timeZone: 'UTC' }).format(at);
  }
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const f = new Intl.DateTimeFormat(LOCALE[lang], {
    dateStyle: 'medium',
    ...(opts.dateOnly ? {} : { timeStyle: 'short' }),
    timeZone: opts.timeZone,
  });
  const text = f.format(d);
  return opts.withOffset ? `${text} (${offsetLabel(d, opts.timeZone)})` : text;
}

export function formatNumber(lang: Lang, n: number, opts: Intl.NumberFormatOptions = {}): string {
  return new Intl.NumberFormat(LOCALE[lang], opts).format(n);
}

/** 値の並び（CLDR の並べ方。ja「A、B、C」、en「A, B, and C」。第10章 5。ui の決め117）。 */
export function formatList(lang: Lang, items: string[]): string {
  return new Intl.ListFormat(LOCALE[lang], { type: 'conjunction' }).format(items);
}

/**
 * 数の範囲（CLDR。ja「0.5～20」、en「0.5–20」）。`formatRange` の無い古い WebKitGTK（MDN の互換の表で Safari 15.4 から）
 * では2つの数を「–」でつなぐ（ui の段2設計 UK39）。
 */
export function formatNumberRange(
  lang: Lang,
  a: number,
  b: number,
  opts: Intl.NumberFormatOptions = {},
): string {
  // `formatRange` は ES2023 の口で、ui の TypeScript の lib の型に無い
  const f = new Intl.NumberFormat(LOCALE[lang], opts) as Intl.NumberFormat & {
    formatRange?: (x: number, y: number) => string;
  };
  return typeof f.formatRange === 'function' ? f.formatRange(a, b) : `${f.format(a)}–${f.format(b)}`;
}

/** 日付の範囲（CLDR。暦の日の字は `formatDate` と同じくその日のまま）。読めない字は2つの `formatDate` を「–」でつなぐ。 */
export function formatDateRange(
  lang: Lang,
  from: string | null | undefined,
  to: string | null | undefined,
): string {
  const at = (iso: string | null | undefined): Date | null => {
    if (!iso) return null;
    const day = CALENDAR_DATE.exec(iso);
    const d = day ? new Date(Date.UTC(Number(day[1]), Number(day[2]) - 1, Number(day[3]))) : new Date(iso);
    return Number.isNaN(d.getTime()) ? null : d;
  };
  const a = at(from);
  const b = at(to);
  if (!a || !b) return `${formatDate(lang, from)}–${formatDate(lang, to)}`;
  // 暦の日だけの時は UTC の日で描く（どの時刻帯でもその日。第1章 10.7）
  const calendar = CALENDAR_DATE.test(from ?? '') && CALENDAR_DATE.test(to ?? '');
  return new Intl.DateTimeFormat(LOCALE[lang], {
    dateStyle: 'medium',
    timeZone: calendar ? 'UTC' : undefined,
  }).formatRange(a, b);
}

/** バイト数（1,024 の段階）。 */
export function formatBytes(lang: Lang, bytes: number): string {
  const units = ['B', 'KB', 'MB', 'GB', 'TB'];
  let v = bytes;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${formatNumber(lang, v, { maximumFractionDigits: i === 0 ? 0 : 1 })} ${units[i]}`;
}

/** 「〇分前」（Time Machine の形。第10章 G-07）。 */
export function formatAgo(lang: Lang, iso: string | null | undefined, now: Date = new Date()): string {
  if (!iso) return '';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  const sec = Math.max(0, Math.round((now.getTime() - d.getTime()) / 1000));
  const rtf = new Intl.RelativeTimeFormat(LOCALE[lang], { numeric: 'always' });
  if (sec < 60) return rtf.format(-sec, 'second');
  if (sec < 3600) return rtf.format(-Math.round(sec / 60), 'minute');
  if (sec < 86400) return rtf.format(-Math.round(sec / 3600), 'hour');
  return rtf.format(-Math.round(sec / 86400), 'day');
}

/** 残りの見込み（秒 → 「約 N 分」の素）。 */
export function etaParts(etaSecs: number | null | undefined): { minutes: number; seconds: number } | null {
  if (etaSecs === null || etaSecs === undefined) return null;
  return { minutes: Math.floor(etaSecs / 60), seconds: etaSecs % 60 };
}
