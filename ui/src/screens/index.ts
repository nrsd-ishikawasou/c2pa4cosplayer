// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面の一覧（第10章 3.1）。番号 → 部品。
import type { Component } from 'svelte';
import type { Router, ScreenId } from '$lib/router.svelte';
import G01 from './G01.svelte';
import G02 from './G02.svelte';
import G03 from './G03.svelte';
import G04 from './G04.svelte';
import G05 from './G05.svelte';
import G06 from './G06.svelte';
import G07 from './G07.svelte';
import G08 from './G08.svelte';
import G09 from './G09.svelte';
import G10 from './G10.svelte';
import G11 from './G11.svelte';
import G12 from './G12.svelte';
import G13 from './G13.svelte';
import G14 from './G14.svelte';
import G15 from './G15.svelte';
import G16 from './G16.svelte';
import G17 from './G17.svelte';
import G18 from './G18.svelte';
import G19 from './G19.svelte';
import G20 from './G20.svelte';
import G21 from './G21.svelte';
import G22 from './G22.svelte';
import G23 from './G23.svelte';
import G24 from './G24.svelte';
import G25 from './G25.svelte';

export type ScreenProps = { router: Router };

export const screens: Record<ScreenId, Component<ScreenProps>> = {
  G01,
  G02,
  G03,
  G04,
  G05,
  G06,
  G07,
  G08,
  G09,
  G10,
  G11,
  G12,
  G13,
  G14,
  G15,
  G16,
  G17,
  G18,
  G19,
  G20,
  G21,
  G22,
  G23,
  G24,
  G25,
};
