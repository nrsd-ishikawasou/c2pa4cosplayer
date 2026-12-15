// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 控えの画面の振る舞い（core-backup の段1設計 決め22・23・30・33・35、段2設計の監査 BM13）。
// G-06：取り込みの BAK-007 だけで置き換えの確かめ、BAK-006 は失敗の表示だけ、BAK-010 は欠けの番号と「欠けの手前までで
// 戻す」。G-21：知らせの文は鍵の名で引く（`kind` は区分）。G-05：この PC に回復の鍵が無い時は合言葉を1度入れる欄。
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { Router } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import Progress from '../src/components/Progress.svelte';
import { AppError } from '../src/lib/runtime';
import type { T } from '../src/lib/bindings';
import { fixtureOf, useFixtures } from './fixtures';
import { stampDate } from '../src/lib/backup';
import { announcer } from '../src/lib/announce.svelte';
import ja from '../../i18n/ja.json';

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const tick = () => new Promise((r) => setTimeout(r, 30));

beforeEach(() => {
  store.startup = { ...STARTUP, successor_instance: false };
  store.lang = 'ja';
});

afterEach(() => {
  document.body.innerHTML = '';
});

function mountScreen(id: keyof typeof screens) {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => 'normal');
  router.current = id;
  const app = mount(screens[id], { target, props: { router } });
  flushSync();
  return { target, app };
}

async function restoreWith(error: string, args: unknown[] = []) {
  const calls: Record<string, unknown>[] = [];
  useFixtures({
    restore_backup: (a) => {
      calls.push(a ?? {});
      if (calls.length === 1) throw new AppError(error, args);
      return fixtureOf('restore_backup');
    },
  });
  store.dropped = { screen: 'G06', paths: ['/media/usb/backup-20261210-120000-3.nrsdbak'] };
  const { target, app } = mountScreen('G06');
  await tick();
  const pass = target.querySelector<HTMLInputElement>('#rs-pp')!;
  pass.value = 'correct horse battery staple 2026';
  pass.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
  const primary = [...target.querySelectorAll('button')].find((b) => b.textContent?.includes('戻す'))!;
  primary.click();
  await tick();
  flushSync();
  return { target, app, calls };
}

describe('G-06 restore errors', () => {
  it('BAK-007 asks to replace after a backup', async () => {
    const { target, app } = await restoreWith('BAK-007');
    expect(document.body.textContent).toContain('控えから置き換える');
    expect(target.querySelector('[data-number="BAK-007"]')).toBeNull();
    unmount(app);
  });

  it('BAK-006 shows the failure and does not offer replacing', async () => {
    const { target, app } = await restoreWith('BAK-006');
    expect(target.querySelector('[data-number="BAK-006"]')).not.toBeNull();
    expect(document.body.textContent).not.toContain('控えから置き換える');
    unmount(app);
  });

  it('BAK-010 shows the missing backup and restores up to the gap', async () => {
    const { target, app, calls } = await restoreWith('BAK-010', [{ Number: 2 }]);
    expect(target.textContent).toContain('差分 2 が欠けています');
    const until = [...target.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('欠けの手前までで戻す'),
    )!;
    until.click();
    await tick();
    expect(calls.length).toBe(2);
    expect(calls[1]!.stopAtGap).toBe(true);
    unmount(app);
  });
});

describe('G-21 notice texts', () => {
  it('uses the key name, not the kind', async () => {
    useFixtures({
      notices: () => [
        {
          id: 'backup-stale',
          kind: 'backup',
          key: 'notice.backup_stale',
          date: null,
          number: null,
          detail: { days: 8, reason: 'none_reachable', number: '' },
          read: false,
        },
      ],
    });
    const { target, app } = mountScreen('G21');
    await tick();
    flushSync();
    expect(target.textContent).toContain('控えの置き場が8日間届いていません');
    expect(target.textContent).not.toContain('notice.backup');
    unmount(app);
  });
});

describe('G-05 unlock', () => {
  it('asks for the passphrase once when this PC lacks the recovery key', async () => {
    const view = fixtureOf('backup_destinations') as Record<string, unknown>;
    useFixtures({ backup_destinations: () => ({ ...view, needs_unlock: true, has_recovery_key: true }) });
    const { target, app } = mountScreen('G05');
    await tick();
    flushSync();
    expect(target.querySelector('#bk-unlock')).not.toBeNull();
    expect(target.textContent).toContain('この PC で控えを作る');
    unmount(app);
  });

  // 決め39：同じ個人のルートの全体が3つ以上ある置き場は、最も古い物を「消してよい」と示す
  it('shows the oldest full backup that may be deleted', async () => {
    const view = fixtureOf('backup_destinations') as {
      configured: Record<string, unknown>[];
    } & Record<string, unknown>;
    const configured = view.configured.length
      ? view.configured
      : [
          {
            dest: { id: 'd1', kind: { kind: 'removable', label: 'USB' }, path: '/media/usb' },
            reachable: true,
          },
        ];
    useFixtures({
      backup_destinations: () => ({
        ...view,
        configured: configured.map((c, i) =>
          i === 0 ? { ...c, prunable: '/media/usb/backup-20261101-090000-1.nrsdbak' } : c,
        ),
      }),
    });
    const { target, app } = mountScreen('G05');
    await tick();
    flushSync();
    expect(target.textContent).toContain('backup-20261101-090000-1.nrsdbak は古い全体の控えです');
    unmount(app);
  });
});

