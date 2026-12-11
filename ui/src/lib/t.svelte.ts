// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面から呼ぶ文言の関数（store.lang に追従）。
import { store } from './store.svelte';
import { errorParts, translate, LANG_ATTR } from './i18n';
import type { T } from './bindings';

export function t(key: string, args: Record<string, unknown> = {}): string {
  return translate(store.lang, key, args);
}

/** 履歴の段の説明（第4章 10.3。core-work の段1設計 決め38）：今の言語で「どの写真に：何を」の文にする。 */
export function stepText(l: T.core_work.history.StepLabel): string {
  const what = t(l.key, l.args ?? {});
  switch (l.scope.kind) {
    case 'photo':
      return t('core.work.step.scope.photo', { name: l.scope.name, what });
    case 'photos':
      return t('core.work.step.scope.photos', { count: l.scope.count, what });
    case 'all':
      return t('core.work.step.scope.all', { what });
    default:
      return what;
  }
}

/** 書き出しの型の名（第10章 5。ui の段1設計 決め84）：組み込みの型は文言 `preset.<serde の名>`、自分で決めた型はその名。 */
export function presetLabel(p: T.core_work.presets.PresetId): string {
  return typeof p === 'string' ? t(`preset.${p}`) : p.custom;
}

export function err(number: string) {
  return errorParts(store.lang, number);
}

export function langAttr(): string {
  return LANG_ATTR[store.lang];
}
