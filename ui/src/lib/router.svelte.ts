// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面の遷移（第10章 3.2）と、状態ごとに開ける画面（ui.md「画面の収め方」の表。段1設計 3）。

import type { AppState } from './types';

export const SCREENS = [
  'G01',
  'G02',
  'G03',
  'G04',
  'G05',
  'G06',
  'G07',
  'G08',
  'G09',
  'G10',
  'G11',
  'G12',
  'G13',
  'G14',
  'G15',
  'G16',
  'G17',
  'G18',
  'G19',
  'G20',
  'G21',
  'G22',
  'G23',
  'G24',
  'G25',
] as const;
export type ScreenId = (typeof SCREENS)[number];

const ALL: AppState[] = [
  'before_first_run',
  'verify_only',
  'no_consent',
  'normal',
  'over_20_years',
  'below_minimum_version',
  'migration_failed',
  'successor',
];
const WORK: AppState[] = ['normal', 'no_consent'];
const READ: AppState[] = [
  'normal',
  'no_consent',
  'over_20_years',
  'below_minimum_version',
  'migration_failed',
  'successor',
];

/** 開ける状態（ページの表の「開ける状態」の列）。 */
export const OPENABLE: Record<ScreenId, readonly AppState[]> = {
  G01: ['before_first_run'],
  G02: ['before_first_run'],
  G03: ['before_first_run', 'normal'],
  G04: ['before_first_run', 'normal'],
  G05: ['before_first_run', 'normal', 'below_minimum_version'],
  G06: ['before_first_run', 'normal', 'below_minimum_version', 'successor'],
  G07: READ,
  G08: WORK,
  G09: WORK,
  G10: WORK,
  G11: WORK,
  G12: READ,
  G13: ALL,
  G14: WORK,
  G15: READ,
  G16: READ,
  G17: WORK,
  G18: WORK,
  G19: ['normal', 'no_consent', 'over_20_years'],
  G20: READ,
  G21: ALL,
  G22: ALL,
  G23: ALL,
  G24: ALL,
  G25: WORK,
};

/** 読み取り専用の状態（記録を変える入口は押せない）。 */
export const READ_ONLY_STATES: readonly AppState[] = [
  'over_20_years',
  'below_minimum_version',
  'migration_failed',
  'successor',
];

export function canOpen(screen: ScreenId, state: AppState, flags: { termsChanged?: boolean } = {}): boolean {
  if (screen === 'G21' && state === 'before_first_run') return !!flags.termsChanged;
  return OPENABLE[screen].includes(state);
}

/** 起動の時に最初に出す画面（第1章 7、第10章 3.2）。 */
export function firstScreen(
  state: AppState,
  flags: { termsChanged?: boolean; hasIdentity?: boolean } = {},
): ScreenId {
  if (flags.termsChanged && state !== 'before_first_run') return 'G02';
  switch (state) {
    case 'before_first_run':
      return flags.hasIdentity ? 'G04' : 'G01';
    case 'verify_only':
      return 'G13';
    case 'below_minimum_version':
      return 'G21';
    default:
      return 'G07';
  }
}

/** 左のナビ（DD-10-3）。下端は設定・ヘルプ。 */
export const NAV: { id: ScreenId; key: string; icon: string }[] = [
  { id: 'G07', key: 'nav.home', icon: 'home' },
  { id: 'G25', key: 'nav.editor', icon: 'edit' },
  { id: 'G08', key: 'nav.export', icon: 'export' },
  { id: 'G12', key: 'nav.works', icon: 'works' },
  { id: 'G15', key: 'nav.cases', icon: 'cases' },
  { id: 'G13', key: 'nav.verify', icon: 'verify' },
];
export const NAV_BOTTOM: { id: ScreenId; key: string; icon: string }[] = [
  { id: 'G20', key: 'nav.settings', icon: 'settings' },
  { id: 'G22', key: 'nav.help', icon: 'help' },
];

export type Params = Record<string, unknown>;

export class Router {
  current = $state<ScreenId>('G01');
  params = $state<Params>({});
  private stack: { screen: ScreenId; params: Params }[] = [];
  private state: () => AppState;
  private flags: () => { termsChanged?: boolean };

  constructor(state: () => AppState, flags: () => { termsChanged?: boolean } = () => ({})) {
    this.state = state;
    this.flags = flags;
  }

  canOpen(screen: ScreenId): boolean {
    return canOpen(screen, this.state(), this.flags());
  }

  /** 開けない画面は無視して false。 */
  go(screen: ScreenId, params: Params = {}): boolean {
    if (!this.canOpen(screen)) return false;
    if (screen !== this.current) this.stack.push({ screen: this.current, params: this.params });
    this.current = screen;
    this.params = params;
    return true;
  }

  /** 履歴を残さず置き換える（段の進み）。 */
  replace(screen: ScreenId, params: Params = {}): boolean {
    if (!this.canOpen(screen)) return false;
    this.current = screen;
    this.params = params;
    return true;
  }

  back(): boolean {
    const prev = this.stack.pop();
    if (!prev) return false;
    this.current = prev.screen;
    this.params = prev.params;
    return true;
  }

  depth(): number {
    return this.stack.length;
  }
}

/** 複数の段がある作業の段（第10章 2.6「段階の表示」）。 */
export const STEPS: Partial<Record<ScreenId, { keys: string[]; index: number }>> = {
  G02: { keys: ['g02.step', 'g03.step', 'g04.step', 'g05.step'], index: 0 },
  G03: { keys: ['g02.step', 'g03.step', 'g04.step', 'g05.step'], index: 1 },
  G04: { keys: ['g02.step', 'g03.step', 'g04.step', 'g05.step'], index: 2 },
  G05: { keys: ['g02.step', 'g03.step', 'g04.step', 'g05.step'], index: 3 },
  G08: { keys: ['g08.step', 'g09.step', 'g10.step', 'g11.step'], index: 0 },
  G09: { keys: ['g08.step', 'g09.step', 'g10.step', 'g11.step'], index: 1 },
  G10: { keys: ['g08.step', 'g09.step', 'g10.step', 'g11.step'], index: 2 },
  G11: { keys: ['g08.step', 'g09.step', 'g10.step', 'g11.step'], index: 3 },
};
