// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// B-294：中心からの知らせの購読（名前は app-tauri の TauriSink の7つ。段1設計 2）。

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { AppEvent, EventName } from './types';

type Handler = (e: AppEvent) => void;

const handlers = new Map<EventName, Set<Handler>>();
let unlisteners: UnlistenFn[] = [];

/** 画面の側の購読。 */
export function on(name: EventName, handler: Handler): () => void {
  let set = handlers.get(name);
  if (!set) {
    set = new Set();
    handlers.set(name, set);
  }
  set.add(handler);
  return () => set!.delete(handler);
}

/** Tauri の event を1回だけ結ぶ。試験では `dispatch` だけ使う。 */
export async function connect(): Promise<void> {
  if (unlisteners.length) return;
  for (const name of [
    'progress',
    'notice',
    'save_state',
    'update_ready',
    'startup_prompt',
    'dropped_files',
    'peer_event',
  ] as const) {
    unlisteners.push(await listen<AppEvent>(name, (ev) => dispatch(ev.payload)));
  }
}

export function disconnect(): void {
  for (const u of unlisteners) u();
  unlisteners = [];
}

export function dispatch(e: AppEvent): void {
  const set = handlers.get(e.kind);
  if (!set) return;
  for (const h of [...set]) h(e);
}
