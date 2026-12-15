// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// T-L3-05（画面が生成した型で描ける：命令の名前と fixtures）。

// 生成物（bindings.ts）の命令の集合が app-tauri の handler と一致すること。知らせの名前が app-client の EVENT_NAMES と一致すること。
// 失敗は線上の形 {number, args} から AppError に包まれること（第1章 10.3）。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { EVENT_NAMES, commands } from '../src/lib/bindings';
import { AppError, setInvoke, toAppError } from '../src/lib/runtime';
import { dispatch, on } from '../src/lib/events';
import { store } from '../src/lib/store.svelte';

const ROOT = join(__dirname, '..', '..');

describe('commands', () => {
  it('equals the set in app-tauri commands.rs generate_handler!', () => {
    const rs = readFileSync(join(ROOT, 'dev', 'src', 'app-tauri', 'src', 'commands.rs'), 'utf8');
    const start = rs.indexOf('generate_handler![');
    const body = rs.slice(start, rs.indexOf(']', start));
    const names = body
      .replace('generate_handler![', '')
      .split(',')
      .map((s) => s.trim())
      .filter(Boolean)
      .sort();
    expect(Object.keys(commands).sort()).toEqual(names);
  });
  it('every generated function invokes its own command name', async () => {
    const seen: string[] = [];
    setInvoke(async (cmd) => {
      seen.push(cmd);
      return undefined as never;
    });
    for (const [name, f] of Object.entries(commands)) {
      await (f as (...a: unknown[]) => Promise<unknown>)();
      expect(seen.at(-1)).toBe(name);
    }
  });
  it('wraps failures as AppError with the ledger number and args', async () => {
    setInvoke(async () => {
      throw toAppError({ number: 'REF-013', args: [{ Text: 'x' }] });
    });
    await expect(commands.get_terms()).rejects.toMatchObject({ number: 'REF-013', args: [{ Text: 'x' }] });
    expect(toAppError('STO-006')).toBeInstanceOf(AppError);
    expect(toAppError(new Error('boom')).number).toBe('INP-000');
  });
});

describe('events', () => {
  it('names match EVENT_NAMES and reach the store', () => {
    const rs = readFileSync(join(ROOT, 'dev', 'src', 'app-client', 'src', 'events.rs'), 'utf8');
    for (const n of EVENT_NAMES) expect(rs).toContain(`"${n}"`);
    const got: string[] = [];
    const off = on('progress', (e) => got.push(e.kind));
    dispatch({ kind: 'progress', op: 'export', done: 1, total: 3, eta_secs: 10 });
    store.receive({ kind: 'progress', op: 'export', done: 1, total: 3, eta_secs: 10 });
    expect(got).toEqual(['progress']);
    expect(store.progress).toEqual({ op: 'export', done: 1, total: 3, eta_secs: 10 });
    store.receive({ kind: 'progress', op: 'export', done: 3, total: 3, eta_secs: 0 });
    expect(store.progress).toBeNull();
    off();
    dispatch({ kind: 'progress', op: 'export', done: 2, total: 3, eta_secs: 10 });
    expect(got).toEqual(['progress']);
  });
  it('notices become banners that stay until closed; save failure always shows', () => {
    store.banners = [];
    // 差し込みは名 → 値（段1設計 決め28）
    store.receive({
      kind: 'notice',
      key: 'notice.free_space',
      number: 'STO-031',
      args: { bytes: { Number: 900 } },
    });
    expect(store.banners).toHaveLength(1);
    expect(store.banners[0]!.args).toEqual({ bytes: 900 });
    store.receive({
      kind: 'save_state',
      session: 's',
      saved_at: '2026-10-04T00:00:00Z',
      ok: false,
      error: 'STO-006',
    });
    expect(store.banners).toHaveLength(2);
    // 保存の失敗の帯は理由の番号を添える（第4章 11.3。ui の決め116）
    expect(store.banners[1]!.number).toBe('STO-006');
    store.closeBanner(store.banners[0]!.id);
    expect(store.banners).toHaveLength(1);
    store.receive({ kind: 'update_ready', version: '2026.10.2' });
    expect(store.updateReady).toBe('2026.10.2');
    store.receive({ kind: 'dropped_files', paths: ['/a.jpg'], screen: 'G13' });
    expect(store.dropped).toEqual({ paths: ['/a.jpg'], screen: 'G13' });
  });
  // 割り込みを止める設定（WCAG 2.2.4。第10章 2.6・10。ui の段1設計 決め219）：切ると知らせは帯に出ず（お知らせの画面に
  // だけ残る）、作業や記録を失う恐れのある知らせ（空きの不足・保存の失敗）は出る
  it('the notice banner setting keeps notices off the banner except urgent ones', () => {
    const saved = store.settings;
    try {
      store.banners = [];
      store.settings = [
        { key: 'device.display.notice_banners', value: false, is_default: false, device_scoped: true },
      ];
      store.receive({ kind: 'notice', key: 'notice.capture_arrived', number: null, args: {} });
      expect(store.banners).toHaveLength(0);
      store.receive({ kind: 'notice', key: 'notice.free_space', number: 'STO-031', args: {} });
      expect(store.banners.map((b) => b.key)).toEqual(['notice.free_space']);
      store.receive({
        kind: 'save_state',
        session: 's',
        saved_at: '2026-10-04T00:00:00Z',
        ok: false,
        error: 'STO-006',
      });
      expect(store.banners.map((b) => b.key)).toEqual(['notice.free_space', 'notice.save_failed']);
      // 設定が無い（既定の入）時は今どおり出る
      store.settings = [];
      store.receive({ kind: 'notice', key: 'notice.capture_arrived', number: null, args: {} });
      expect(store.banners).toHaveLength(3);
    } finally {
      store.settings = saved;
      store.banners = [];
    }
  });
});