// ui の決め90：「初回の控えに原本を含める」の窓は、原本を入れる置き場（外部の記憶媒体・別の端末）に初めて控える時で、
// 原本が1つ以上ある時だけ出し、文に見積もり（数と大きさ）を差し込む（第8章 5.5、第10章 3.6）
describe('G-05 originals in the first backup', () => {
  async function pressBackup(dest: Record<string, unknown>, estimate: { count: number; bytes: number }) {
    const view = fixtureOf('backup_destinations') as {
      configured: Record<string, unknown>[];
    } & Record<string, unknown>;
    const first = view.configured[0]!;
    const created: unknown[] = [];
    useFixtures({
      backup_destinations: () => ({
        ...view,
        configured: [{ ...first, dest: { ...(first.dest as object), ...dest }, backups: [] }],
      }),
      backup_originals_estimate: () => estimate,
      create_backup: (a) => {
        created.push(a);
        return fixtureOf('create_backup');
      },
    });
    const { target, app } = mountScreen('G05');
    await tick();
    flushSync();
    for (const id of ['#bk-pp', '#bk-pp2']) {
      const el = target.querySelector<HTMLInputElement>(id)!;
      el.value = 'correct horse battery staple 2026';
      el.dispatchEvent(new Event('input', { bubbles: true }));
    }
    flushSync();
    await tick();
    const button = [...target.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('今すぐバックアップ'),
    )!;
    button.click();
    await tick();
    flushSync();
    return { target, app, created };
  }

  it('asks with the estimate before the first backup to a removable drive', async () => {
    const { target, app, created } = await pressBackup(
      { kind: 'removable', label: 'USB' },
      { count: 3, bytes: 3 * 1024 * 1024 },
    );
    expect(target.textContent).toContain('原本（3 枚、約 3 MB）を含めます');
    expect(created).toHaveLength(0);
    unmount(app);
  });

  it('does not ask when the only destination is a cloud sync folder', async () => {
    const { target, app, created } = await pressBackup(
      { kind: 'cloud_folder', provider: 'Dropbox' },
      { count: 3, bytes: 3 * 1024 * 1024 },
    );
    expect(target.querySelector('[role="dialog"]')).toBeNull();
    expect(created).toHaveLength(1);
    unmount(app);
  });

  it('does not ask when there are no originals yet', async () => {
    const { target, app, created } = await pressBackup(
      { kind: 'removable', label: 'USB' },
      { count: 0, bytes: 0 },
    );
    expect(target.querySelector('[role="dialog"]')).toBeNull();
    expect(created).toHaveLength(1);
    unmount(app);
  });

  // ui の決め102：完了の文に保存先（第10章 3.5 の G-05「完了（保存先と作った日時）」）
  it('names the destination in the done message', async () => {
    const { target, app } = await pressBackup(
      { kind: 'cloud_folder', provider: 'Dropbox' },
      { count: 0, bytes: 0 },
    );
    const done = [...target.querySelectorAll('p')].find((e) => e.textContent?.includes('作りました'));
    expect(done?.textContent).toContain('Dropbox');
    // 終わりの知らせは告げ役へ届く（WCAG 4.1.3。ui の決め199）
    expect(announcer.status).toContain('Dropbox');
    unmount(app);
  });
});

// ui の決め102：G-05 の 3-2-1 の図と、置き場ごとの最後に作った日（第10章 3.1・3.5、第8章 5.6）
describe('G-05 rule figure and last created', () => {
  it('shows the 3-2-1 figure as a named image', async () => {
    const { target, app } = mountScreen('G05');
    await tick();
    flushSync();
    const fig = target.querySelector('svg[role="img"]');
    expect(fig).not.toBeNull();
    expect(fig!.querySelector('title')?.textContent).toContain('3-2-1');
    unmount(app);
  });

  it('shows when the last backup in each destination was made', async () => {
    const view = fixtureOf('backup_destinations') as {
      configured: Record<string, unknown>[];
    } & Record<string, unknown>;
    const first = view.configured[0]!;
    const backup = {
      path: '/m/backup-20261211-093000-1.nrsdbak',
      stamp: '20261211-093000',
      seq: 1,
      size: 10,
    };
    useFixtures({ backup_destinations: () => ({ ...view, configured: [{ ...first, backups: [backup] }] }) });
    const { target, app } = mountScreen('G05');
    await tick();
    flushSync();
    expect(target.textContent).toContain('最後に作った');
    expect(target.textContent).toMatch(/2026\/12\/11/);
    unmount(app);
  });

  it('reads the local time of a backup name', () => {
    expect(stampDate('20261211-093000')).toBe('2026-12-11T09:30:00');
    expect(stampDate('2026121-093000')).toBeNull();
    expect(stampDate('20261211T093000')).toBeNull();
  });
});

