// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 日付・数値（第10章 5）。証拠に関わる時刻は時差を添える。
import { describe, expect, it } from 'vitest';
import {
  etaParts,
  formatAgo,
  formatBytes,
  formatDate,
  formatDateRange,
  formatList,
  formatNumber,
  formatNumberRange,
  offsetLabel,
} from '../src/lib/format';

describe('formatDate', () => {
  it('adds the UTC offset when asked', () => {
    const s = formatDate('ja', '2026-10-04T03:04:05Z', { withOffset: true, timeZone: 'Asia/Tokyo' });
    expect(s).toContain('UTC+9');
    expect(s).toMatch(/2026/);
    const e = formatDate('en', '2026-10-04T03:04:05Z', { withOffset: true, timeZone: 'America/New_York' });
    expect(e).toContain('UTC-4');
    expect(
      formatDate('zh', '2026-10-04T03:04:05Z', { withOffset: true, timeZone: 'Asia/Kolkata' }),
    ).toContain('UTC+5:30');
  });
  it('returns the input when unparsable and empty for null', () => {
    expect(formatDate('ja', null)).toBe('');
    expect(formatDate('ja', 'not a date')).toBe('not a date');
  });
  it('offset label for UTC', () => {
    expect(offsetLabel(new Date('2026-01-01T00:00:00Z'), 'UTC')).toBe('UTC+0');
  });
  // 暦の日（期限・効力の日）はどの時刻帯でもその日のまま（第1章 10.7。ui の段1設計 決め109 (d)）
  it('keeps a calendar date on its day in any time zone', () => {
    expect(formatDate('en', '2026-12-01', { dateOnly: true, timeZone: 'America/New_York' })).toBe(
      'Dec 1, 2026',
    );
    expect(formatDate('en', '2026-12-01', { timeZone: 'America/New_York' })).toBe('Dec 1, 2026');
    // 時刻つきの字は今のまま地方時に直す
    expect(formatDate('en', '2026-12-01T03:00:00Z', { dateOnly: true, timeZone: 'America/New_York' })).toBe(
      'Nov 30, 2026',
    );
  });
});

describe('numbers', () => {
  it('bytes in 1024 steps', () => {
    expect(formatBytes('en', 512)).toBe('512 B');
    expect(formatBytes('en', 1536)).toBe('1.5 KB');
    expect(formatBytes('en', 2 * 1024 * 1024 * 1024)).toBe('2 GB');
  });
  it('locale number formatting', () => {
    expect(formatNumber('en', 12345)).toBe('12,345');
  });
  it('eta parts', () => {
    expect(etaParts(125)).toEqual({ minutes: 2, seconds: 5 });
    expect(etaParts(null)).toBeNull();
  });
  it('ago', () => {
    const now = new Date('2026-10-04T12:00:00Z');
    expect(formatAgo('en', '2026-10-04T11:30:00Z', now)).toMatch(/30 minutes ago/);
    expect(formatAgo('en', null, now)).toBe('');
  });
});

// ui の決め117（(37)。第10章 5「日付・数値の表記は CLDR の地域のデータ（Intl）による」）
describe('lists_and_ranges', () => {
  it('並べと範囲は CLDR の地域のデータ（Intl）で3言語に描く', () => {
    expect(formatList('ja', ['A', 'B', 'C'])).toBe('A、B、C');
    expect(formatList('zh', ['A', 'B', 'C'])).toBe('A、B和C');
    expect(formatList('en', ['A', 'B', 'C'])).toBe('A, B, and C');
    expect(formatNumberRange('ja', 0.5, 20)).toBe('0.5～20');
    expect(formatNumberRange('en', 0.5, 20)).toBe('0.5–20');
    expect(formatNumberRange('en', 0.005, 0.2, { style: 'percent', maximumFractionDigits: 1 })).toBe(
      '0.5% – 20%',
    );
    expect(formatDateRange('ja', '2026-01-01', '2026-12-31')).toContain('～');
    expect(formatDateRange('en', '2026-01-01', '2026-12-31')).toContain('–');
    // 暦の日はどの時刻帯でもその日（第1章 10.7）
    expect(formatDateRange('en', '2026-01-01', '2026-12-31')).toContain('Dec 31, 2026');
  });
  it('古い WebKitGTK に NumberFormat.formatRange が無い時は2つの数を「–」でつなぐ', () => {
    const proto = Intl.NumberFormat.prototype as unknown as Record<string, unknown>;
    const orig = proto.formatRange;
    delete proto.formatRange;
    try {
      expect(formatNumberRange('en', 0.5, 20)).toBe('0.5–20');
    } finally {
      proto.formatRange = orig;
    }
  });
});
