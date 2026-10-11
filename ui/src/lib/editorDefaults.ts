// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import type { T } from '$lib/bindings';

/** 新しい文字の層の書式（core-render `TextStyle::default()` と同じ値。第4章 7.2）。 */
export function defaultTextStyle(): T.core_render.style.TextStyle_Deserialize {
  return {
    fonts: [],
    weight: null,
    size_ratio: 0.03,
    color: 'auto',
    align: 'start',
    line_height: 1.3,
    letter_spacing: 0,
    outline: { width: 0.06, color: null },
    shadow: null,
    plate: null,
    direction: 'horizontal',
    tcy: false,
    rotation: 0,
    opacity: 1,
  };
}