// 決め36：回復の鍵の作り直しは、古い控えは古い緊急キットでしか開けない旨 → 新しい合言葉 → 作り直し → 緊急キットへ
describe('G-20 recreate the recovery key', () => {
  it('warns, asks a new passphrase and offers the emergency kit', async () => {
    const calls: unknown[] = [];
    useFixtures({
      recreate_recovery_key: (a) => {
        calls.push(a);
        return 'AGE-SECRET-KEY-1TEST';
      },
    });
    const { target, app } = mountScreen('G20');
    await tick();
    flushSync();
    const open = [...target.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('回復の鍵を作り直す'),
    )!;
    open.click();
    flushSync();
    expect(target.textContent).toContain('古い緊急キットでしか開けません');
    for (const id of ['#rk-pp', '#rk-pp2']) {
      const f = target.querySelector<HTMLInputElement>(id)!;
      f.value = 'violet tractor sings at midnight 47';
      f.dispatchEvent(new Event('input', { bubbles: true }));
    }
    flushSync();
    const confirm = [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === '作り直す')!;
    confirm.click();
    await tick();
    flushSync();
    expect(calls.length).toBe(1);
    expect(target.textContent).toContain('AGE-SECRET-KEY-1TEST');
    expect([...target.querySelectorAll('button')].some((b) => b.textContent?.includes('緊急キット'))).toBe(
      true,
    );
    unmount(app);
  });
});

// core-backup の段1設計 決め43：控えの進みは MB で示し、取り消せる。取り消しは誤りの画面にしない（BAK-015）。
describe('backup progress and cancel', () => {
  it('progress_shows_mb_and_cancel_for_backup', () => {
    let cancelled = 0;
    const target = document.createElement('div');
    document.body.append(target);
    const app = mount(Progress, {
      target,
      props: {
        progress: { op: 'backup', done: 3, total: 10, eta_secs: null },
        oncancel: () => cancelled++,
      },
    });
    flushSync();
    expect(target.textContent).toContain('3 MB / 10 MB');
    const button = [...target.querySelectorAll('button')].find((b) => b.textContent?.includes('取り消す'))!;
    button.click();
    expect(cancelled).toBe(1);
    unmount(app);
  });

  it('a cancelled restore is a status, not an error', async () => {
    const { target, app } = await restoreWith('BAK-015');
    expect(target.querySelector('[data-testid="restore-cancelled"]')?.textContent).toContain(
      '控えの処理を取り消しました',
    );
    expect(target.querySelector('[data-testid="error-view"]')).toBeNull();
    expect(store.busy).toBeNull();
    unmount(app);
  });
});

// ui の決め103 (a)：G-06 の完了に確かめに通らなかった記録の一覧と身元の理由（第10章 3.5、第8章 5.3 の7）
describe('G-06 rejected records', () => {
  it('lists the rejected streams, rows and files and the identity reason', async () => {
    useFixtures({
      restore_backup: () => ({
        ...(fixtureOf('restore_backup') as object),
        rejected_streams: ['works/AAAA'],
        rows_rejected: [['cases/BBBB', 3]],
        rejected_files: ['works/broken.json'],
        identity_error: 'AUT-013',
      }),
    });
    store.dropped = { screen: 'G06', paths: ['/media/usb/backup-20261210-120000-3.nrsdbak'] };
    const { target, app } = mountScreen('G06');
    await tick();
    const pass = target.querySelector<HTMLInputElement>('#rs-pp')!;
    pass.value = 'correct horse battery staple 2026';
    pass.dispatchEvent(new Event('input', { bubbles: true }));
    flushSync();
    [...target.querySelectorAll('button')].find((b) => b.textContent?.includes('戻す'))!.click();
    await tick();
    flushSync();
    const text = target.textContent ?? '';
    expect(text).toContain('works/AAAA');
    expect(text).toContain('cases/BBBB');
    expect(text).toContain('works/broken.json');
    expect(text).toContain((ja as Record<string, string>)['err.AUT-013.what']!);
    unmount(app);
  });
});
