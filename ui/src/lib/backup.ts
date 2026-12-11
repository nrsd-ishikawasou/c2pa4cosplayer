// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 控えの置き場の名（種類と名）。G-05「控えを作る」と G-07「ホーム」の上端が同じ書き方で示す（ui の段1設計 決め100 (d)）。
import type { T } from './bindings';
import { t } from './t.svelte';

type Detected = T.core_backup.destinations.Detected;
type Dest = T.core_backup.destinations.Dest;

export function destLabel(d: Detected | Dest): string {
  if (d.kind === 'removable') return `${t('g05.kind_removable')}: ${d.label}`;
  if (d.kind === 'cloud_folder') return `${t('g05.kind_cloud')}: ${d.provider}`;
  return `${t('g05.kind_device')}: ${d.device_id}`;
}
