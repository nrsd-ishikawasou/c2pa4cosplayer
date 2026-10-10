// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// キーの割り当て（第4章 9.2・9.3）。
import { describe, expect, it } from 'vitest';
import { actionFor, detectPlatform, isTyping, shortcutLabel } from '../src/lib/keymap';

const k = (
  key: string,
  mods: Partial<{ ctrlKey: boolean; metaKey: boolean; shiftKey: boolean; altKey: boolean }> = {},
) => ({
  key,
  ctrlKey: false,
  metaKey: false,
  shiftKey: false,
  altKey: false,
  ...mods,
});

describe('actionFor', () => {
  it('Windows/Linux use Ctrl, macOS uses Command', () => {
    expect(actionFor(k('z', { ctrlKey: true }), 'other')).toBe('undo');
    expect(actionFor(k('z', { metaKey: true }), 'other')).toBeNull();
    expect(actionFor(k('z', { metaKey: true }), 'mac')).toBe('undo');
    expect(actionFor(k('z', { metaKey: true, shiftKey: true }), 'mac')).toBe('redo');
    expect(actionFor(k('y', { ctrlKey: true }), 'other')).toBe('redo');
    expect(actionFor(k('y', { metaKey: true }), 'mac')).toBeNull();
  });
  it('save, copy, paste, duplicate, select all, deselect, delete', () => {
    expect(actionFor(k('s', { ctrlKey: true }), 'other')).toBe('save');
    expect(actionFor(k('c', { ctrlKey: true }), 'other')).toBe('copy');
    expect(actionFor(k('v', { ctrlKey: true }), 'other')).toBe('paste');
    expect(actionFor(k('d', { ctrlKey: true }), 'other')).toBe('duplicate');
    expect(actionFor(k('a', { ctrlKey: true }), 'other')).toBe('select_all');
    expect(actionFor(k('Escape'), 'other')).toBe('deselect');
    expect(actionFor(k('Delete'), 'mac')).toBe('delete');
  });
  it('zoom keys and the compare key', () => {
    expect(actionFor(k('+', { ctrlKey: true }), 'other')).toBe('zoom_in');
    expect(actionFor(k('-', { ctrlKey: true }), 'other')).toBe('zoom_out');
    expect(actionFor(k('0', { ctrlKey: true }), 'other')).toBe('zoom_fit');
    expect(actionFor(k('1', { metaKey: true }), 'mac')).toBe('zoom_actual');
    expect(actionFor(k('\\'), 'other')).toBe('compare');
    expect(actionFor(k('¥'), 'mac')).toBe('compare');
  });
  it('arrow keys nudge', () => {
    expect(actionFor(k('ArrowUp'), 'other')).toBe('nudge_up');
    expect(actionFor(k('ArrowRight', { shiftKey: true }), 'other')).toBe('nudge_right');
  });
  it('labels follow the OS', () => {
    expect(shortcutLabel('undo', 'mac')).toBe('Command+Z');
    expect(shortcutLabel('redo', 'other')).toBe('Ctrl+Shift+Z / Ctrl+Y');
  });
  it('detects the platform and typing targets', () => {
    expect(detectPlatform({ platform: 'MacIntel' })).toBe('mac');
    expect(detectPlatform({ platform: 'Win32' })).toBe('other');
    const input = document.createElement('input');
    expect(isTyping(input)).toBe(true);
    expect(isTyping(document.createElement('div'))).toBe(false);
    expect(isTyping(null)).toBe(false);
  });
});
