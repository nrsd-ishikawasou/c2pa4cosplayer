// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// キーの割り当て（第4章 9.2・9.3）。OS の慣習に合わせる。文字の入力中は入力のキーを優先する。

export type Platform = 'mac' | 'other';

export type Action =
  | 'undo'
  | 'redo'
  | 'save'
  | 'copy'
  | 'paste'
  | 'duplicate'
  | 'select_all'
  | 'deselect'
  | 'delete'
  | 'zoom_in'
  | 'zoom_out'
  | 'zoom_fit'
  | 'zoom_actual'
  | 'compare'
  | 'nudge_up'
  | 'nudge_down'
  | 'nudge_left'
  | 'nudge_right';

export function detectPlatform(nav: { platform?: string; userAgent?: string } = navigator): Platform {
  const p = `${nav.platform ?? ''} ${nav.userAgent ?? ''}`.toLowerCase();
  return p.includes('mac') ? 'mac' : 'other';
}

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/** 文字の入力中（入力の欄に焦点）か。 */
export function isTyping(target: EventTarget | null): boolean {
  const el = target as HTMLElement | null;
  if (!el || !el.tagName) return false;
  const tag = el.tagName.toLowerCase();
  return tag === 'input' || tag === 'textarea' || tag === 'select' || el.isContentEditable === true;
}

/** キーから操作へ。当たらなければ null。`\` は押す間だけの比較（9.2）。 */
export function actionFor(e: KeyLike, platform: Platform): Action | null {
  const mod = platform === 'mac' ? e.metaKey : e.ctrlKey;
  const k = e.key.length === 1 ? e.key.toLowerCase() : e.key;
  if (mod) {
    if (k === 'z') return e.shiftKey ? 'redo' : 'undo';
    if (k === 'y' && platform !== 'mac') return 'redo';
    if (k === 's') return 'save';
    if (k === 'c') return 'copy';
    if (k === 'v') return 'paste';
    if (k === 'd') return 'duplicate';
    if (k === 'a') return 'select_all';
    if (k === '+' || k === '=' || k === ';') return 'zoom_in';
    if (k === '-') return 'zoom_out';
    if (k === '0') return 'zoom_fit';
    if (k === '1') return 'zoom_actual';
    return null;
  }
  switch (e.key) {
    case 'Escape':
      return 'deselect';
    case 'Delete':
    case 'Backspace':
      return 'delete';
    case 'ArrowUp':
      return 'nudge_up';
    case 'ArrowDown':
      return 'nudge_down';
    case 'ArrowLeft':
      return 'nudge_left';
    case 'ArrowRight':
      return 'nudge_right';
    case '\\':
    case '¥':
      return 'compare';
    default:
      return null;
  }
}

/** 表示用（第4章 9.3 の表）。 */
export function shortcutLabel(action: Action, platform: Platform): string {
  const m = platform === 'mac' ? 'Command' : 'Ctrl';
  const table: Record<Action, string> = {
    undo: `${m}+Z`,
    redo: platform === 'mac' ? 'Command+Shift+Z' : 'Ctrl+Shift+Z / Ctrl+Y',
    save: `${m}+S`,
    copy: `${m}+C`,
    paste: `${m}+V`,
    duplicate: `${m}+D`,
    select_all: `${m}+A`,
    deselect: 'Esc',
    delete: 'Delete',
    zoom_in: `${m}++`,
    zoom_out: `${m}+-`,
    zoom_fit: `${m}+0`,
    zoom_actual: `${m}+1`,
    compare: '\\',
    nudge_up: '↑',
    nudge_down: '↓',
    nudge_left: '←',
    nudge_right: '→',
  };
  return table[action];
}
