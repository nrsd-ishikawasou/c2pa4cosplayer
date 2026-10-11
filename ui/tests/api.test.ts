// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の名前の集合（B-280〜B-295）が app-tauri の handler と一致すること。知らせの名前が app-client の EVENT_NAMES（殻の TauriSink はそれを読む）と一致すること。
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { AppError, COMMANDS, api, setInvoke } from '../src/lib/api';
import { EVENT_NAMES } from '../src/lib/types';
import { dispatch, on } from '../src/lib/events';
import { store } from '../src/lib/store.svelte';

const ROOT = join(__dirname, '..', '..');

describe('COMMANDS', () => {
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
    expect([...COMMANDS].sort()).toEqual(names);
  });
  it('every api function calls a command in COMMANDS', async () => {
    const seen = new Set<string>();
    setInvoke(async (cmd) => {
      seen.add(cmd);
      return undefined as never;
    });
    for (const f of Object.values(api)) {
      try {
        await (f as (...a: unknown[]) => Promise<unknown>)('x', 'y', 'z', 'w', 'v');
      } catch {
        /* 引数の形は問わない */
      }
    }
    for (const c of seen) expect(COMMANDS).toContain(c);
    expect(seen.size).toBeGreaterThanOrEqual(COMMANDS.length - 1);
  });
  it('wraps failures as AppError with the ledger number', async () => {
    setInvoke(async () => {
      throw new AppError('REF-013');
    });
    await expect(api.getTerms()).rejects.toMatchObject({ number: 'REF-013' });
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
    store.receive({ kind: 'notice', key: 'notice.free_space', number: 'STO-006', args: [{ Number: 900 }] });
    expect(store.banners).toHaveLength(1);
    expect(store.banners[0]!.args).toEqual({ '0': 900 });
    store.receive({ kind: 'save_state', session: 's', saved_at: '2026-10-04T00:00:00Z', ok: false });
    expect(store.banners).toHaveLength(2);
    store.closeBanner(store.banners[0]!.id);
    expect(store.banners).toHaveLength(1);
    store.receive({ kind: 'update_ready', version: '2026.10.2' });
    expect(store.updateReady).toBe('2026.10.2');
    store.receive({ kind: 'dropped_files', paths: ['/a.jpg'], screen: 'G13' });
    expect(store.dropped).toEqual({ paths: ['/a.jpg'], screen: 'G13' });
  });
});
