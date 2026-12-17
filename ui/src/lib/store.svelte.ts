// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 画面の側の状態（段1設計 2）。記録は持たない（第1章 6.1）。入力の途中の値だけ画面ごとに置く。

import type { T } from '$lib/bindings';
type AppEvent = T.app_client.events.AppEvent;
type AppState = T.app_client.AppState;
import type { Lang } from '$lib/lang';
import { showsBanner } from '$lib/notices';
type NoticeItem = T.app_client.notices.NoticeItem;
type SettingView = T.app_client.commands.settings.SettingView;
type StartupState = T.app_client.commands.startup.StartupState;

export interface ProgressState {
  op: string;
  done: number;
  total: number;
  eta_secs: number | null;
}

export interface BannerItem {
  id: number;
  key: string;
  number: string | null;
  args: Record<string, string | number>;
}

let bannerSeq = 0;

export class AppStore {
  startup = $state<StartupState | null>(null);
  lang = $state<Lang>('ja');
  settings = $state<SettingView[]>([]);
  notices = $state<NoticeItem[]>([]);
  /** 画面ごとの入力の途中の値。 */
  screens = $state<Record<string, Record<string, unknown>>>({});
  progress = $state<ProgressState | null>(null);
  banners = $state<BannerItem[]>([]);
  updateReady = $state<string | null>(null);
  /** 自動の保存の成否と失敗の理由の番号（第4章 11.3。ui の決め116）。 */
  saveState = $state<{ session: string; saved_at: string; ok: boolean; error: string | null } | null>(null);
  /** 作業の最中（書き出し・登録・控え）は「今すぐ再起動して更新」を押せない（第10章 G-21）。 */
  busy = $state<string | null>(null);
  /** 落とされたファイル（画面が受け取る）。 */
  dropped = $state<{ paths: string[]; screen: string | null } | null>(null);
  startupPrompt = $state<'passphrase' | null>(null);
  /** 長い処理の途中の閉じるで、殻が閉じるを止めて確かめを頼んだ（`close_blocked`。第1章 10.5。決め245）。 */
  closeBlocked = $state(false);
  peerEvents = $state<AppEvent[]>([]);
  /**
   * この端末の記録を消して消せなかった物（場所と理由）。空でない間は App が画面・ナビ・帯の代わりに一覧と「終了する」だけを
   * 描く（第9章 2.3 の4・5。ui の段1設計 決め148・WF6）。
   */
  wipeFailed = $state<[string, string][]>([]);

  get appState(): AppState {
    return this.startup?.state ?? 'before_first_run';
  }

  setting<T = unknown>(key: string): T | undefined {
    return this.settings.find((s) => s.key === key)?.value as T | undefined;
  }

  screen<T extends Record<string, unknown>>(id: string, init: () => T): T {
    if (!this.screens[id]) this.screens[id] = init();
    return this.screens[id] as T;
  }

  clearScreen(id: string) {
    delete this.screens[id];
  }

  /** 知らせを受ける（events.on から）。 */
  receive(e: AppEvent) {
    switch (e.kind) {
      case 'progress':
        this.progress =
          e.done >= e.total && e.total > 0
            ? null
            : { op: e.op, done: e.done, total: e.total, eta_secs: e.eta_secs };
        break;
      case 'notice': {
        // 差し込みは名 → 値（文言の `{n}`・`{version}` に当てる。段1設計 決め28）
        const args: Record<string, string | number> = {};
        for (const [name, a] of Object.entries(e.args ?? {})) {
          args[name] = (a as { Text?: string }).Text ?? (a as { Number?: number }).Number ?? '';
        }
        // 知らせの帯を切った時は帯に出さず読み上げもしない（G-21 にだけ残る）。緊急の知らせは出す（決め219）
        if (showsBanner(e.key, this.setting<boolean>('device.display.notice_banners')))
          this.banners = [...this.banners, { id: ++bannerSeq, key: e.key, number: e.number, args }];
        break;
      }
      case 'save_state':
        this.saveState = { session: e.session, saved_at: e.saved_at, ok: e.ok, error: e.error ?? null };
        if (!e.ok)
          this.banners = [
            ...this.banners,
            { id: ++bannerSeq, key: 'notice.save_failed', number: e.error ?? null, args: {} },
          ];
        break;
      case 'update_ready':
        this.updateReady = e.version;
        break;
      case 'startup_prompt':
        this.startupPrompt = e.prompt;
        break;
      case 'dropped_files':
        this.dropped = { paths: e.paths, screen: e.screen };
        break;
      case 'peer_event':
        this.peerEvents = [...this.peerEvents, e];
        break;
      case 'close_blocked':
        this.closeBlocked = true;
        break;
    }
  }

  /** 帯は自動で消さない（第10章 2.6）。閉じるのは利用者。 */
  closeBanner(id: number) {
    this.banners = this.banners.filter((b) => b.id !== id);
  }
}

export const store = new AppStore();
