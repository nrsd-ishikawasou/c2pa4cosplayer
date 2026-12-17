// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面の収め方の表（ui.md）× 8状態、遷移（第10章 3.2）。
// T-L3-01（遷移）。
import { describe, expect, it } from 'vitest';
import {
  APP_STATES,
  OPENABLE,
  READ_ONLY_STATES,
  Router,
  SCREENS,
  canOpen,
  firstScreen,
} from '../src/lib/router.svelte';
import type { T } from '../src/lib/bindings';
type AppState = T.app_client.AppState;

describe('canOpen', () => {
  it('covers every screen for every state', () => {
    for (const s of SCREENS) for (const st of APP_STATES) expect(typeof canOpen(s, st)).toBe('boolean');
  });
  it('G-13, G-22〜G-24 open in every state', () => {
    for (const st of APP_STATES)
      for (const s of ['G13', 'G22', 'G23', 'G24'] as const) expect(canOpen(s, st)).toBe(true);
  });
  it('G-21 before first run only when the terms changed', () => {
    expect(canOpen('G21', 'before_first_run')).toBe(false);
    expect(canOpen('G21', 'before_first_run', { termsChanged: true })).toBe(true);
    expect(canOpen('G21', 'normal')).toBe(true);
  });
  it('work screens (G-08〜G-11, G-14, G-17, G-18, G-25) only in normal and no_consent', () => {
    for (const s of ['G08', 'G09', 'G10', 'G11', 'G14', 'G17', 'G18', 'G25'] as const) {
      expect(OPENABLE[s]).toEqual(['normal', 'no_consent']);
      for (const st of READ_ONLY_STATES) expect(canOpen(s, st)).toBe(false);
    }
  });
  it('first-run screens', () => {
    expect(canOpen('G01', 'before_first_run')).toBe(true);
    expect(canOpen('G01', 'normal')).toBe(false);
    expect(canOpen('G06', 'successor')).toBe(true);
    expect(canOpen('G05', 'successor')).toBe(false);
    expect(canOpen('G05', 'below_minimum_version')).toBe(true);
    // 同意しなくても止めるのは参照情報の取得だけ、20年超で止めるのは C2PA署名と書き出しの始まりだけ（app-client の決め165）
    expect(canOpen('G04', 'no_consent')).toBe(true);
    expect(canOpen('G05', 'no_consent')).toBe(true);
    expect(canOpen('G05', 'over20_years')).toBe(true);
    expect(canOpen('G06', 'no_consent')).toBe(true);
    expect(canOpen('G19', 'over20_years')).toBe(true);
    expect(canOpen('G19', 'below_minimum_version')).toBe(false);
  });
  it('verify_only reaches only the stateless screens', () => {
    const open = SCREENS.filter((s) => canOpen(s, 'verify_only'));
    expect(open).toEqual(['G13', 'G21', 'G22', 'G23', 'G24']);
  });
});

describe('firstScreen', () => {
  it('follows 第1章 7 and 第10章 3.2', () => {
    expect(firstScreen('before_first_run')).toBe('G01');
    expect(firstScreen('before_first_run', { hasIdentity: true })).toBe('G04');
    expect(firstScreen('verify_only')).toBe('G13');
    expect(firstScreen('normal')).toBe('G07');
    expect(firstScreen('normal', { termsChanged: true })).toBe('G02');
    expect(firstScreen('below_minimum_version')).toBe('G21');
    expect(firstScreen('successor')).toBe('G07');
  });
});

describe('Router', () => {
  function mk(state: AppState) {
    return new Router(() => state);
  }
  it('refuses screens the state cannot open and keeps history', () => {
    const r = mk('normal');
    r.replace('G07');
    expect(r.go('G01')).toBe(false);
    expect(r.current).toBe('G07');
    expect(r.go('G08', { paths: ['a'] })).toBe(true);
    expect(r.params).toEqual({ paths: ['a'] });
    expect(r.depth()).toBe(1);
    expect(r.back()).toBe(true);
    expect(r.current).toBe('G07');
    expect(r.back()).toBe(false);
  });
  it('export flow G-08 → G-09 → G-10 → G-11 replaces without history', () => {
    const r = mk('normal');
    r.replace('G07');
    r.go('G08');
    r.replace('G09');
    r.replace('G10');
    r.replace('G11');
    expect(r.depth()).toBe(1);
    r.back();
    expect(r.current).toBe('G07');
  });
  it('read-only states can open home, works, cases, settings, notices', () => {
    for (const st of READ_ONLY_STATES) {
      const r = mk(st);
      for (const s of ['G07', 'G12', 'G15', 'G16', 'G20', 'G21'] as const) expect(r.canOpen(s)).toBe(true);
    }
  });
});
