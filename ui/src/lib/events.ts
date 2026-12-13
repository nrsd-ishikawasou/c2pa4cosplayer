// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// B-294：中心からの知らせの購読（名前は app-tauri の TauriSink の7つ。段1設計 2）。

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { EVENT_NAMES, type EventName, type T } from '$lib/bindings';
type AppEvent = T.app_client.events.AppEvent;

type Handler = (e: AppEvent) => void;
type DropHandler = (paths: string[]) => void;

const handlers = new Map<EventName, Set<Handler>>();
const dropHandlers = new Set<DropHandler>();
let unlisteners: UnlistenFn[] = [];

/** 窓に落としたファイル（第10章 DD-10-5・8。OS の落としは Tauri の事件 `tauri://drag-drop` で webview に届く。ui の段1設計
 *  決め156）。 */
export function onDrop(handler: DropHandler): () => void {
  dropHandlers.add(handler);
  return () => dropHandlers.delete(handler);
}

/** 試験では `dispatchDrop` だけ使う。 */
export function dispatchDrop(paths: string[]): void {
  for (const h of [...dropHandlers]) h(paths);
}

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
  for (const name of EVENT_NAMES) {
    unlisteners.push(await listen<AppEvent>(name, (ev) => dispatch(ev.payload)));
  }
  // 落としは中心の事件の後に結ぶ（ここだけが失敗しても、中心の知らせは受けられる。段2設計 DR7）
  unlisteners.push(
    await getCurrentWebview().onDragDropEvent((ev) => {
      if (ev.payload.type === 'drop') dispatchDrop(ev.payload.paths);
    }),
  );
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
