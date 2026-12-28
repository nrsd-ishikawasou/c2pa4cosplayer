// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 通しの19番目の画面の振る舞い（ui の段1設計 決め35〜72、段2設計 2026-12-11 の項1〜25）。命令の呼びの引数（実在の
// id、`apply_edits` が1回、新しい id）、押せる・押せない、文の有無を見る。
import { mount, unmount, flushSync } from 'svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Router } from '../src/lib/router.svelte';
import { store } from '../src/lib/store.svelte';
import { screens } from '../src/screens';
import { AppError, setInvoke } from '../src/lib/runtime';
import { maskIn, maskUrl } from '../src/lib/privacy';
import * as thumbs from '../src/lib/thumbqueue';
import * as clip from '../src/editor/clipboard';
import App from '../src/App.svelte';
import Banner from '../src/components/Banner.svelte';
import type { T } from '../src/lib/bindings';
import { fixtureOf } from './fixtures';
import { formatDate } from '../src/lib/format';
import { noticeTarget } from '../src/lib/notices';
import { announcer } from '../src/lib/announce.svelte';
import ja from '../../i18n/ja.json';

const JA = ja as Record<string, string>;

type AppState = T.app_client.AppState;
type Call = { cmd: string; args?: Record<string, unknown> };
type Answer = (args?: Record<string, unknown>) => unknown;

const STARTUP = fixtureOf('get_startup_state') as T.app_client.commands.startup.StartupState;
const SESSION = fixtureOf('open_session') as T.app_client.commands.exporting.SessionView;
const DOC = fixtureOf('edit_document') as { template: Record<string, unknown>; photo_only: string[] };
const tick = () => new Promise((r) => setTimeout(r, 30));
const mounted: Record<string, unknown>[] = [];

beforeEach(() => {
  store.startup = { ...STARTUP, state: 'normal', has_identity: true, successor_instance: false };
  store.lang = 'ja';
  store.busy = null;
  store.progress = null;
  store.settings = [];
  store.notices = [];
  store.wipeFailed = [];
  thumbs.clear();
  clip.reset();
});

afterEach(() => {
  for (const c of mounted.splice(0)) unmount(c);
  document.body.innerHTML = '';
});

function mountScreen(
  id: keyof typeof screens,
  params: Record<string, unknown> = {},
  state: AppState = 'normal',
) {
  const target = document.createElement('main');
  document.body.append(target);
  const router = new Router(() => state);
  router.current = id;
  router.params = params;
  const component = mount(screens[id], { target, props: { router } }) as Record<string, unknown>;
  mounted.push(component);
  flushSync();
  return { target, router, component };
}

function button(root: ParentNode, text: string): HTMLButtonElement {
  const b = [...root.querySelectorAll('button')].find((x) => x.textContent?.includes(text));
  if (!b) throw new Error(`釦が無い: ${text}`);
  return b;
}
function byTestId<E extends Element = HTMLElement>(root: ParentNode, id: string): E {
  const e = root.querySelector<E>(`[data-testid="${id}"]`);
  if (!e) throw new Error(`目印が無い: ${id}`);
  return e;
}
function setValue(el: HTMLInputElement | HTMLSelectElement, v: string, ev: 'input' | 'change' = 'input') {
  el.value = v;
  el.dispatchEvent(new Event(ev, { bubbles: true }));
  flushSync();
}

/** 命令を記録し、答えの無い命令は fixture（無ければ null）を返す。 */
function record(answers: Record<string, Answer>): Call[] {
  const calls: Call[] = [];
  setInvoke(async (cmd, args) => {
    calls.push({ cmd, args });
    const f = answers[cmd];
    if (f) return (await f(args)) as never;
    try {
      return fixtureOf(cmd) as never;
    } catch {
      return null as never;
    }
  });
  return calls;
}
const argsOf = (calls: Call[], cmd: string) => calls.filter((c) => c.cmd === cmd).map((c) => c.args);

// 決め81（CLAUDE.local.md 8.7：鍵付きの each は鍵が重なると例外で止まる。Svelte 5.57.1 は本番でも投げる）：
// 外の画像のマニフェスト・2つの端末の記録・利用者の選び直しで重なりうる値を鍵にしない。重なる行は全部示す。
describe('dup_keys_do_not_stop', () => {
  // 字は描かれる形（空白を1つに畳む）で比べる。Svelte 5 は行をまたぐ式の間の改行と字下げを字のまま残す（ui の決め117 の整形）
  const countText = (root: ParentNode, sel: string, text: string) =>
    [...root.querySelectorAll(sel)].filter((e) => e.textContent?.replace(/\s+/g, ' ').includes(text)).length;
  it('G-13 の署名者のアカウントと題の無い素材', async () => {
    const insp = fixtureOf('inspect_image') as T.core_sign.inspector.Inspection;
    const ing = { title: '', relationship: 'parent_of', has_identity: false, signer_root_sha256: null };
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({
        ...insp,
        signer: { ...insp.signer!, accounts: ['https://x.com/dup', 'https://x.com/dup'] },
        ingredients: [ing, ing],
      }),
      match_image: () => null,
    });
    const { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    expect(countText(target, 'button', 'x.com/dup')).toBe(2);
    expect(countText(target, 'li', `・ ${JA['ingredient_relationship.parent_of']}`)).toBe(2);
  });
  it('G-13 の添える物の確かめで同じ名', async () => {
    const f = fixtureOf('verify_enclosure_folder') as Record<string, unknown>;
    record({
      pick_folder: () => '/f',
      verify_enclosure_folder: () => ({ ...f, mismatched: ['x.jpg', 'x.jpg'], missing: ['y.jpg', 'y.jpg'] }),
    });
    const { target } = mountScreen('G13');
    button(target, '同封文書のフォルダーを選ぶ').click();
    await tick();
    flushSync();
    expect(countText(target, 'li.warn', '✕ x.jpg')).toBe(2);
    expect(countText(target, 'li.warn', '? y.jpg')).toBe(2);
  });
  it('G-24 の署名者のアカウント', async () => {
    const c = fixtureOf('clues') as Record<string, unknown>;
    record({ clues: () => ({ ...c, signer_accounts: ['x.com/dup', 'x.com/dup'] }) });
    const { target } = mountScreen('G24', { path: '/a.jpg' });
    await tick();
    flushSync();
    expect(countText(target, 'button', 'x.com/dup')).toBe(2);
  });
  it('G-12 の公開の記録に同じ URL', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const u = { url: 'https://x.com/p/1' };
    record({ work_detail: () => ({ ...detail, published: [u, u] }) });
    const { target } = mountScreen('G12', { work: detail.data.id.display });
    await tick();
    flushSync();
    expect(countText(target, 'li', 'https://x.com/p/1')).toBe(2);
  });
  it('G-14 の画面の写しは同じファイルを2度足さない', async () => {
    let n = 0;
    record({ pick_files: () => (n++ === 0 ? ['/s.png'] : ['/s.png', '/t.png']) });
    const { target } = mountScreen('G14');
    await tick();
    flushSync();
    const pick = [...target.querySelectorAll('button')].filter((b) =>
      b.textContent?.includes('ファイルを選ぶ'),
    )[1]!;
    pick.click();
    await tick();
    flushSync();
    pick.click();
    await tick();
    flushSync();
    expect(countText(target, 'li.note', '/s.png')).toBe(1);
    expect(countText(target, 'li.note', '/t.png')).toBe(1);
  });
});

describe('g09_grid', () => {
  it('格子の縮小の画像は1つずつ頼み、画面を離れると出していない頼みを捨てる（決め37・UG2）', async () => {
    let release: (v: T.app_client.commands.editor.GridThumb) => void = () => {};
    const calls = record({ grid_thumbnail: () => new Promise((r) => (release = r)) });
    const { component } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    expect(argsOf(calls, 'grid_thumbnail')).toEqual([{ id: SESSION.id, index: 0 }]);
    expect(thumbs.pending()).toBe(1);
    release({ path: '/cache/grid/a.jpg', issues: [] });
    await tick();
    expect(argsOf(calls, 'grid_thumbnail')).toEqual([
      { id: SESSION.id, index: 0 },
      { id: SESSION.id, index: 1 },
    ]);
    // 出した頼み（1番）を終わらせる（列は1つずつ流すので、終わらない頼みが残ると後の試験の頼みが出ない）
    release({ path: '/cache/grid/b.jpg', issues: [] });
    await tick();
    unmount(component);
    mounted.splice(mounted.indexOf(component), 1);
    expect(thumbs.pending()).toBe(0);
  });
});

// 決め125（第4章 3.2「格子に『読みにくい』の印を付ける」、12.2）：要手直しの写真のセルに、格子の縮小の画像を作った時の
// 配置の問題の種類を印の横に出す。同じ種類は1つにまとめ、足りない字は重ねずに並べる。
describe('g09_grid_issues', () => {
  it('要手直しのセルにだけ理由を出す（決め125）', async () => {
    const grid = fixtureOf('session_grid') as T.core_work.model.SessionSnapshot_Serialize;
    const rows = grid.photos.map((p, i) => ({ ...p, status: i === 0 ? ('needs-fix' as const) : p.status }));
    record({
      session_grid: () => ({ ...grid, photos: rows }),
      grid_thumbnail: () => ({
        path: '/cache/grid/a.jpg',
        issues: [
          { block: 'credit', kind: 'LowContrast', chars: [] },
          { block: 'credit', kind: 'MissingGlyph', chars: ['甲'] },
          { block: 'note', kind: 'MissingGlyph', chars: ['甲', '乙'] },
        ],
      }),
    });
    const { target } = mountScreen('G09', { session: SESSION.id });
    // 縮小の画像は1つずつ頼まれるので、2枚分を待つ
    for (let k = 0; k < 4; k++) {
      await tick();
      flushSync();
    }
    const cells = [...target.querySelectorAll('[data-testid="g09-cell-issues"]')];
    expect(cells.length).toBe(1);
    const text = cells[0]!.textContent ?? '';
    expect(text).toContain(JA['layout_issue.LowContrast']!);
    expect(text).toContain(JA['layout_issue.MissingGlyph']!.replace('{chars}', '甲 乙'));
    expect(text.split(JA['layout_issue.LowContrast']!).length).toBe(2);
  });
});

// 決め82（第4章 7.2 の「時間」の1・3、第10章 G-09）：置く前の写真がある作業を開くと最初の自動配置を裏で始め、その間は
// 「次へ」を止めて残りの枚数を出す。終わると格子を読み直す。
describe('g09_places_pending_on_open', () => {
  it('置く前の写真があれば place_pending を呼び、終わるまで次へを止める', async () => {
    const grid = fixtureOf('session_grid') as T.core_work.model.SessionSnapshot_Serialize;
    const pendingRows = grid.photos.map((p) => ({ ...p, status: 'pending' as const }));
    let finish: (n: number) => void = () => {};
    let placed = false;
    const calls = record({
      session_grid: () => ({ ...grid, photos: placed ? grid.photos : pendingRows }),
      place_pending: () => new Promise<number>((r) => (finish = r)),
    });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    expect(argsOf(calls, 'place_pending')).toEqual([{ id: SESSION.id }]);
    expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(true);
    expect(byTestId(target, 'g09-placing').textContent).toContain(String(pendingRows.length));
    const gridLoads = argsOf(calls, 'session_grid').length;
    placed = true;
    finish(pendingRows.length);
    await tick();
    flushSync();
    await tick();
    flushSync();
    expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(false);
    expect(argsOf(calls, 'session_grid').length).toBeGreaterThan(gridLoads);
  });

  // 決め242（app-client の決め170）：G-25 から戻って開き直した G-09 は、前の G-09 が始めた配置が中心でまだ動いていると
  // INP-022 で断られる。その時は待って呼び直し、通るまで「次へ」を止める（CI の e2e の流れ3 で、止めずに書き出しが始まった）
  it('ほかの配置が動いている間（INP-022）は待って呼び直し、通るまで次へを止める', async () => {
    vi.useFakeTimers();
    try {
      const grid = fixtureOf('session_grid') as T.core_work.model.SessionSnapshot_Serialize;
      const pendingRows = grid.photos.map((p) => ({ ...p, status: 'pending' as const }));
      let finish: (n: number) => void = () => {};
      let tries = 0;
      const calls = record({
        session_grid: () => ({ ...grid, photos: pendingRows }),
        place_pending: () => {
          tries += 1;
          if (tries === 1) return Promise.reject(new AppError('INP-022'));
          return new Promise<number>((r) => (finish = r));
        },
      });
      const { target } = mountScreen('G09', { session: SESSION.id });
      await vi.advanceTimersByTimeAsync(0);
      flushSync();
      expect(argsOf(calls, 'place_pending').length).toBe(1);
      expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(true);
      await vi.advanceTimersByTimeAsync(1000);
      flushSync();
      expect(argsOf(calls, 'place_pending').length).toBe(2);
      expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(true);
      finish(pendingRows.length);
      await vi.advanceTimersByTimeAsync(0);
      flushSync();
      await vi.advanceTimersByTimeAsync(0);
      flushSync();
      expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(false);
    } finally {
      vi.useRealTimers();
    }
  });
});

// 決め170（CI の e2e（windows）の流れ3）：作業を1度読み終わるまで「次へ」を止める。読み込みの前に押すと、受け渡しの作業でも
// G-11 へ行き、押した直後に配置が始まると押しが届かない。
describe('g09_next_waits_for_load', () => {
  it('open_session が答えるまで次へは押せない', async () => {
    let answer: (s: typeof SESSION) => void = () => {};
    record({ open_session: () => new Promise<typeof SESSION>((r) => (answer = r)) });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(true);
    answer(SESSION);
    for (let k = 0; k < 6; k++) {
      await tick();
      flushSync();
    }
    expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(false);
  });
});

// 決め171（CI の dist（linux）の流れ1）：App の根の data-screen は起動を終えて画面を描いてから付ける。読み込み中に G01 と
// 言うと、e2e の画面の待ちが描く前に通り、初めて描いた直後の押しが字形の差し替えの描き直しと重なる。
describe('app_screen_mark_after_boot', () => {
  it('get_startup_state が答えるまで data-screen を付けず、初回の前で答えた後は G01', async () => {
    let answer: (s: typeof STARTUP) => void = () => {};
    record({
      get_startup_state: () => new Promise<typeof STARTUP>((r) => (answer = r)),
      crash_reports: () => [],
      notices: () => [],
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    flushSync();
    expect(byTestId(document, 'app').hasAttribute('data-screen')).toBe(false);
    answer({
      ...STARTUP,
      state: 'before_first_run',
      has_identity: false,
      terms_changed: false,
      keystore_locked: false,
    });
    for (let k = 0; k < 6; k++) {
      await tick();
      flushSync();
    }
    expect(byTestId(document, 'app').getAttribute('data-screen')).toBe('G01');
  });
});

describe('g09_banner', () => {
  it('読むだけ・控えの版・欠け・変化・壊れを示し、読むだけなら手直しと次へを押せない（決め38・UG1）', async () => {
    record({
      open_session: () => ({
        ...SESSION,
        read_only: true,
        restored_from: 3,
        missing: [1],
        changed: [0],
        broken: [2],
      }),
    });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    byTestId(target, 'g09-read-only');
    expect(byTestId(target, 'g09-restored').textContent).toContain('3');
    expect(byTestId(target, 'g09-missing').textContent).toContain('b.jpg');
    expect(button(target, '場所を選び直す').disabled).toBe(true);
    expect(byTestId<HTMLButtonElement>(target, 'g09-next').disabled).toBe(true);
    expect(target.textContent).toContain('中身が変わった写真が 1 枚');
    expect(target.textContent).toContain('記録が読めず外した写真が 1 枚');
  });

  it('欠けた写真を選び直し・フォルダーから探し・確かめてから除く（第4章 11.6）', async () => {
    const calls = record({
      open_session: () => ({ ...SESSION, missing: [1] }),
      photo_extensions: () => ['jpg'],
      pick_files: () => ['/new/b.jpg'],
      pick_folder: () => '/new',
      relink_folder: () => [1],
      relink_photo: () => null,
      remove_photo: () => null,
    });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    button(target, '場所を選び直す').click();
    await tick();
    expect(argsOf(calls, 'relink_photo')).toEqual([{ id: SESSION.id, index: 1, file: '/new/b.jpg' }]);
    button(target, 'フォルダーから探す').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'relink_folder')).toEqual([{ id: SESSION.id, folder: '/new' }]);
    expect(target.textContent).toContain('1 枚の場所を選び直しました');
    button(target, '作業から除く').click();
    flushSync();
    expect(argsOf(calls, 'remove_photo')).toEqual([]);
    byTestId<HTMLButtonElement>(document, 'dialog-remove').click();
    await tick();
    expect(argsOf(calls, 'remove_photo')).toEqual([{ id: SESSION.id, index: 1 }]);
  });
});

describe('g09_bulk', () => {
  it('まとめての手直しは選んだまとまり・層と任意の色を送り、選んだ写真の自動配置は確かめる（決め48）', async () => {
    const calls = record({ bulk_edit: () => null });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    const cells = [...target.querySelectorAll<HTMLButtonElement>('button.cell')];
    cells[0]!.click();
    await tick();
    cells[1]!.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }));
    await tick();
    flushSync();
    const block = (DOC.template.blocks as { id: string; layers: { id: string }[] }[])[0]!;
    expect(byTestId<HTMLSelectElement>(target, 'g09-bulk-block').value).toBe(block.id);
    setValue(byTestId<HTMLSelectElement>(target, 'g09-bulk-anchor'), 'top-left', 'change');
    await tick();
    expect(argsOf(calls, 'bulk_edit')[0]).toEqual({
      id: SESSION.id,
      photos: [0, 1],
      op: { kind: 'set_anchor', block: block.id, anchor: 'top-left' },
    });
    setValue(byTestId<HTMLSelectElement>(target, 'g09-bulk-color'), 'custom', 'change');
    setValue(byTestId<HTMLInputElement>(target, 'g09-bulk-custom'), '#123456');
    byTestId<HTMLButtonElement>(target, 'g09-bulk-apply-color').click();
    await tick();
    expect(argsOf(calls, 'bulk_edit')[1]).toMatchObject({
      op: { kind: 'set_layer_color', layer: block.layers[0]!.id, color: '#123456' },
    });
    byTestId<HTMLButtonElement>(target, 'g09-auto-selected').click();
    flushSync();
    expect(document.body.textContent).toContain('選んだ写真を自動で置き直す');
    byTestId<HTMLButtonElement>(document, 'dialog-redo').click();
    await tick();
    expect(argsOf(calls, 'bulk_edit')[2]).toMatchObject({ op: { kind: 'auto_place' } });
  });

  it('まとめての手直しの誤りは番号で示す', async () => {
    record({ bulk_edit: () => Promise.reject(new AppError('INP-015')) });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    const cells = [...target.querySelectorAll<HTMLButtonElement>('button.cell')];
    cells[0]!.click();
    await tick();
    cells[1]!.dispatchEvent(new MouseEvent('click', { bubbles: true, shiftKey: true }));
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g09-bulk-hide').click();
    await tick();
    flushSync();
    expect(target.querySelector('[data-testid="error-view"]')?.textContent).toContain('INP-015');
  });
});

describe('g09_right', () => {
  it('1枚を選ぶと写真の範囲の文書で道具を出し、位置の候補を写真の範囲へ送る（決め53）', async () => {
    const calls = record({ apply_edit: () => null });
    const { target } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    target.querySelector<HTMLButtonElement>('button.cell')!.click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'edit_document')).toContainEqual({
      target: { kind: 'session', id: SESSION.id, photo: 0 },
    });
    byTestId(target, 'g09-photo-tools');
    const block = (DOC.template.blocks as { id: string }[])[0]!;
    byTestId<HTMLButtonElement>(target, `g09-anchor-${block.id}-top-left`).click();
    await tick();
    expect(argsOf(calls, 'apply_edit')[0]).toMatchObject({
      target: { kind: 'session', id: SESSION.id, photo: 0 },
      op: { kind: 'set_block_position', block: block.id, anchor: 'top-left' },
    });
  });
});

describe('g25_doc', () => {
  it('作業の G-25 は写真の範囲の文書・作業の写真の一覧を引き、読むだけなら帯を出す（決め57・61）', async () => {
    const calls = record({ open_session: () => ({ ...SESSION, read_only: true }) });
    const target = { kind: 'session', id: SESSION.id, photo: 0 };
    const { target: root } = mountScreen('G25', { target });
    await tick();
    flushSync();
    expect(argsOf(calls, 'edit_document')).toContainEqual({ target });
    expect(byTestId(root, 'g25-session-photos').textContent).toContain('a.jpg');
    byTestId(root, 'g25-read-only');
  });

  it('作業の G-25 の上端の状態は、開いた写真の名を作業の写真の並びから出す（決め255）', async () => {
    record({});
    const { target: root } = mountScreen('G25', { target: { kind: 'session', id: SESSION.id, photo: 0 } });
    await tick();
    flushSync();
    expect(byTestId(root, 'g25-state').textContent).toContain('a.jpg');
  });
});

describe('g25_save', () => {
  it('テンプレートは版を確定し、別名で保存は名前の窓から新しいテンプレートを開く（決め45・58）', async () => {
    const created = { ...(DOC.template as object), id: 'tpl-new', name: '新しい名' };
    const calls = record({ save_template: () => DOC.template, save_template_as: () => created });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(root, 'g25-save').click();
    await tick();
    expect(argsOf(calls, 'save_template')).toEqual([{ id }]);
    byTestId<HTMLButtonElement>(root, 'g25-save-as').click();
    flushSync();
    setValue(byTestId<HTMLInputElement>(document, 'g25-name-field'), '  新しい名 ');
    byTestId<HTMLButtonElement>(document, 'dialog-ok').click();
    await tick();
    expect(argsOf(calls, 'save_template_as')).toEqual([{ id, name: '新しい名' }]);
    expect(argsOf(calls, 'open_edit')).toContainEqual({ target: { kind: 'template', id: 'tpl-new' } });
  });

  it('作業の保存は名前を確定し、テンプレートにも保存は作業から確定する（決め36）', async () => {
    const calls = record({ session_rename: () => null, save_from_session: () => DOC.template });
    const { target: root } = mountScreen('G25', { target: { kind: 'session', id: SESSION.id, photo: null } });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(root, 'g25-save').click();
    flushSync();
    expect(byTestId<HTMLInputElement>(document, 'g25-name-field').value).toBe(SESSION.name);
    setValue(byTestId<HTMLInputElement>(document, 'g25-name-field'), '夏の撮影');
    byTestId<HTMLButtonElement>(document, 'dialog-ok').click();
    await tick();
    expect(argsOf(calls, 'session_rename')).toEqual([{ id: SESSION.id, name: '夏の撮影' }]);
    byTestId<HTMLButtonElement>(root, 'g25-save-to-template').click();
    await tick();
    expect(argsOf(calls, 'save_from_session')).toEqual([{ id: SESSION.id }]);
  });
});

describe('g25_layer_icon', () => {
  it('層の一覧の印は、文字の層が鉛筆、画像の層が絵（層の種類は kind で見る。決め257）', async () => {
    const tpl = JSON.parse(JSON.stringify(DOC.template)) as {
      blocks: { layers: Record<string, unknown>[] }[];
    };
    const text = tpl.blocks[0]!.layers[0]!;
    const { content: _c, style: _s, date_format: _d, ...common } = text;
    tpl.blocks[0]!.layers.push({
      ...common,
      id: 'img-1',
      name: 'logo.png',
      kind: 'image',
      asset: 'a'.repeat(64),
      width: 0.2,
    });
    record({ edit_document: () => ({ ...DOC, template: tpl }) });
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-1' } });
    await tick();
    flushSync();
    const paths = Array.from(root.querySelectorAll('.lname svg path')).map((p) => p.getAttribute('d'));
    // Icon.svelte の pencil と works の形
    expect(paths).toEqual(['M4 20h4l10-10-4-4L4 16z', 'M4 5h16v14H4zM4 15l5-5 4 4 3-3 4 4']);
  });
});

describe('g25_list', () => {
  it('テンプレートと層は、ドラッグしない「上へ」「下へ」でも並べ替えられる（WCAG 2.5.7。決め188）', async () => {
    const a = { ...(DOC.template as object), id: 't-a', name: 'A' };
    const b = { ...(DOC.template as object), id: 't-b', name: 'B' };
    const tpl = JSON.parse(JSON.stringify(DOC.template)) as {
      blocks: { id: string; layers: { id: string; name: string }[] }[];
    };
    const first = tpl.blocks[0]!.layers[0]!;
    tpl.blocks[0]!.layers.push({ ...first, id: `${first.id}-2`, name: 'second' });
    const calls = record({
      templates_list: () => [a, b],
      templates_reorder: () => null,
      edit_document: () => ({ ...DOC, template: tpl }),
      apply_edit: () => null,
    });
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-b' } });
    await tick();
    flushSync();
    // テンプレート：開いている B は最後なので「下へ」は押せず、「上へ」で1つ前へ
    expect(byTestId<HTMLButtonElement>(root, 'g25-template-down').disabled).toBe(true);
    byTestId<HTMLButtonElement>(root, 'g25-template-up').click();
    await tick();
    expect(argsOf(calls, 'templates_reorder')).toEqual([{ ids: ['t-b', 't-a'] }]);
    // 層：2つ目を選ぶと「層を上へ」で1つ上へ。先頭の層では押せない
    root.querySelectorAll<HTMLButtonElement>('.lname')[1]!.click();
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(root, 'g25-layer-up').click();
    await tick();
    expect(argsOf(calls, 'apply_edit').at(-1)).toMatchObject({
      op: { kind: 'reorder_layer', block: tpl.blocks[0]!.id, from: 1, to: 0 },
    });
    root.querySelectorAll<HTMLButtonElement>('.lname')[0]!.click();
    await tick();
    flushSync();
    expect(byTestId<HTMLButtonElement>(root, 'g25-layer-up').disabled).toBe(true);
  });

  it('テンプレートの一覧は Alt＋下で並べ替え、写真を開くは写真の選択の作業を作る（決め61・62・71）', async () => {
    const a = { ...(DOC.template as object), id: 't-a', name: 'A' };
    const b = { ...(DOC.template as object), id: 't-b', name: 'B' };
    const calls = record({
      templates_list: () => [a, b],
      templates_reorder: () => null,
      photo_extensions: () => ['jpg'],
      pick_files: () => ['/p/one.jpg'],
      create_session: () => ({ ...SESSION, id: 's-new', photo_count: 1 }),
    });
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-a' } });
    await tick();
    flushSync();
    const item = [...root.querySelectorAll<HTMLElement>('.tpl li')].find((x) =>
      x.textContent?.includes('A'),
    )!;
    item
      .querySelector('.grip')!
      .dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', altKey: true, bubbles: true }));
    await tick();
    expect(argsOf(calls, 'templates_reorder')).toEqual([{ ids: ['t-b', 't-a'] }]);
    byTestId<HTMLButtonElement>(root, 'g25-open-photo').click();
    await tick();
    expect(argsOf(calls, 'create_session')[0]).toMatchObject({
      input: { name: 'one.jpg', photos: ['/p/one.jpg'], template_id: 't-a', purpose: 'sns', editing: true },
    });
    expect(argsOf(calls, 'open_edit')).toContainEqual({ target: { kind: 'session', id: 's-new', photo: 0 } });
  });
});

describe('g25_inspector', () => {
  it('差し込みを押すと文字の欄に名を入れる（決め61）', async () => {
    const calls = record({ apply_edit: () => null });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    root.querySelector<HTMLButtonElement>('.lname')!.click();
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(root, 'g25-insert-shoot').click();
    await tick();
    const op = argsOf(calls, 'apply_edit').at(-1)?.op as { kind: string; content: string };
    expect(op.kind).toBe('set_text');
    expect(op.content).toContain('{shoot}');
  });

  it('写真の範囲のテンプレートの層は色だけを set_layer_color で送る（項10・UG14）', async () => {
    const calls = record({ apply_edit: () => null });
    const target = { kind: 'session', id: SESSION.id, photo: 0 };
    const { target: root } = mountScreen('G25', { target });
    await tick();
    flushSync();
    root.querySelector<HTMLButtonElement>('.lname')!.click();
    await tick();
    flushSync();
    byTestId(root, 'g25-template-layer-note');
    expect(root.querySelector('#content')).toBeNull();
    root.querySelector<HTMLInputElement>('input[name="pcolor"][value="white"]')!.click();
    await tick();
    const layer = (DOC.template.blocks as { layers: { id: string }[] }[])[0]!.layers[0]!.id;
    expect(argsOf(calls, 'apply_edit').at(-1)).toEqual({
      target,
      op: { kind: 'set_layer_color', layer, color: '#ffffff' },
    });
  });
});

describe('g25_view', () => {
  it('画布の表示は、ドラッグしない「表示を動かす」のボタンでも動かせる（WCAG 2.5.7・2.1.1。決め189）', async () => {
    const calls = record({});
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-a' } });
    await tick();
    flushSync();
    const btn = (d: string) => byTestId<HTMLButtonElement>(root, `canvas-view-${d}`);
    // 全体を表示（試験の写真 640×480 を既定の 800×600 の画布に）では、どの向きにも動かない
    for (const d of ['left', 'up', 'down', 'right']) expect(btn(d).disabled, d).toBe(true);
    root
      .querySelector<HTMLElement>('[role="application"]')!
      .dispatchEvent(new KeyboardEvent('keydown', { key: '+', ctrlKey: true, bubbles: true }));
    await tick();
    flushSync();
    // 1.5倍：真ん中を保つ原点は (53, 40)。見えている幅 533 の4分の1（133）で、左へ1回で写真の左端
    const viewport = () =>
      (argsOf(calls, 'preview').at(-1) as { viewport: { scale: number; origin: [number, number] } }).viewport;
    expect(viewport()).toMatchObject({ scale: 1.5, origin: [53, 40] });
    expect(btn('left').disabled).toBe(false);
    btn('left').click();
    await tick();
    flushSync();
    expect(viewport()).toMatchObject({ scale: 1.5, origin: [0, 40] });
    expect(btn('left').disabled).toBe(true);
    expect(btn('right').disabled).toBe(false);
  });

  it('画布の大きさが変わったら、原点を写真の中に収め直す（写真の端より先を見せない。第4章 9.2。決め258）', async () => {
    // 画布の大きさの見張りを、画布の要素に付いた物だけ呼べる形に替える（setup.ts の代わりは何もしない）
    const observed: { cb: ResizeObserverCallback; el: Element }[] = [];
    const original = globalThis.ResizeObserver;
    globalThis.ResizeObserver = class {
      private cb: ResizeObserverCallback;
      constructor(cb: ResizeObserverCallback) {
        this.cb = cb;
      }
      observe(el: Element) {
        observed.push({ cb: this.cb, el });
      }
      unobserve() {}
      disconnect() {}
    } as unknown as typeof ResizeObserver;
    try {
      const calls = record({});
      const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-a' } });
      await tick();
      flushSync();
      const btn = (d: string) => byTestId<HTMLButtonElement>(root, `canvas-view-${d}`);
      const canvas = root.querySelector<HTMLElement>('[role="application"]')!;
      const viewport = () =>
        (argsOf(calls, 'preview').at(-1) as { viewport: { scale: number; origin: [number, number] } })
          .viewport;
      canvas.dispatchEvent(new KeyboardEvent('keydown', { key: '+', ctrlKey: true, bubbles: true }));
      await tick();
      flushSync();
      // 1.5倍、既定の 800×600 の画布で見えている高さは 400。下へ1回で写真（480）の下端（原点の y は 80）
      btn('down').click();
      await tick();
      flushSync();
      expect(viewport()).toMatchObject({ scale: 1.5, origin: [53, 80] });
      expect(btn('down').disabled).toBe(true);
      // 画布が 800×660 に伸びる（見えている高さ 440、原点の y の上限は 40）
      Object.defineProperty(canvas, 'clientWidth', { configurable: true, value: 800 });
      Object.defineProperty(canvas, 'clientHeight', { configurable: true, value: 660 });
      for (const o of observed) if (o.el === canvas) o.cb([], {} as ResizeObserver);
      await tick();
      flushSync();
      expect(viewport()).toMatchObject({ scale: 1.5, origin: [53, 40] });
      expect(btn('down').disabled).toBe(true);
      expect(btn('up').disabled).toBe(false);
    } finally {
      globalThis.ResizeObserver = original;
    }
  });
});

describe('g25_clipboard', () => {
  it('写すは画面の状態（Proxy）でも素の値に写し、貼るは id を付け直す。写真の範囲ではまとまりを貼れない（決め49）', () => {
    const block = structuredClone(DOC.template.blocks as T.core_render.snapshot.Block[])[0]!;
    // 画面の `$state` は Proxy（structuredClone できない）
    clip.copyBlocks([new Proxy(block, {})]);
    let n = 0;
    const ops = clip.pasteOps(clip.current()!, null, false, () => `new-${++n}`)!;
    const added = (ops[0] as unknown as { block: { id: string; layers: { id: string }[] } }).block;
    expect(added.id).toBe('new-1');
    expect(added.layers.map((l) => l.id)).toEqual(['new-2']);
    expect(clip.pasteOps(clip.current()!, null, true)).toBeNull();
    clip.copyLayers([new Proxy(block.layers[0]!, {})]);
    const l = clip.pasteOps(clip.current()!, block.id, true, () => 'l-1')!;
    expect(l[0]).toMatchObject({ kind: 'add_layer', block: block.id, layer: { id: 'l-1' } });
  });
});

describe('g25_canvas', () => {
  it('選んだまとまりの矢印キーは apply_edits の1回で送る（決め50）', async () => {
    const two = {
      ...DOC,
      template: {
        ...DOC.template,
        blocks: [
          ...(DOC.template.blocks as Record<string, unknown>[]),
          {
            ...(DOC.template.blocks as Record<string, unknown>[])[0],
            id: 'b-2',
            name: '二つ目',
            layers: [
              {
                ...(DOC.template.blocks as { layers: Record<string, unknown>[] }[])[0]!.layers[0],
                id: 'l-2',
              },
            ],
          },
        ],
      },
    };
    const first = (DOC.template.blocks as { id: string }[])[0]!.id;
    const pb = (id: string, x: number) => ({
      id,
      path: '/cache/b.png',
      x,
      y: 10,
      w: 40,
      h: 20,
      frame: { x, y: 10, w: 40, h: 20 },
      rotation: 0,
      layers: [],
    });
    const calls = record({
      edit_document: () => two,
      preview: () => ({
        photo_preview: null,
        region: null,
        blocks: [pb(first, 10), pb('b-2', 100)],
        issues: [],
      }),
      apply_edits: () => null,
      apply_edit: () => null,
    });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    const blocks = [...root.querySelectorAll<HTMLElement>('.canvas .block')];
    expect(blocks).toHaveLength(2);
    // jsdom は setPointerCapture を持たない（押しの選びは捕まえの前に決まる）
    HTMLElement.prototype.setPointerCapture ??= () => undefined;
    blocks[0]!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 1 }));
    blocks[1]!.dispatchEvent(
      new PointerEvent('pointerdown', { bubbles: true, pointerId: 1, shiftKey: true }),
    );
    root
      .querySelector<HTMLElement>('.canvas')!
      .dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }));
    flushSync();
    root
      .querySelector<HTMLElement>('.canvas')!
      .dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    await tick();
    const batch = argsOf(calls, 'apply_edits');
    expect(batch).toHaveLength(1);
    expect((batch[0]!.ops as { kind: string; block: string }[]).map((o) => [o.kind, o.block])).toEqual([
      ['set_block_position', first],
      ['set_block_position', 'b-2'],
    ]);
    expect(argsOf(calls, 'apply_edit')).toEqual([]);
  });
});

// 表示の倍率と移動（第4章 9.3 の表・9.4。ui の決め120）：倍率は原本の画素の基準で、写真・切り出し・まとまりを
// 同じ見え方で置く。jsdom の枠は 800×600（ResizeObserver の代わりは知らせない）。
describe('canvas_viewport', () => {
  type View = { width: number; height: number; scale: number; origin: [number, number] };
  const first = (DOC.template.blocks as { id: string }[])[0]!.id;
  // 偽の中心：原本の (3000, 2000) に 600×200 のまとまりを置いた時の枠を、中心と同じ式（（位置 − 原点）× 倍率）で返す。
  // 縮小の画像の倍率（長辺2560 ÷ 6000）を超えた時だけ切り出しを返す（core-work の決め58）。
  const answer = (args?: Record<string, unknown>) => {
    const v = args!.viewport as View;
    const s = Math.max(0.01, v.scale);
    const frame = { x: (3000 - v.origin[0]) * s, y: (2000 - v.origin[1]) * s, w: 600 * s, h: 200 * s };
    return {
      photo_preview: '/cache/preview.jpg',
      photo_px: [6000, 4000],
      region: s > 2560 / 6000 ? '/cache/region-1.png' : null,
      blocks: [{ id: first, path: '/cache/block-1.png', ...frame, frame, rotation: 0, layers: [] }],
      issues: [],
    };
  };
  it('写真を原本の画素の倍率で置き、等倍で切り出しを重ね、スペースのドラッグで原点を動かす', async () => {
    const calls = record({ preview: answer });
    const views = () => argsOf(calls, 'preview').map((a) => a!.viewport as View);
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    await tick();
    flushSync();
    // 全体の表示：6000×4000 を 800×600 の枠に収める倍率
    const z = 800 / 6000;
    expect(views().at(-1)!.scale).toBeCloseTo(z);
    const photo = root.querySelector<HTMLImageElement>('.canvas img.photo');
    expect(photo).not.toBeNull();
    expect(parseFloat(photo!.style.width)).toBeCloseTo(6000 * z);
    expect(parseFloat(photo!.style.height)).toBeCloseTo(4000 * z);
    // まとまりは写真の真ん中（写真と同じ見え方）
    const block = root.querySelector<HTMLElement>('.canvas .block')!;
    expect(parseFloat(block.style.left)).toBeCloseTo(3000 * z);
    expect(root.querySelector('.canvas img.region')).toBeNull();
    // 等倍（Ctrl+1）は見えている中央の写真の点 (3000, 2000) を保ち、原寸の切り出しを重ねる
    const canvas = root.querySelector<HTMLElement>('.canvas')!;
    canvas.dispatchEvent(new KeyboardEvent('keydown', { key: '1', ctrlKey: true, bubbles: true }));
    await tick();
    flushSync();
    expect(views().at(-1)).toMatchObject({ scale: 1, origin: [2600, 1700] });
    expect(root.querySelector('.canvas img.region')).not.toBeNull();
    // スペースを押しながら左へ100画素ドラッグすると、原点が原本の100画素右へ
    canvas.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }));
    HTMLElement.prototype.setPointerCapture ??= () => undefined;
    const at = (type: string, x: number) =>
      canvas.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerId: 1, clientX: x, clientY: 300 }));
    at('pointerdown', 500);
    at('pointermove', 400);
    at('pointerup', 400);
    canvas.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true }));
    await tick();
    flushSync();
    expect(views().at(-1)).toMatchObject({ scale: 1, origin: [2700, 1700] });
  });
});

// 前後の比較のボタン（第4章 9.2 の表、第10章 3.5 の G-25 の「下」。ui の決め121）：押す間だけ可視署名を隠す。
// 写真から拾う色（第4章 3.2 の色の選び方）は離した時に取る（WCAG 2.5.2 の Pointer Cancellation。ui の決め190）
describe('canvas_pick', () => {
  it('画布を押しただけでは取らず、画布の中で離すと1度だけ取り、外で離すと取らない', async () => {
    HTMLElement.prototype.setPointerCapture ??= () => undefined;
    const calls = record({ pick_color: () => '#123456', apply_edit: () => null });
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id: 't-a' } });
    await tick();
    flushSync();
    const canvas = root.querySelector<HTMLElement>('.canvas')!;
    const press = (type: string) =>
      canvas.dispatchEvent(
        new PointerEvent(type, { bubbles: true, pointerId: 1, clientX: 100, clientY: 100 }),
      );
    const radio = (v: string) => root.querySelector<HTMLInputElement>(`input[name="color"][value="${v}"]`)!;
    // 待たせる：選ばれたままの「拾う」は change が起きないので、一度「自動」を押してから
    const arm = async () => {
      radio('auto').click();
      await tick();
      radio('pick').click();
      await tick();
      flushSync();
      expect(canvas.querySelector('.hint')).not.toBeNull();
    };
    root.querySelector<HTMLButtonElement>('.lname')!.click();
    await tick();
    flushSync();
    await arm();
    press('pointerdown');
    await tick();
    expect(argsOf(calls, 'pick_color')).toEqual([]);
    press('pointerup');
    canvas.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: 100, clientY: 100 }));
    await tick();
    await tick();
    flushSync();
    expect(argsOf(calls, 'pick_color')).toHaveLength(1);
    expect(argsOf(calls, 'apply_edit').at(-1)).toMatchObject({
      op: { kind: 'set_style', style: { color: '#123456' } },
    });
    // 押した後に画布の外で離すと（click は画布に届かない）取らず、待ったまま
    await arm();
    press('pointerdown');
    document.body.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    await tick();
    flushSync();
    expect(argsOf(calls, 'pick_color')).toHaveLength(1);
    expect(canvas.querySelector('.hint')).not.toBeNull();
  });
});

describe('canvas_compare', () => {
  it('「前後を比べる」を押す間だけまとまりを隠す（押しとキーボード）', async () => {
    const first = (DOC.template.blocks as { id: string }[])[0]!.id;
    const frame = { x: 10, y: 10, w: 40, h: 20 };
    record({
      preview: () => ({
        photo_preview: null,
        photo_px: [640, 480],
        region: null,
        blocks: [{ id: first, path: '/cache/block-1.png', ...frame, frame, rotation: 0, layers: [] }],
        issues: [],
      }),
    });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    const blocks = () => root.querySelectorAll('.canvas .block').length;
    expect(blocks()).toBe(1);
    const button = byTestId<HTMLButtonElement>(root, 'g25-compare');
    HTMLElement.prototype.setPointerCapture ??= () => undefined;
    button.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 1 }));
    flushSync();
    expect(blocks()).toBe(0);
    expect(button.getAttribute('aria-pressed')).toBe('true');
    button.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }));
    flushSync();
    expect(blocks()).toBe(1);
    expect(button.getAttribute('aria-pressed')).toBe('false');
    button.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }));
    flushSync();
    expect(blocks()).toBe(0);
    button.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true }));
    flushSync();
    expect(blocks()).toBe(1);
  });
});

// 第4章 7.4 の表（ui の決め124）：並べ方、横と縦の間隔を選び、範囲の外は収めて送る（中心は範囲の外を断る）。
describe('tile_controls', () => {
  it('並べ方と横・縦の間隔と不透明度を、範囲に収めて送る', async () => {
    const tpl = DOC.template as { blocks: Record<string, unknown>[] };
    const tile = { pattern: 'diagonal', angle: -30, spacing: [0.25, 0.25], opacity: 0.2 };
    const tiled = {
      ...DOC,
      template: {
        ...DOC.template,
        blocks: [{ ...tpl.blocks[0], placement: 'tile', tile }, ...tpl.blocks.slice(1)],
      },
    };
    const calls = record({ edit_document: () => tiled });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    root.querySelector<HTMLButtonElement>('.bname')!.click();
    await tick();
    flushSync();
    const tiles = () =>
      argsOf(calls, 'apply_edit')
        .map((a) => a!.op as { kind: string; tile?: { pattern: string; spacing: number[]; opacity: number } })
        .filter((o) => o.kind === 'set_placement')
        .map((o) => o.tile!);
    byTestId<HTMLInputElement>(root, 'g25-tile-pattern-grid').click();
    await tick();
    expect(tiles().at(-1)?.pattern).toBe('grid');
    setValue(root.querySelector<HTMLInputElement>('#tsx')!, '5');
    await tick();
    expect(tiles().at(-1)?.spacing[0]).toBeCloseTo(0.1);
    setValue(root.querySelector<HTMLInputElement>('#tsy')!, '70');
    await tick();
    expect(tiles().at(-1)?.spacing[1]).toBeCloseTo(0.6);
    setValue(root.querySelector<HTMLInputElement>('#top')!, '5');
    await tick();
    expect(tiles().at(-1)?.opacity).toBeCloseTo(0.1);
  });
});

// 第4章 3.2・3.3（ui の決め123）：太さはフォントが持つ幅から選び、縦中横は縦書きの時だけ出す。
describe('inspector_weight_and_tcy', () => {
  it('可変のフォントで太さを選べ、縦書きで縦中横を切り替えられる', async () => {
    const tpl = DOC.template as { blocks: { id: string; layers: Record<string, unknown>[] }[] };
    const b0 = tpl.blocks[0]!;
    const l0 = b0.layers[0]! as { style: Record<string, unknown> };
    const style = { ...l0.style, fonts: [{ name: 'Caveat' }], direction: 'vertical' };
    const vertical = {
      ...DOC,
      template: {
        ...DOC.template,
        blocks: [{ ...b0, layers: [{ ...l0, style }, ...b0.layers.slice(1)] }, ...tpl.blocks.slice(1)],
      },
    };
    const calls = record({
      edit_document: () => vertical,
      fonts_list: () => [
        { family: 'Caveat', sha256: 'a'.repeat(64), bundled: true, weights: [400, 400, 700] },
        { family: 'Klee One', sha256: 'b'.repeat(64), bundled: true, weights: null },
      ],
    });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    root.querySelector<HTMLButtonElement>('.lname')!.click();
    await tick();
    flushSync();
    const sel = byTestId<HTMLSelectElement>(root, 'g25-weight');
    expect([...sel.options].map((o) => o.value)).toEqual(['', '400', '500', '600', '700']);
    const styles = () =>
      argsOf(calls, 'apply_edit')
        .map((a) => a!.op as { kind: string; style?: { weight?: number | null; tcy?: boolean } })
        .filter((o) => o.kind === 'set_style');
    setValue(sel, '700', 'change');
    await tick();
    expect(styles().at(-1)?.style?.weight).toBe(700);
    byTestId<HTMLInputElement>(root, 'g25-tcy').click();
    await tick();
    expect(styles().at(-1)?.style?.tcy).toBe(true);
  });
});

// 第4章 4.2 の表（ui の決め122）：文字の層の名は中心が中身から付け、固定した層は写真の上で選べない。
describe('layer_name_and_lock', () => {
  it('文字の層を足す op は名を空で送る', async () => {
    const calls = record({});
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(root, 'g25-add-text').click();
    await tick();
    const op = argsOf(calls, 'apply_edit')
      .map((a) => a!.op as { kind: string; layer?: { name: string } })
      .find((o) => o.kind === 'add_layer');
    expect(op?.layer?.name).toBe('');
  });
  it('固定した層はまとまりの2度目の押しで選ばれない', async () => {
    const tpl = DOC.template as { blocks: { id: string; layers: Record<string, unknown>[] }[] };
    const b0 = tpl.blocks[0]!;
    const lid = b0.layers[0]!.id as string;
    const locked = {
      ...DOC,
      template: {
        ...DOC.template,
        blocks: [
          { ...b0, layers: [{ ...b0.layers[0], locked: true }, ...b0.layers.slice(1)] },
          ...tpl.blocks.slice(1),
        ],
      },
    };
    const frame = { x: 10, y: 10, w: 40, h: 20 };
    record({
      edit_document: () => locked,
      preview: () => ({
        photo_preview: null,
        photo_px: [640, 480],
        region: null,
        blocks: [
          {
            id: b0.id,
            path: '/cache/block-1.png',
            ...frame,
            frame,
            rotation: 0,
            layers: [{ id: lid, x: 0, y: 0, w: 40, h: 20, rotation: 0 }],
          },
        ],
        issues: [],
      }),
    });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    HTMLElement.prototype.setPointerCapture ??= () => undefined;
    const block = root.querySelector<HTMLElement>('.canvas .block')!;
    const press = () =>
      block.dispatchEvent(
        new PointerEvent('pointerdown', { bubbles: true, pointerId: 1, clientX: 20, clientY: 15 }),
      );
    press();
    root
      .querySelector<HTMLElement>('.canvas')!
      .dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1 }));
    flushSync();
    press();
    flushSync();
    expect(root.querySelector('[data-testid="g25-layer-mark"]')).toBeNull();
  });
});

describe('g25_export', () => {
  it('持ち込んだフォントのあるテンプレートの書き出しは入れるかを確かめる（決め40）', async () => {
    const withFont = { ...(DOC.template as object), assets: [{ sha256: 'f'.repeat(64), kind: 'font' }] };
    const calls = record({
      templates_list: () => [withFont],
      edit_document: () => ({ ...DOC, template: withFont }),
      pick_folder: () => '/out',
      templates_export: () => '/out/a.nrsdtpl',
    });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    button(root, '.nrsdtpl で取り出す').click();
    await tick();
    flushSync();
    expect(document.body.textContent).toContain('ライセンスが再配布を許す');
    byTestId<HTMLButtonElement>(document, 'dialog-with_fonts').click();
    await tick();
    expect(argsOf(calls, 'templates_export')).toEqual([{ id, outDir: '/out', includeFonts: true }]);
  });
});

describe('g08_single', () => {
  it('1枚の書き出しは写真を選ばせず、行の撮影日で承認書を引き、configure_session で G-11 へ（項14・25）', async () => {
    const calls = record({
      session_grid: () => ({
        schema: 'nrsd.session_snapshot/1',
        photos: [
          { index: 0, name: 'one.jpg', status: 'auto', exported: [], taken_at: '2026-05-01T10:00:00' },
        ],
      }),
      open_session: () => ({ ...SESSION, photo_count: 1, dest: '/rec' }),
      identity_status: () => ({ ...(fixtureOf('identity_status') as object), role: 'cosplayer' }),
      usable_grants: () => [],
      configure_session: () => ({ ...SESSION, photo_count: 1, stage: 'apply' }),
    });
    const { target, router } = mountScreen('G08', { session: SESSION.id });
    await tick();
    flushSync();
    expect(byTestId(target, 'g08-single').textContent).toContain('one.jpg');
    expect(target.querySelector('[data-testid="g08-choose-folder"]')).toBeNull();
    expect(argsOf(calls, 'usable_grants')).toContainEqual({ shoot: null, takenAt: ['2026-05-01T10:00:00'] });
    byTestId<HTMLButtonElement>(target, 'g08-next').click();
    await tick();
    const c = argsOf(calls, 'configure_session')[0] as { id: string; input: Record<string, unknown> };
    expect(c.id).toBe(SESSION.id);
    expect(c.input).toMatchObject({
      photos: [],
      editing: false,
      template_id: SESSION.template_id,
      dest: '/rec',
    });
    expect(argsOf(calls, 'create_session')).toEqual([]);
    expect(router.current).toBe('G11');
    expect(router.params).toMatchObject({ session: SESSION.id, dest: '/rec', single: true });
  });
});

describe('g08_preset', () => {
  it('既定のテンプレートは中心に聞き、自分で決める型は名・長辺・形式で足して選ぶ（決め64）', async () => {
    const tpl = (id: string, name: string) => ({ ...(DOC.template as object), id, name });
    const calls = record({
      templates_list: () => [tpl('t-1', 'A'), tpl('t-9', 'B')],
      default_template_id: () => 't-9',
      list_presets: () => [{ id: 'x' }, { id: 'delivery' }],
      save_custom_preset: () => [{ id: 'x' }, { id: { custom: 'マイ型' } }, { id: 'delivery' }],
    });
    const { target } = mountScreen('G08');
    await tick();
    flushSync();
    expect(byTestId<HTMLSelectElement>(target, 'g08-template').value).toBe('t-9');
    byTestId<HTMLButtonElement>(target, 'g08-custom-open').click();
    flushSync();
    setValue(target.querySelector<HTMLInputElement>('#custom-name')!, 'マイ型');
    target.querySelector<HTMLInputElement>('input[name="custom-size"][value="edge"]')!.click();
    flushSync();
    setValue(target.querySelector<HTMLInputElement>('#custom-edge')!, '1600');
    target.querySelector<HTMLInputElement>('input[name="custom-format"][value="png"]')!.click();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g08-custom-save').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'save_custom_preset')).toEqual([
      { preset: { id: { custom: 'マイ型' }, long_edge: 1600, format: 'png' } },
    ]);
    expect(target.querySelector<HTMLInputElement>('input[name="presets"][value="マイ型"]')!.checked).toBe(
      true,
    );
  });
});

describe('g20_defaults', () => {
  it('既定の型は線上の綴りで、既定のテンプレートは名の選び（空は最後に使った物）で書く（決め63）', async () => {
    const tpl = (id: string, name: string) => ({ ...(DOC.template as object), id, name });
    const calls = record({
      get_settings: () => [
        { key: 'export.default_preset', value: 'x', is_default: true, device_scoped: false },
      ],
      list_presets: () => [
        { id: 'x' },
        { id: 'instagram' },
        { id: 'delivery' },
        { id: { custom: 'マイ型' } },
      ],
      templates_list: () => [tpl('t-1', 'A'), tpl('t-2', 'B')],
      set_setting: () => null,
    });
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    const preset = byTestId<HTMLSelectElement>(target, 'g20-default-preset');
    expect([...preset.options].map((o) => o.value)).toEqual(['x', 'instagram', 'custom:マイ型']);
    setValue(preset, 'custom:マイ型', 'change');
    await tick();
    setValue(byTestId<HTMLSelectElement>(target, 'g20-default-preset'), 'instagram', 'change');
    await tick();
    setValue(byTestId<HTMLSelectElement>(target, 'g20-default-template'), 't-2', 'change');
    await tick();
    setValue(byTestId<HTMLSelectElement>(target, 'g20-default-template'), '', 'change');
    await tick();
    expect(argsOf(calls, 'set_setting')).toEqual([
      { key: 'export.default_preset', value: { custom: 'マイ型' } },
      { key: 'export.default_preset', value: 'instagram' },
      { key: 'export.default_template', value: 't-2' },
      { key: 'export.default_template', value: null },
    ]);
  });

  it('書き出しの群に撮影日時・機種名を残す切り替えがあり、切ると偽を書く（第3章 8.4、第10章 10。決め140）', async () => {
    const words = ja as Record<string, string>;
    const calls = record({
      get_settings: () => [
        { key: 'export.keep_capture_date', value: true, is_default: true, device_scoped: false },
        { key: 'export.keep_camera_model', value: true, is_default: true, device_scoped: false },
      ],
      set_setting: () => null,
    });
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    const sw = (label: string) =>
      [...target.querySelectorAll<HTMLInputElement>('input[role="switch"]')].find((i) =>
        i.closest('label')?.textContent?.includes(label),
      )!;
    sw(words['settings.export.keep_capture_date.label']!).click();
    await tick();
    sw(words['settings.export.keep_camera_model.label']!).click();
    await tick();
    expect(argsOf(calls, 'set_setting')).toEqual([
      { key: 'export.keep_capture_date', value: false },
      { key: 'export.keep_camera_model', value: false },
    ]);
  });
});

const VEX_ROW = {
  id: 'CVE-2026-1',
  title: '部品の穴',
  status: 'not_affected',
  reason: 'code_not_present',
  fixed_in: null,
};

describe('notices_content', () => {
  it('参照情報の知らせは画面の言語の題で、押すと本文を文字として開く。VEX は行を開く（決め59）', async () => {
    const rows = [
      {
        id: 'ref:n1',
        kind: 'info',
        key: 'notice.reference',
        date: '2026-01-01T00:00:00Z',
        number: null,
        detail: {
          title: { ja: '題名', en: 'Title', zh: '标题' },
          body: { ja: '一行目\n<b>太字</b>', en: 'b', zh: 'b' },
        },
        read: false,
      },
      {
        id: 'vex:1',
        kind: 'vex',
        key: 'notice.vex',
        date: null,
        number: null,
        detail: { rows: [VEX_ROW] },
        read: false,
      },
      {
        id: 'terms:2',
        kind: 'terms',
        key: 'notice.terms_changed',
        date: '2026-02-01',
        number: null,
        detail: { consented: '1', current: '2' },
        read: false,
      },
    ];
    record({
      notices: () => rows,
      mark_read: () => null,
      get_terms: () => ({
        version: '2',
        effective_date: '2026-02-01',
        text: 't',
        summary: '第3条を直しました。',
      }),
    });
    const { target } = mountScreen('G21');
    await tick();
    flushSync();
    button(target, '題名').click();
    await tick();
    flushSync();
    const body = byTestId(target, 'g21-body');
    expect(body.textContent).toBe('一行目\n<b>太字</b>');
    expect(body.querySelector('b')).toBeNull();
    button(target, '部品の脆弱性の勧告').click();
    await tick();
    flushSync();
    const vex = byTestId(target, 'g21-vex');
    expect(vex.textContent).toContain('CVE-2026-1');
    expect(vex.textContent).toContain('影響なし');
    expect(byTestId(target, 'g21-terms-summary').textContent).toBe('第3条を直しました。');
  });

  it('G-21 は新しい版の初回の起動の後に、版と変更点（見出しと行）を示す（ui の決め173）', async () => {
    record({
      notices: () => [
        {
          id: 'app-updated:0.1.0',
          kind: 'update',
          key: 'notice.app_updated',
          date: null,
          number: null,
          detail: {
            from: '0.0.9',
            version: '0.1.0',
            changes: [{ heading: '追加', items: ['書き出しを速く', '保存の知らせ'] }],
          },
          read: false,
        },
      ],
      mark_read: () => null,
    });
    const { target } = mountScreen('G21');
    await tick();
    flushSync();
    button(target, '版 0.0.9 から 0.1.0').click();
    await tick();
    flushSync();
    const box = byTestId(target, 'g21-changes');
    expect(box.querySelector('h3')?.textContent).toBe('追加');
    expect([...box.querySelectorAll('li')].map((li) => li.textContent)).toEqual([
      '書き出しを速く',
      '保存の知らせ',
    ]);
  });

  it('G-23 は VEX の行を並べ、G-02 は規約が変わった時だけ変更点を示す', async () => {
    record({
      vex_report: () => [VEX_ROW],
      get_terms: () => ({
        version: '2',
        effective_date: '2026-02-01',
        text: 't',
        summary: '第3条を直しました。',
      }),
    });
    let { target } = mountScreen('G23');
    await tick();
    flushSync();
    expect(byTestId(target, 'g23-vex').textContent).toContain('部品の穴');
    store.startup = { ...store.startup!, terms_changed: true };
    ({ target } = mountScreen('G02'));
    await tick();
    flushSync();
    expect(byTestId(target, 'g02-changes').textContent).toContain('第3条を直しました。');
  });
});

describe('g13_revoked', () => {
  it('取り消した自分の承認書の出力は注意の文に替える（決め65）', async () => {
    const base = fixtureOf('inspect_image') as Record<string, unknown>;
    let revoked = true;
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({ ...base, own_grant: 'g1', own_grant_revoked: revoked }),
      match_image: () => null,
    });
    let { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    byTestId(target, 'g13-own-grant-revoked');
    expect(target.querySelector('[data-testid="g13-own-grant"]')).toBeNull();
    revoked = false;
    document.body.innerHTML = '';
    ({ target } = mountScreen('G13'));
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    byTestId(target, 'g13-own-grant');
  });
});

describe('g12_open_session', () => {
  it('作業を開くは押した時に引き、1枚なら G-25、そうでなければ G-09、無ければ理由を示す（決め68）', async () => {
    const detail = fixtureOf('work_detail') as { data: { id: { display: string } } };
    const work = detail.data.id.display;
    let found: string | null = 'sid';
    let count = 1;
    const calls = record({
      work_detail: () => detail,
      session_of_work: () => found,
      open_session: () => ({ ...SESSION, id: 'sid', photo_count: count }),
    });
    let { target, router } = mountScreen('G12', { work });
    await tick();
    flushSync();
    expect(argsOf(calls, 'session_of_work')).toEqual([]);
    byTestId<HTMLButtonElement>(target, 'g12-open-session').click();
    await tick();
    expect(argsOf(calls, 'session_of_work')).toEqual([{ workId: work }]);
    expect(router.current).toBe('G25');
    expect(router.params).toMatchObject({ target: { kind: 'session', id: 'sid', photo: 0 } });
    count = 3;
    document.body.innerHTML = '';
    ({ target, router } = mountScreen('G12', { work }));
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g12-open-session').click();
    await tick();
    expect(router.current).toBe('G09');
    expect(router.params).toMatchObject({ session: 'sid' });
    found = null;
    document.body.innerHTML = '';
    ({ target } = mountScreen('G12', { work }));
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g12-open-session').click();
    await tick();
    flushSync();
    expect(target.textContent).toContain('書き出した作業は消されています');
    expect(byTestId<HTMLButtonElement>(target, 'g12-open-session').disabled).toBe(true);
  });
});

// 決め77（第6章 4.1）：照合の一致は原本の SHA-256 の束ごとに1行。最初の一致の識別番号と型、同じ写真の他の書き出しの数。
describe('match_groups', () => {
  const X = 'a'.repeat(64);
  const Y = 'b'.repeat(64);
  const at = '2026-12-11T10:00:00+09:00';
  const refs = [
    {
      work_id: 'AAAAA-AAAAA-AAA',
      original_sha256: X,
      level: 'pdq_near',
      pdq_distance: 2,
      created_at: at,
      stream: 'delivery',
    },
    {
      work_id: 'BBBBB-BBBBB-BBB',
      original_sha256: X,
      level: 'pdq_similar',
      pdq_distance: 20,
      created_at: at,
      stream: 'sns',
    },
    {
      work_id: 'CCCCC-CCCCC-CCC',
      original_sha256: Y,
      level: 'pdq_similar',
      pdq_distance: 25,
      created_at: at,
      stream: 'delivery',
    },
  ];
  const groups = [
    { original_sha256: X, work_ids: ['AAAAA-AAAAA-AAA', 'BBBBB-BBBBB-BBB'] },
    { original_sha256: Y, work_ids: ['CCCCC-CCCCC-CCC'] },
  ];
  const matched = () => ({
    ...(fixtureOf('match_image') as object),
    level: 'pdq_near',
    work_refs: refs,
    groups,
  });
  function expectGroups(root: ParentNode) {
    const rows = root.querySelectorAll('[data-testid="match-group"]');
    expect(rows.length).toBe(2);
    expect(rows[0]?.textContent).toContain('AAAAA-AAAAA-AAA');
    expect(rows[0]?.textContent).toContain('受け渡し用');
    expect(rows[0]?.textContent).toContain('同じ写真の他の書き出し 1 件');
    expect(rows[1]?.textContent).toContain('CCCCC-CCCCC-CCC');
    // 束の注記の字で見る（段の名「似ている（見た目の指紋）：加工された同じ写真の可能性」にも「同じ写真」の字がある。決め100 (b)）
    expect(rows[1]?.textContent).not.toContain('同じ写真の他の書き出し');
  }
  it('G-13', async () => {
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => fixtureOf('inspect_image'),
      match_image: matched,
    });
    const { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    expectGroups(target);
  });
  it('G-14', async () => {
    record({ pick_files: () => ['/a.jpg'], match_image: matched });
    const { target } = mountScreen('G14');
    await tick();
    flushSync();
    button(target, 'ファイルを選ぶ').click();
    await tick();
    flushSync();
    expectGroups(target);
  });
  it('G-16', async () => {
    const detail = fixtureOf('case_detail') as { view: { case: Record<string, unknown> } };
    const id = detail.view.case.case_id as string;
    record({
      case_detail: () => ({
        ...detail,
        view: { ...detail.view, case: { ...detail.view.case, work_refs: refs }, groups },
      }),
    });
    const { target } = mountScreen('G16', { case: id });
    await tick();
    flushSync();
    expectGroups(target);
  });
});

// 決め80（第2章 4.2「同じ SHA-256 のものを端末と控えの置き場から探す」）：印のある作品で「原本を探す」→ フォルダーを選ぶ
// （始めは記録した場所の親）→ 探す → 結び付けた数と、見つからない原本が入っている控えの置き場。
describe('g12_find_originals', () => {
  it('選んだフォルダーで探し、結果に控えの置き場を示す', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const id = detail.data.id.display;
    const R = 'b'.repeat(64);
    const calls = record({
      original_issues: () => ({
        device: 'DEV-ME',
        issues: [{ work_id: id, kind: 'missing', recorded_path: '/p/b.cr3', sha256: R, file_kind: 'raw' }],
      }),
      work_detail: () => ({
        ...detail,
        originals: [{ sha256: R, kind: 'raw', path: '/p/b.cr3', device: 'DEV-ME' }],
      }),
      pick_folder_from: () => '/picked',
      find_originals: () => ({
        linked: 0,
        missing: [
          {
            sha256: R,
            file_kind: 'raw',
            work_ids: [id],
            in_backups: [{ path: '/media/usb', reachable: true }],
          },
        ],
      }),
    });
    const { target } = mountScreen('G12', { work: id });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g12-find-originals').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'pick_folder_from')).toEqual([{ start: '/p' }]);
    expect(argsOf(calls, 'find_originals')).toEqual([{ dir: '/picked' }]);
    expect(byTestId(target, 'g12-find-result').textContent).toContain('/media/usb');
  });
});

// 決め79（第2章 4.2「無い・変わった原本は G-12『作品』に印を付け」）：原本に問題のある作品は一覧の行に印、詳細に原本の
// ファイルごとの状態。別の端末が場所を記録した原本は「この端末では確かめない」。
describe('g12_original_marks', () => {
  it('一覧の行と詳細に原本の印', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const id = detail.data.id.display;
    const X = 'a'.repeat(64);
    const R = 'b'.repeat(64);
    record({
      list_works: () => [{ ...(fixtureOf('list_works') as object[])[0], id }],
      original_issues: () => ({
        device: 'DEV-ME',
        issues: [{ work_id: id, kind: 'changed', recorded_path: '/p/b.cr3', sha256: R, file_kind: 'raw' }],
      }),
      work_detail: () => ({
        ...detail,
        originals: [
          { sha256: X, kind: 'original', path: '/p/b.jpg', device: 'DEV-ME' },
          { sha256: R, kind: 'raw', path: '/p/b.cr3', device: 'DEV-ME' },
          { sha256: 'c'.repeat(64), kind: 'redeveloped', path: 'C:\\other\\b.tif', device: 'DEV-OTHER' },
        ],
      }),
    });
    const { target } = mountScreen('G12', { work: id });
    await tick();
    flushSync();
    expect(byTestId(target, 'g12-original-mark').textContent).toContain('原本が変わった');
    const rows = target.querySelectorAll('[data-testid="g12-original"]');
    expect(rows.length).toBe(3);
    expect(rows[1]?.textContent).toContain('原本が変わった');
    expect(rows[2]?.textContent).toContain('この端末では確かめない');
  });
});

// 決め78：訂正版の知らせの「影響する作品が N 件」は作品の数（1つの作品に2つの訂正が効いても1件。裏の仕事の知らせと同じ数え方）。
describe('g12_corrections_count', () => {
  it('同じ作品の2つの訂正は1件と数える', async () => {
    const id = (fixtureOf('work_detail') as { data: { id: { display: string } } }).data.id.display;
    const row = (file: string) => ({ work_id: id, file, since: 1, fixed: 2, reason: '直した' });
    record({ corrections_pending: () => [row('texts/a.md'), row('texts/b.md')] });
    const { target } = mountScreen('G12');
    await tick();
    flushSync();
    expect(target.textContent).toContain('影響する作品が 1 件');
  });
});

describe('g12_coholder_and_history', () => {
  it('共同の権利者の名は訂正の後で示して訂正でき、履歴は表示の訂正だけを並べる（決め76）', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const id = detail.data.id.display;
    const change = (field: string, before: string | null, after: string | number) => ({
      action: 'edited',
      when: '2026-12-11T10:00:00+09:00',
      softwareAgent: 'c2pa4cosplayer/0.1.0',
      changed: [{ field, before, after }],
    });
    const calls = record({
      work_detail: () => ({
        ...detail,
        data: {
          ...detail.data,
          shoot: 'S1',
          co_rights: { handle: 'B', root_sha256: '0'.repeat(64), document_sha256: '1'.repeat(64) },
        },
        shoot_now: 'S2',
        coholder_now: 'C',
        corrections: [
          change('shoot', 'S1', 'S2'),
          change('coholder', 'B', 'C'),
          change('rights.errata', null, 2),
        ],
      }),
      correct_work: () => null,
    });
    const { target } = mountScreen('G12', { work: id });
    await tick();
    flushSync();
    const history = byTestId(target, 'g12-history');
    expect(history.querySelectorAll('li').length).toBe(2);
    expect(history.textContent).toContain('B');
    expect(history.textContent).toContain('C');
    const field = target.querySelector<HTMLInputElement>('#newcoholder')!;
    expect(field.value).toBe('C');
    setValue(field, 'D');
    byTestId<HTMLButtonElement>(target, 'g12-correct-coholder').click();
    await tick();
    expect(argsOf(calls, 'correct_work')).toEqual([
      { id, changed: [{ field: 'coholder', before: 'C', after: 'D' }] },
    ]);
  });
});

describe('g07_recent_summaries', () => {
  it('ホームの最近の作品は要約で、押すとその識別番号で G-12 へ（決め75、app-client の決め77）', async () => {
    const summary: T.core_sign.model.WorkSummary = {
      id: 'AAAAA-BBBBB-CCC',
      created_at: '2026-12-11T00:00:00+09:00',
      shoot: null,
      file_name: 'a.jpg',
      tsa_state: 'attached',
      original_sha256: '0'.repeat(64),
      output_sha256: '1'.repeat(64),
    };
    record({
      home_summary: () => ({
        ...(fixtureOf('home_summary') as object),
        recent_works: [summary],
        sessions_in_progress: [],
      }),
      notices: () => [],
    });
    const { target, router } = mountScreen('G07');
    await tick();
    flushSync();
    expect(target.textContent).toContain(summary.id);
    const thumb = [...target.querySelectorAll<HTMLButtonElement>('button.thumb')].find((b) =>
      b.textContent?.includes(summary.id),
    );
    thumb!.click();
    expect(router.current).toBe('G12');
    expect(router.params).toMatchObject({ work: summary.id });
  });
});

describe('g12_summaries', () => {
  it('一覧は要約の欄で出し、詳細の撮影の名前と訂正の before は訂正の後の値（決め75）', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const id = detail.data.id.display;
    const summary: T.core_sign.model.WorkSummary = {
      id,
      created_at: '2026-12-11T00:00:00+09:00',
      shoot: '一覧の撮影',
      file_name: 'a_X.jpg',
      tsa_state: 'pending',
      original_sha256: '0'.repeat(64),
      output_sha256: '1'.repeat(64),
    };
    const calls = record({
      // 同じ識別番号の重複の写真が並んでも止まらない（UJ1・SM3）
      list_works: () => [summary, { ...summary }],
      work_detail: () => ({ ...detail, data: { ...detail.data, shoot: 'S1' }, shoot_now: 'S2' }),
      correct_work: () => null,
    });
    const { target } = mountScreen('G12', { work: id });
    await tick();
    flushSync();
    expect(target.textContent).toContain('一覧の撮影');
    expect(target.textContent).toContain(id);
    const field = target.querySelector<HTMLInputElement>('#newshoot')!;
    expect(field.value).toBe('S2');
    setValue(field, 'S3');
    button(target, '訂正を記録する').click();
    await tick();
    expect(argsOf(calls, 'correct_work')).toEqual([
      { id, changed: [{ field: 'shoot', before: 'S2', after: 'S3' }] },
    ]);
  });
});

describe('qr_image', () => {
  it('G-18 の相手の追加と G-20 の端末をつなぐは QR の画像を読んで欄に入れる（決め67）', async () => {
    const calls = record({
      list_grants: () => [],
      peers: () => [],
      renewals_due: () => [],
      pick_files: () => ['/qr.png'],
      decode_qr_image: () => 'https://c2pa4cosplayer.nrsd.jp/c#abc',
    });
    let { target } = mountScreen('G18');
    await tick();
    flushSync();
    target.querySelector<HTMLInputElement>('input[name="tab"][value="peers"]')!.click();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g18-read-qr').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'pick_files')).toContainEqual({ filter: ['png', 'jpg', 'jpeg'] });
    expect(argsOf(calls, 'decode_qr_image')).toEqual([{ image: '/qr.png' }]);
    expect(target.querySelector<HTMLInputElement>('#src')!.value).toBe(
      'https://c2pa4cosplayer.nrsd.jp/c#abc',
    );
    document.body.innerHTML = '';
    ({ target } = mountScreen('G20'));
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g20-read-qr').click();
    await tick();
    flushSync();
    expect(target.querySelector<HTMLInputElement>('#linksrc')!.value).toBe(
      'https://c2pa4cosplayer.nrsd.jp/c#abc',
    );
  });
});

describe('app_resume', () => {
  it('続きからは段で画面を決める：写真の選択は1枚なら G-25、2枚以上は G-09（決め71・項24）', async () => {
    const s = (id: string, stage: string, photos: number) => ({
      id,
      name: id,
      stage,
      updated_at: '2026-01-01T00:00:00Z',
      photos,
      exported: 0,
      thumb: null,
    });
    record({
      home_summary: () => ({
        ...(fixtureOf('home_summary') as object),
        sessions_in_progress: [
          s('s-apply', 'apply', 3),
          s('s-one', 'photos', 1),
          s('s-old', 'photos', 4),
          s('s-rights', 'rights', 2),
          s('s-export', 'export', 2),
        ],
      }),
      notices: () => [],
    });
    const { target, router } = mountScreen('G07');
    await tick();
    flushSync();
    const resumes = [...target.querySelectorAll<HTMLButtonElement>('button')].filter((b) =>
      b.textContent?.includes('続きから'),
    );
    const seen: [string, unknown][] = [];
    for (const b of resumes) {
      b.click();
      seen.push([router.current, router.params]);
    }
    expect(seen).toEqual([
      ['G09', { session: 's-apply' }],
      ['G25', { target: { kind: 'session', id: 's-one', photo: 0 }, from: 'G07' }],
      ['G09', { session: 's-old' }],
      ['G10', { session: 's-rights' }],
      ['G11', { session: 's-export' }],
    ]);
  });
});

// 決め244（app-client の決め171）：書き出しの間の作業を消すのは STO-016 で断られる。G-07 は誤りを表示に出し、確かめの
// 窓を閉じる（前は誤りを受けず、窓が閉じず何も示さなかった）
describe('g07_delete_shows_the_refusal', () => {
  it('作業を消すのが断られると誤りを示し、確かめの窓を閉じる', async () => {
    const s = {
      id: 's-export',
      name: '撮影',
      stage: 'export',
      updated_at: '2026-01-01T00:00:00Z',
      photos: 2,
      exported: 0,
      thumb: null,
    };
    record({
      home_summary: () => ({
        ...(fixtureOf('home_summary') as object),
        sessions_in_progress: [s],
      }),
      notices: () => [],
      session_delete: () => Promise.reject(new AppError('STO-016')),
    });
    const { target } = mountScreen('G07');
    await tick();
    flushSync();
    const del = [...target.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent?.trim() === JA['common.delete'],
    )!;
    del.click();
    flushSync();
    byTestId<HTMLButtonElement>(document.body, 'dialog-delete').click();
    await tick();
    flushSync();
    await tick();
    flushSync();
    expect(byTestId(target, 'error-view').getAttribute('data-number')).toBe('STO-016');
    expect(document.body.querySelector('[data-testid="dialog-body"]')).toBeNull();
  });
});

// 決め83（第10章 G-11 の書き出しの前の確かめ、第4章 12.2）：知らせは種類の文言と写真の番号（1から）で出し、Rust の字を
// 出さない。要手直しがあっても中心が止めなければ「書き出す」を押せる。
describe('g11_precheck_shows_kind_and_photos', () => {
  it('要手直しと置く前の写真を文言と番号で示す', async () => {
    const pre = fixtureOf('precheck') as Record<string, unknown>;
    record({
      open_session: () => ({ ...SESSION, dest: '/rec' }),
      platform_residual: () => null,
      precheck: () => ({
        ...pre,
        issues: [
          { kind: 'NeedsFix', photos: [0, 2], preset: null },
          { kind: 'Pending', photos: [1], preset: null },
        ],
        can_start: true,
        refuse: null,
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    const text = target.textContent ?? '';
    expect(text).toContain('手直しが必要な写真があります');
    // 写真の番号の並びは画面の言語の並べ方（CLDR。ui の決め117）
    expect(text).toContain('1、3');
    expect(text).toContain('自動の配置をしていない写真があります');
    expect(text).not.toContain('NeedsFix');
    expect(byTestId<HTMLButtonElement>(target, 'g11-start').disabled).toBe(false);
    // 始められる時は止める理由も選び直しも出ない（決め159）
    expect(target.querySelector('[data-testid="error-view"]')).toBeNull();
    expect(target.querySelector('[data-testid="g11-rechoose-dest"]')).toBeNull();
  });

  // ui の決め231（R-3-1-1）：読めない写真の文に、HEIC・RAW の変換の案内を添える（G-08 と同じ案内）
  it('読めない写真に HEIC・RAW の変換の案内を添える', async () => {
    const pre = fixtureOf('precheck') as Record<string, unknown>;
    record({
      open_session: () => ({ ...SESSION, dest: '/rec' }),
      platform_residual: () => null,
      precheck: () => ({
        ...pre,
        issues: [{ kind: 'Unreadable', photos: [1], preset: null }],
        can_start: true,
        refuse: null,
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    const text = target.textContent ?? '';
    expect(text).toContain('読めない写真があります');
    expect(text).toContain('JPEG か PNG に変換');
  });

  // 決め159（第10章 6.3、台帳 STO-006・INP-027）：始めない時は理由を番号つきのエラーの型で示し、書き出し先の問題なら選び直させる
  it('空きが足りず始めない時は理由を示し、書き出し先を選び直すと確かめを引き直す', async () => {
    const pre = fixtureOf('precheck') as Record<string, unknown>;
    const calls = record({
      open_session: () => ({ ...SESSION, dest: '/full' }),
      platform_residual: () => null,
      pick_folder: () => '/roomy',
      precheck: (a) => ({
        ...pre,
        issues: a?.outDir === '/full' ? [{ kind: 'NotEnoughSpace', photos: [], preset: null }] : [],
        can_start: a?.outDir !== '/full',
        refuse: a?.outDir === '/full' ? 'STO-006' : null,
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    expect(byTestId(target, 'error-view').getAttribute('data-number')).toBe('STO-006');
    expect(byTestId<HTMLButtonElement>(target, 'g11-start').disabled).toBe(true);
    byTestId<HTMLButtonElement>(target, 'g11-rechoose-dest').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'precheck').map((a) => a?.outDir)).toEqual(['/full', '/roomy']);
    expect(target.querySelector('[data-testid="error-view"]')).toBeNull();
    expect(byTestId<HTMLButtonElement>(target, 'g11-start').disabled).toBe(false);
  });
});

// 決め84（第10章 5）：書き出しの型の名と素材の関係は文言で示し、内部の名（serde の字・Rust の Debug の字）を出さない。
describe('preset_and_relationship_words', () => {
  it('G-08 の型の選びは文言の名（微博・小紅書）で、選びの値は今のまま', async () => {
    record({
      list_presets: () => [
        { id: 'x' },
        { id: 'weibo' },
        { id: 'xiaohongshu' },
        { id: 'delivery' },
        { id: { custom: '私の型' } },
      ],
    });
    const { target } = mountScreen('G08');
    await tick();
    flushSync();
    const box = target.querySelector('input[name="presets"]')!.closest('fieldset')!;
    const text = box.textContent ?? '';
    expect(text).toContain(JA['preset.weibo']);
    expect(text).toContain(JA['preset.xiaohongshu']);
    expect(text).toContain('私の型');
    expect(text).not.toMatch(/weibo|xiaohongshu/);
    expect(target.querySelector('input[name="presets"][value="weibo"]')).not.toBeNull();
  });
  it('G-11 の識別番号の一覧と投稿先ごとの残り方の案内は型の名を文言で（受け渡し用・自分で決めた型の名）', async () => {
    const mine = { custom: '私の型' };
    record({
      open_session: () => ({ ...SESSION, dest: '/rec', presets: ['x', 'delivery', mine] }),
      platform_residual: () => true,
      start_export: () => null,
      export_result: () => ({
        ...(fixtureOf('export_result') as object),
        running: false,
        failures: [],
        notes: [],
        exported: [
          [0, 'x', 'AAAAA-AAAAA-AAA'],
          [0, 'delivery', 'BBBBB-BBBBB-BBB'],
          [0, mine, 'CCCCC-CCCCC-CCC'],
          [1, { custom: '別の型' }, 'DDDDD-DDDDD-DDD'],
          [1, mine, 'EEEEE-EEEEE-EEE'],
        ],
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g11-start').click();
    await new Promise((r) => setTimeout(r, 1100));
    flushSync();
    const ids = byTestId(target, 'g11-ids').textContent ?? '';
    expect(ids).toContain(`(${JA['preset.x']})`);
    expect(ids).toContain(`(${JA['preset.delivery']})`);
    expect(ids).toContain('(私の型)');
    expect(ids).toContain('(別の型)');
    expect(ids).not.toMatch(/\(x\)|\(delivery\)|object Object/);
    const text = target.textContent ?? '';
    expect(text).toContain(`${JA['preset.x']}：`);
    expect(text).toContain(`${JA['preset.delivery']}：`);
    expect(text).toContain('私の型：');
    expect(text).not.toMatch(/x：|delivery：/);
  });
  it('G-11 は書き出しの途中に、ここまでに失敗した写真の数を示す（第3章 9。決め141）', async () => {
    const r = fixtureOf('export_result') as { failures: unknown[] };
    record({
      open_session: () => ({ ...SESSION, dest: '/rec' }),
      platform_residual: () => null,
      start_export: () => null,
      export_result: () => ({
        ...r,
        running: true,
        failures: [{ photo: 2, number: 'IMG-001', detail: null }],
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g11-start').click();
    await new Promise((res) => setTimeout(res, 1100));
    flushSync();
    expect(byTestId(target, 'g11-running-failures').textContent).toContain('1');
  });
  it('G-13 は表にない検証の状態ごとに、その状態の英語の説明を添える（第3章 10.2。決め142、core-sign の決め69）', async () => {
    const insp = fixtureOf('inspect_image') as T.core_sign.inspector.Inspection;
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({
        ...insp,
        // 同じ番号が記録ごとに別の説明で出る（c2pa-rs の assertion.hashedURI.match）
        validation_codes: [
          ['something.else', true, 'matched: first'],
          ['something.else', true, 'matched: second'],
        ],
        status_words: { 'something.else': 'core.sign.status.other' },
      }),
      match_image: () => null,
    });
    const { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    const shown = Array.from(target.querySelectorAll('[data-testid="g13-explanation"]')).map(
      (e) => e.textContent,
    );
    expect(shown).toHaveLength(2);
    expect(shown[0]).toContain('matched: first');
    expect(shown[1]).toContain('matched: second');
  });
  it('G-13 の素材の関係は文言で（C2PA の字・Rust の名を出さない）', async () => {
    const insp = fixtureOf('inspect_image') as T.core_sign.inspector.Inspection;
    const ing = (title: string, relationship: string) => ({
      title,
      relationship,
      has_identity: false,
      signer_root_sha256: null,
    });
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({
        ...insp,
        ingredients: [ing('a.jpg', 'parent_of'), ing('g1.json', 'input_to'), ing('b.png', 'component_of')],
      }),
      match_image: () => null,
    });
    const { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await tick();
    flushSync();
    const text = target.textContent ?? '';
    for (const k of ['parent_of', 'input_to', 'component_of']) {
      expect(JA[`ingredient_relationship.${k}`]).toBeTruthy();
      expect(text).toContain(JA[`ingredient_relationship.${k}`]);
    }
    expect(text).not.toMatch(/parent_of|input_to|component_of|ParentOf/);
  });
});

// 決め88（第2章 2.3「書き出しの作業ごとに G-08 で変えられ」、第10章 G-08「この作業の役割（既定は署名の情報の役割）」）：
// 役割の選びは署名の情報の役割で始まり、承認を受けた者を選ぶと承認書の欄が出て、選んだ役割を作業に渡す。
describe('g08_session_role', () => {
  it('役割は署名の情報の役割で始まり、選んだ役割を作業に渡す', async () => {
    const calls = record({
      session_grid: () => ({
        schema: 'nrsd.session_snapshot/1',
        photos: [
          { index: 0, name: 'one.jpg', status: 'auto', exported: [], taken_at: '2026-05-01T10:00:00' },
        ],
      }),
      open_session: () => ({ ...SESSION, photo_count: 1, dest: '/rec' }),
      identity_status: () => ({ ...(fixtureOf('identity_status') as object), role: 'cosplayer' }),
      usable_grants: () => fixtureOf('usable_grants'),
      configure_session: () => ({ ...SESSION, photo_count: 1, stage: 'apply' }),
    });
    const { target } = mountScreen('G08', { session: SESSION.id });
    await tick();
    flushSync();
    const radio = (v: string) => target.querySelector<HTMLInputElement>(`input[name="role"][value="${v}"]`);
    expect(radio('cosplayer')?.checked).toBe(true);
    const grantShown = () =>
      [...target.querySelectorAll('label')].some((l) => l.textContent?.trim().startsWith(JA['g08.grant']!));
    expect(grantShown()).toBe(false);
    radio('authorized')!.click();
    flushSync();
    expect(grantShown()).toBe(true);
    // 承認書を選んでから撮影者に戻すと、承認書は作業に渡らない（承認書は承認を受けた者の時だけ）
    const grantSelect = [...target.querySelectorAll('label')]
      .find((l) => l.textContent?.trim().startsWith(JA['g08.grant']!))!
      .querySelector('select')!;
    setValue(grantSelect, 'fixed-1', 'change');
    radio('photographer')!.click();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g08-next').click();
    await tick();
    const c = argsOf(calls, 'configure_session')[0] as { input: Record<string, unknown> };
    expect(c.input).toMatchObject({ role: 'photographer', grant_id: null });
  });
});

// 決め86（第4章 3.4「その字の下に印を付けて知らせる」、第10章 G-25「足りない字の印」）：層の中身を写した行で足りない字に
// 印を付け、命令には層の書式のフォントの並びを渡す（配置と同じ鎖。app-client の決め91）。
describe('g25_missing_glyph_marks', () => {
  it('層の中身の足りない字に印を付け、警告の行は「どのフォントにも無い字」', async () => {
    type Layer = { id: string; content?: string; style?: { fonts: unknown[] } };
    const tpl = DOC.template as { blocks: { id: string; layers: Layer[] }[] };
    const layer = { ...tpl.blocks[0]!.layers[0]!, content: 'a\u{13000}b' };
    const doc = { ...DOC, template: { ...DOC.template, blocks: [{ ...tpl.blocks[0]!, layers: [layer] }] } };
    const calls = record({
      edit_document: () => doc,
      missing_glyphs: () => ['\u{13000}'],
    });
    const id = DOC.template.id as string;
    const { target } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    target.querySelector<HTMLButtonElement>('.lname')!.click();
    await tick();
    flushSync();
    const marks = byTestId(target, 'g25-glyph-marks');
    expect(marks.textContent).toBe('a\u{13000}b');
    expect([...marks.querySelectorAll('.miss')].map((e) => e.textContent)).toEqual(['\u{13000}']);
    expect(JA['g25.missing_glyphs']).toContain('どのフォントにも無い字');
    expect(argsOf(calls, 'missing_glyphs').at(-1)).toEqual({
      text: 'a\u{13000}b',
      fonts: layer.style!.fonts,
      vertical: false,
    });
  });
});

// 決め87：G-04 の投稿先の名は presetLabel（`1dbe0d8` で `platform.*` を消した戻り）。
describe('g04_platform_words', () => {
  it('投稿先の選びと掲げ方の画像の名は文言（微博・小紅書）で、鍵の字を出さない', async () => {
    record({});
    const { target } = mountScreen('G04');
    await tick();
    flushSync();
    const text = target.textContent ?? '';
    expect(text).toContain(JA['preset.weibo']);
    expect(text).toContain(JA['preset.xiaohongshu']);
    expect(text).not.toContain('platform.');
    expect(target.querySelector('.howto-image')?.getAttribute('aria-label') ?? '').not.toContain('platform.');
  });
});

// 決め85（第10章 5）：配置の知らせは種類の文言で示し、鍵の字を出さない。同じまとまりに同じ種類が2つあっても止まらない。
describe('layout_issue_words', () => {
  it('G-25 のプレビューの知らせ（同じまとまりの字が小さすぎる2つと足りない字）', async () => {
    record({
      preview: () => ({
        photo_preview: null,
        region: null,
        blocks: [],
        issues: [
          { block: 'b1', kind: 'TooSmall', chars: [] },
          { block: 'b1', kind: 'TooSmall', chars: [] },
          { block: 'b2', kind: 'MissingGlyph', chars: ['\u{13000}'] },
        ],
      }),
    });
    const id = DOC.template.id as string;
    const { target } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    const shown = [...target.querySelectorAll('.issue')].map((e) => e.textContent ?? '');
    expect(shown).toHaveLength(3);
    expect(shown.filter((s) => s === JA['layout_issue.TooSmall'])).toHaveLength(2);
    expect(shown[2]).toContain('\u{13000}');
    expect(shown.join('')).not.toContain('layout_issue.');
  });
  it('G-11 の確かめは字の無い写真を文言と番号で示す', async () => {
    const pre = fixtureOf('precheck') as Record<string, unknown>;
    record({
      open_session: () => ({ ...SESSION, dest: '/rec' }),
      platform_residual: () => null,
      precheck: () => ({
        ...pre,
        issues: [{ kind: 'MissingGlyph', photos: [1], preset: null }],
        can_start: true,
        refuse: null,
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    expect(JA['g11.issue.MissingGlyph']).toBeTruthy();
    expect(target.textContent).toContain(`${JA['g11.issue.MissingGlyph']}（2）`);
  });
});

describe('g11_dest', () => {
  it('書き出し先は画面の引数、無ければ作業の記録、どちらも無ければ選ばせる（決め71・UG9・UG10）', async () => {
    let dest: string | null = '/rec';
    const calls = record({
      open_session: () => ({ ...SESSION, dest }),
      platform_residual: () => null,
      pick_folder: () => '/picked',
      start_export: () => null,
      export_result: () => ({ ...(fixtureOf('export_result') as object), running: false }),
    });
    mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    expect(argsOf(calls, 'precheck')).toEqual([{ id: SESSION.id, outDir: '/rec' }]);
    document.body.innerHTML = '';
    mountScreen('G11', { session: SESSION.id, dest: '/arg' });
    await tick();
    expect(argsOf(calls, 'precheck').at(-1)).toEqual({ id: SESSION.id, outDir: '/arg' });
    dest = null;
    document.body.innerHTML = '';
    const before = argsOf(calls, 'precheck').length;
    const { target } = mountScreen('G11', { session: SESSION.id });
    await tick();
    flushSync();
    byTestId(target, 'g11-no-dest');
    expect(argsOf(calls, 'precheck').length).toBe(before);
    expect(target.querySelector('[data-testid="g11-start"]')).toBeNull();
    byTestId<HTMLButtonElement>(target, 'g11-choose-dest').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'precheck').at(-1)).toEqual({ id: SESSION.id, outDir: '/picked' });
    byTestId<HTMLButtonElement>(target, 'g11-start').click();
    await tick();
    expect(argsOf(calls, 'start_export')).toEqual([{ id: SESSION.id, outDir: '/picked' }]);
  });
});

describe('app_startup', () => {
  it('20年を過ぎた起動は作り直すかを確かめ、作り直すで G-19 へ。帯は登録を取り消せる（決め69・項7）', async () => {
    const calls = record({
      get_startup_state: () => ({
        ...STARTUP,
        state: 'over20_years',
        has_identity: true,
        consented_version: '1',
      }),
      crash_reports: () => [],
      cancel_register: () => null,
      notices: () => [],
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
    expect(document.body.textContent).toContain('個人のルートの作り直し');
    byTestId<HTMLButtonElement>(document, 'dialog-recreate').click();
    await tick();
    flushSync();
    expect(document.querySelector('#g19-title')).not.toBeNull();
    store.busy = 'register';
    store.receive({ kind: 'progress', op: 'register', done: 1, total: 5, eta_secs: null } as never);
    flushSync();
    button(document.querySelector('.progress')!, '取り消す').click();
    await tick();
    expect(calls.some((c) => c.cmd === 'cancel_register')).toBe(true);
  });
});

describe('privacy', () => {
  it('表示の配慮は URL をホストまでにし、元の値は変えない（決め47）', async () => {
    expect(maskUrl('https://x.com/aya/status/1', true)).toBe('x.com/…');
    expect(maskUrl('https://x.com/aya', false)).toBe('https://x.com/aya');
    expect(maskUrl('not a url', true)).toBe('…');
    expect(maskIn('本文 https://x.com/aya/status/1 です', ['https://x.com/aya/status/1'], true)).toBe(
      '本文 x.com/… です',
    );
    const detail = fixtureOf('case_detail') as { view: { case: { url: string; case_id: string } } };
    const url = detail.view.case.url;
    store.settings = [
      { key: 'device.display.privacy_mask', value: true, is_default: false, device_scoped: true },
    ] as never;
    record({});
    const { target } = mountScreen('G16', { case: detail.view.case.case_id });
    await tick();
    flushSync();
    expect(target.textContent).not.toContain(url);
    expect(target.textContent).toContain(`${new URL(url).host}/…`);
  });
});

// 決め74（第4章 9.2、第1章 10.3）：テンプレートの取り込みの結果を、取り込んだ・新しい版・写し・既にあるは知らせの文に、
// 断った理由は誤りの表示に出す。開いている文書は替えず、取り込んだ時は一覧を読み直す。
describe('g25_import', () => {
  const TPL = (fixtureOf('templates_import') as { Imported: { name: string; version: number } }).Imported;
  async function importWith(answer: unknown) {
    const calls = record({ pick_files: () => ['/in/a.nrsdtpl'], templates_import: () => answer });
    const id = DOC.template.id as string;
    const { target: root } = mountScreen('G25', { target: { kind: 'template', id } });
    await tick();
    flushSync();
    const listedBefore = argsOf(calls, 'templates_list').length;
    byTestId<HTMLButtonElement>(root, 'g25-import').click();
    await tick();
    flushSync();
    return { calls, root, id, listedBefore };
  }

  it('取り込んだ時は名前を知らせ、一覧を読み直し、開いている文書は替えない', async () => {
    const { calls, root, id, listedBefore } = await importWith({ Imported: TPL });
    expect(argsOf(calls, 'templates_import')).toEqual([{ path: '/in/a.nrsdtpl' }]);
    expect(byTestId(root, 'g25-notice').textContent).toContain(TPL.name);
    expect(argsOf(calls, 'templates_list').length).toBe(listedBefore + 1);
    expect(argsOf(calls, 'open_edit')).toEqual([{ target: { kind: 'template', id } }]);
    expect(root.querySelector('[data-testid="error-view"]')).toBeNull();
  });

  it('新しい版は名前と版を、写しは名前を知らせる', async () => {
    const v = await importWith({ NewVersion: { ...TPL, version: 7 } });
    const text = byTestId(v.root, 'g25-notice').textContent ?? '';
    expect(text).toContain(TPL.name);
    expect(text).toContain('7');
    const c = await importWith({ ImportedAsCopy: { ...TPL, name: `${TPL.name}（取り込み）` } });
    expect(byTestId(c.root, 'g25-notice').textContent).toContain(`${TPL.name}（取り込み）`);
  });

  it('既にある時は取り込まなかったことを知らせ、一覧は読み直さない', async () => {
    const { calls, root, listedBefore } = await importWith('AlreadyHave');
    expect(byTestId(root, 'g25-notice').textContent?.length).toBeGreaterThan(0);
    expect(argsOf(calls, 'templates_list').length).toBe(listedBefore);
  });

  it('断った理由は誤りの表示に番号で出す', async () => {
    const { root } = await importWith({ Rejected: { category: 'INP', number: 16, args: [] } });
    expect(byTestId(root, 'error-view').getAttribute('data-number')).toBe('INP-016');
    expect(root.querySelector('[data-testid="g25-notice"]')).toBeNull();
  });
});

// ui の決め229（R-2-3-2、第13章 H-25）：導入前の写真の限りと、原本を残す方法を G-01 と G-22 に出す
describe('pre_app_photos_on_g01_and_g22', () => {
  it('G-01 と G-22 が導入前の写真の文（原本を残す方法つき）を出す', async () => {
    record({});
    for (const [id, state] of [
      ['G01', 'before_first_run'],
      ['G22', 'normal'],
    ] as const) {
      const { target } = mountScreen(id, {}, state);
      await new Promise((r) => setTimeout(r, 30));
      flushSync();
      expect(target.textContent, id).toContain('示せる手がかりは原本と公開の事実に限られます');
      expect(target.textContent, id).toContain('消さずに残し');
    }
  });

  // ui の決め232（R-7-5-2、第7章 6.2）：共同での対応の考え方を G-15 と G-17 に出す
  it('G-15 と G-17 が共同での対応の文を出す', async () => {
    record({});
    for (const [id, params] of [
      ['G15', {}],
      ['G17', { case: 'fixed-1' }],
    ] as const) {
      const { target } = mountScreen(id, params);
      await new Promise((r) => setTimeout(r, 30));
      flushSync();
      expect(target.textContent, id).toContain('各自で申し立てられます');
      expect(target.textContent, id).toContain('ほかの人が申し立てたかは分かりません');
    }
  });

  // ui の決め230（R-7-3-1）：各国法の参照先を、事件の無い時も G-22 で読める（G-17 と同じ並び）
  it('G-22 が各国法の参照先（国・要旨・出典）を出す', async () => {
    record({});
    const { target } = mountScreen('G22');
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
    const card = byTestId(target, 'g22-laws');
    expect(card.textContent).toContain('各国法の参照先');
    expect(card.textContent).toContain('JP');
    expect(card.textContent).toContain('要旨');
    expect(card.textContent).toContain('出典');
  });
});

// ui の決め92：G-22 の用語は、文言の用語集（`glossary.<名>.term`。第10章 2.7・5）の語を全部出す（並びは画面が決める）
describe('g22_glossary_lists_every_term', () => {
  it('G-22 の用語に用語集の全部の語が出る', async () => {
    record({});
    const { target } = mountScreen('G22');
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
    const shown = [...target.querySelectorAll('dt')].map((e) => e.textContent?.trim());
    const terms = Object.entries(ja as Record<string, string>)
      .filter(([k]) => k.startsWith('glossary.') && k.endsWith('.term'))
      .map(([, v]) => v);
    expect(terms.filter((term) => !shown.includes(term))).toEqual([]);
  });
});

/** G-17 で立場・場所・同意を選んで「ひな形を表示」を押す（ui の決め93・94 の試験）。 */
async function showG17Draft(target: HTMLElement, settle: () => Promise<void>) {
  const words = ja as Record<string, string>;
  target.querySelector<HTMLInputElement>('input[name="standing"]')!.click();
  await settle();
  target.querySelector<HTMLInputElement>('input[name="venue"]')!.click();
  await settle();
  for (const box of target.querySelectorAll<HTMLInputElement>('.card input[type="checkbox"]')) box.click();
  flushSync();
  button(target, words['g17.show_draft']!).click();
  await settle();
}

// ui の決め163（(73)。第3章 7.2 の published）：元の投稿の記録は投稿の日を入れた時だけ送り（今日に決め打ちしない）、
// 一覧に投稿先の名と投稿の日を示す
describe('g12_published_date_and_platform', () => {
  it('URL だけなら日を送らず、日を入れればその日。一覧に投稿先の名と日', async () => {
    const words = ja as Record<string, string>;
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const calls = record({
      work_detail: () => ({
        ...detail,
        published: [{ url: 'https://x.com/p/1', platform: 'x', posted_on: '2026-10-12' }],
      }),
      record_published: () => null,
    });
    const { target } = mountScreen('G12', { work: detail.data.id.display });
    await tick();
    flushSync();
    const row = [...target.querySelectorAll('li')].find((l) => l.textContent?.includes('https://x.com/p/1'))!;
    expect(row.textContent).toContain(words['preset.x']!);
    expect(row.textContent).toContain(formatDate('ja', '2026-10-12', { dateOnly: true }));
    setValue(target.querySelector<HTMLInputElement>('#puburl')!, 'https://x.com/p/2');
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g12-add-published').click();
    await tick();
    setValue(target.querySelector<HTMLInputElement>('#puburl')!, 'https://x.com/p/3');
    setValue(target.querySelector<HTMLInputElement>('#pubdate')!, '2026-09-01');
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g12-add-published').click();
    await tick();
    expect(argsOf(calls, 'record_published').map((a) => a?.published)).toEqual([
      { url: 'https://x.com/p/2', platform: null, posted_on: null },
      { url: 'https://x.com/p/3', platform: null, posted_on: '2026-09-01' },
    ]);
  });
});

// ui の決め162（(72)。第7章 5 の手順1、第6章 3.1 の④）：運営者の特定の手順1は IP・ASN・国・組織・登録事業者・窓口を並べ、
// G-16 の IP の行にも ASN を添える
describe('operator_step_one_lists_who_and_where', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const summary = {
    ips: ['203.0.113.5'],
    countries: ['US'],
    orgs: ['Cloudflare, Inc.'],
    asns: ['AS13335'],
    abuse_contacts: ['abuse@cf.test'],
    registrar: 'Reg Inc',
  };
  it('G-17 の手順1に IP・ASN・組織・登録事業者が出て、ASN が無ければ ASN の行は無い', async () => {
    const opts = fixtureOf('guidance_options') as Record<string, unknown>;
    record({ guidance_options: () => ({ ...opts, operator_steps: [{ show_whois: summary }] }) });
    let { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    target.querySelector<HTMLInputElement>('input[name="standing"]')!.click();
    await settle();
    let rows = byTestId(target, 'g17-whois').textContent ?? '';
    for (const w of ['203.0.113.5', 'AS13335', 'US', 'Cloudflare, Inc.', 'Reg Inc', 'abuse@cf.test'])
      expect(rows).toContain(w);
    record({
      guidance_options: () => ({ ...opts, operator_steps: [{ show_whois: { ...summary, asns: [] } }] }),
    });
    ({ target } = mountScreen('G17', { case: 'fixed-1' }));
    await settle();
    target.querySelector<HTMLInputElement>('input[name="standing"]')!.click();
    await settle();
    rows = byTestId(target, 'g17-whois').textContent ?? '';
    expect(rows).not.toContain('ASN');
  });
  // ui の決め233（第7章 5 の手順4、D-9-7）：所在が分からない時は、断念する旨（このアプリで取れる手はここまで）を示す
  it('G-17 の手順4は所在が分からない事と断念する旨を示す', async () => {
    const opts = fixtureOf('guidance_options') as Record<string, unknown>;
    record({ guidance_options: () => ({ ...opts, operator_steps: ['give_up'] }) });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    target.querySelector<HTMLInputElement>('input[name="standing"]')!.click();
    await settle();
    const text = target.textContent ?? '';
    expect(text).toContain('所在は分かりませんでした');
    expect(text).toContain('このアプリで取れる手はここまで');
  });
  it('G-16 の IP の行に ASN を添える', async () => {
    const detail = fixtureOf('case_detail') as { view: { case: Record<string, unknown> } };
    const whois = {
      host: 'site.test',
      dns: { a: ['203.0.113.5'], aaaa: [], ptr: [] },
      ip_rdap: [
        {
          ip: '203.0.113.5',
          rdap_url: 'https://rdap.test',
          http_status: 200,
          org: 'Cloudflare, Inc.',
          asn: [13335],
        },
      ],
      domain_rdap: null,
      icp: null,
      failures: [],
    };
    record({
      case_detail: () => ({ ...detail, view: { ...detail.view, case: { ...detail.view.case, whois } } }),
    });
    const { target } = mountScreen('G16', { case: detail.view.case.case_id as string });
    await settle();
    expect(target.textContent).toContain('AS13335');
  });
});

// ui の決め94：G-17 は文面を受けた時に利用者の欄の全部の値を用意してから描く（文字の欄を値なしで Field に結ぶと Svelte が
// props_invalid_value を投げ、文面の欄が描けない）
describe('g17_draft_shows_text_fields', () => {
  it('ひな形を表示すると文面の欄と空の文字の欄が出る', async () => {
    record({});
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    const settle = async () => {
      await new Promise((r) => setTimeout(r, 30));
      flushSync();
    };
    await settle();
    await showG17Draft(target, settle);
    const words = ja as Record<string, string>;
    expect([...target.querySelectorAll('h2')].map((h) => h.textContent?.trim())).toContain(
      words['g17.draft'],
    );
    const id = target.querySelector<HTMLInputElement>('[id="uf-id"]');
    expect(id).not.toBeNull();
    expect(id!.value).toBe('');
  });
});

// ui の決め134：申し出を記録する時に受付の番号（あれば）を送る（第6章 6.1）
describe('g17_receipt_no', () => {
  it('受付の番号を入れて記録すると receipt_no が送られる', async () => {
    const calls = record({ record_filing: () => null });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    const settle = async () => {
      await new Promise((r) => setTimeout(r, 30));
      flushSync();
    };
    await settle();
    await showG17Draft(target, settle);
    const words = ja as Record<string, string>;
    setValue(target.querySelector<HTMLInputElement>('#g17-receipt')!, 'R-123');
    button(target, words['g17.record_filed']!).click();
    await settle();
    expect((argsOf(calls, 'record_filing')[0]?.input as { receipt_no: string | null }).receipt_no).toBe(
      'R-123',
    );
  });
});

// ui の決め93：主のボタンは確かめの窓の外で同時に1つまで（第10章 2.6「画面で1つだけの主な操作…1画面に1つ」）。区画の中の副の
// 操作は従、段が進んで主の操作が移る時は前の段のボタンを従にする。危ない操作のボタンは確かめの窓を通る物だけ
describe('one_primary_button', () => {
  const primaries = (root: ParentNode) =>
    [...root.querySelectorAll('button.btn.primary')].filter((b) => !b.closest('[role="dialog"]')).length;
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;

  it('G-07 の作業中の行の「続きから」は従', async () => {
    record({});
    const { target } = mountScreen('G07');
    await settle();
    expect(target.textContent).toContain('撮影');
    expect(primaries(target)).toBe(1);
  });

  it('G-01 のリンクの途中は「始める」が従', async () => {
    record({ keystore_status: () => 'file_unset' });
    const { target } = mountScreen('G01', {}, 'before_first_run');
    await settle();
    byTestId<HTMLButtonElement>(target, 'g01-link').click();
    await settle();
    expect(target.querySelector('#g01-link-title')).not.toBeNull();
    expect(primaries(target)).toBe(1);
  });

  it('G-08 の独自の形の欄の「保存」は従', async () => {
    record({});
    const { target } = mountScreen('G08');
    await settle();
    byTestId<HTMLButtonElement>(target, 'g08-custom-open').click();
    await settle();
    expect(byTestId(target, 'g08-custom')).not.toBeNull();
    expect(primaries(target)).toBe(1);
  });

  it('G-17 の文面を作った後は「文面を作る」が従', async () => {
    record({});
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    await showG17Draft(target, settle);
    // 「ひな形」の字はボタン「ひな形を表示」にも含まれるので、文面の欄が出たことは見出しで確かめる（段2設計 決め94 の項2）
    expect([...target.querySelectorAll('h2')].map((h) => h.textContent?.trim())).toContain(
      words['g17.draft'],
    );
    expect(primaries(target)).toBe(1);
  });

  it('G-18 の安全番号の確かめ待ちの間は「追加」が従', async () => {
    record({});
    const { target } = mountScreen('G18');
    await settle();
    target.querySelector<HTMLInputElement>('input[value="peers"]')!.click();
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#src')!, 'NRSD-400P6-78AVQ-V66VC-2GZ51');
    button(target, words['common.add']!).click();
    await settle();
    expect(button(target, words['g18.mark_confirmed']!)).toBeTruthy();
    expect(primaries(target)).toBe(1);
  });

  it('G-22 の文面の後は「文面を作る」が従', async () => {
    record({});
    const { target } = mountScreen('G22');
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#fb-body')!, '動かない');
    button(target, words['g22.compose']!).click();
    await settle();
    expect(button(target, words['g22.open_mail']!)).toBeTruthy();
    expect(primaries(target)).toBe(1);
  });

  it('G-20 の TSA のアカウントを外すボタンは危ない操作の色にしない（確かめの窓が無い）', async () => {
    record({ tsa_accounts: () => [{ id: 't1', name: '認定 TSA', url: 'https://tsa.example.jp/' }] });
    const { target } = mountScreen('G20');
    await settle();
    const remove = [...target.querySelectorAll<HTMLButtonElement>('li button')].find(
      (b) =>
        b.closest('li')?.textContent?.includes('認定 TSA') &&
        b.textContent?.includes(words['common.remove']!),
    );
    expect(remove).toBeTruthy();
    expect(remove!.classList.contains('danger')).toBe(false);
  });
});

// ui の決め95：第10章 4 の行が示す物を画面に出す（R-3-2-2 の C2PA の版、R-5-3-1 の同封文書の版、R-8-2-1 のデータの場所）
describe('req_table_versions_and_data_location', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  /** 見出し（dt）の次の値（dd）の字。見出しが無ければ null。 */
  const valueOf = (root: ParentNode, label: string | undefined) => {
    const dt = [...root.querySelectorAll('dt')].find((x) => label && x.textContent?.trim() === label);
    return dt?.nextElementSibling?.textContent?.trim() ?? null;
  };

  it('G-23 は c2pa-rs の版とクレームの版を示す', async () => {
    record({ about: () => ({ ...(fixtureOf('about') as object), c2pa_version: '9.8.7', claim_version: 5 }) });
    const { target } = mountScreen('G23');
    await settle();
    const v = valueOf(target, words['g23.c2pa_version']);
    expect(v).toContain('9.8.7');
    expect(v).toContain('5');
  });

  it('G-12 の作品の詳細は同封文書の版を示す', async () => {
    const detail = fixtureOf('work_detail') as { data: { rights: Record<string, unknown> } };
    record({
      work_detail: () => ({
        ...detail,
        data: { ...detail.data, rights: { ...detail.data.rights, ref_version: 7 } },
      }),
    });
    const { target } = mountScreen('G12', { work: 'fixed-1' });
    await settle();
    expect(valueOf(target, words['g12.d_enclosure_version'])).toContain('7');
  });

  it('G-10 はこの作業の同封文書の版を示す', async () => {
    record({ open_session: () => ({ ...SESSION, reference_version: 6 }) });
    const { target } = mountScreen('G10', { session: SESSION.id });
    await settle();
    expect(byTestId(target, 'g10-enclosure-version').textContent).toContain('6');
  });

  it('G-20 の「データの場所を開く」は open_data_dir を呼ぶ', async () => {
    const calls = record({});
    const { target } = mountScreen('G20');
    await settle();
    button(target, words['g20.open_data'] ?? '（文言が無い）').click();
    await settle();
    expect(calls.map((c) => c.cmd)).toContain('open_data_dir');
  });
});

// ui の決め96：G-17 は窓口の国の言語の原文の横に画面の言語の参考の訳を開いたまま並べ、訳がある時は送るのは原文と示す
// （第7章 3.3 の「言語」）
describe('g17_translation_beside_original', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const notes = (root: ParentNode) => [...root.querySelectorAll('p.note')].map((p) => p.textContent?.trim());

  it('訳のある文面は原文と訳を開いたまま並べ、注意の文を添える', async () => {
    record({});
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    await showG17Draft(target, settle);
    const tr = byTestId(target, 'g17-translation');
    expect(tr.closest('details')).toBeNull();
    expect(tr.getAttribute('lang')).toBe('ja');
    expect(byTestId(target, 'g17-draft-text').getAttribute('lang')).toBe('en');
    expect(words['g17.translation_note']).toBeTruthy();
    expect(notes(target)).toContain(words['g17.translation_note']);
  });

  it('訳の無い文面（窓口の言語が画面の言語と同じ）は原文だけで注意を出さない', async () => {
    const f = fixtureOf('guidance_draft') as { draft: Record<string, unknown> };
    record({ guidance_draft: () => ({ ...f, draft: { ...f.draft, translation: '', lang: 'ja' } }) });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    await showG17Draft(target, settle);
    expect(byTestId(target, 'g17-draft-text')).toBeTruthy();
    expect(target.querySelector('[data-testid="g17-translation"]')).toBeNull();
    expect(notes(target)).not.toContain(words['g17.translation_note']);
  });

  it('中国語の窓口の原文と、画面が中国語の時の訳は BCP 47 の zh-Hans で示す（第10章 5「字形」。UV15）', async () => {
    const f = fixtureOf('guidance_draft') as { draft: Record<string, unknown> };
    record({ guidance_draft: () => ({ ...f, draft: { ...f.draft, lang: 'zh' } }) });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    await showG17Draft(target, settle);
    expect(byTestId(target, 'g17-draft-text').getAttribute('lang')).toBe('zh-Hans');
    store.lang = 'zh';
    flushSync();
    expect(byTestId(target, 'g17-translation').getAttribute('lang')).toBe('zh-Hans');
  });
});

// ui の決め161（(71)。第2章 5.4、台帳 AUT-005〜009）：書類の取り込みは答えの種類ごとに示す。取り込まなかった書類を
// 「取り込みました」と言わない
describe('g18_import_result_by_kind', () => {
  const words = ja as Record<string, string>;
  const importWith = async (answer: unknown) => {
    record({ pick_files: () => ['/home/u/x.nrsdgrant'], import_grant: () => answer });
    const { target } = mountScreen('G18');
    await tick();
    flushSync();
    button(target, words['g18.import']!).click();
    await tick();
    await tick();
    flushSync();
    return target;
  };
  const doc = fixtureOf('create_grant');

  it('形式・署名の誤りは番号つきの誤りで示し、取り込んだと言わない', async () => {
    const target = await importWith({ Invalid: { category: 'AUT', number: 6, args: [] } });
    expect(byTestId(target, 'error-view').getAttribute('data-number')).toBe('AUT-006');
    expect(target.textContent).not.toContain(words['g18.imported']!);
  });

  it('期限の外と漏れの疑いは、その種類の文を示す', async () => {
    let target = await importWith({ OutOfTerm: doc });
    expect(
      [...target.querySelectorAll('p')].some((p) => p.textContent === words['g18.import_outofterm']),
    ).toBe(true);
    // 結果の知らせは告げ役へ届く（WCAG 4.1.3。ui の決め199）
    expect(announcer.status).toBe(words['g18.import_outofterm']);
    target = await importWith({ SuspectedLeakCode: doc });
    expect(target.querySelector('.warn')?.textContent).toContain(words['g18.import_suspectedleakcode']!);
  });
});

// ui の決め160（(70)。第5章 2.3、R-6-4-1）：G-16 は抵触の候補を件数だけでなく候補ごとの名で示し、A1 を許す時は確かめの
// 案内を出す（Rust の名を出さない）
describe('g16_violations_by_name', () => {
  it('候補ごとの名と A1 の確かめの案内を示す', async () => {
    const detail = fixtureOf('case_detail') as { view: { case: Record<string, unknown> } };
    const id = detail.view.case.case_id as string;
    record({
      case_detail: () => ({
        ...detail,
        view: {
          ...detail.view,
          case: {
            ...detail.view.case,
            violations: ['commercial_use', { out_of_scope_publication: { a1_check: true } }],
          },
        },
      }),
    });
    const { target } = mountScreen('G16', { case: id });
    await tick();
    flushSync();
    const words = ja as Record<string, string>;
    const list = byTestId(target, 'g16-violations').textContent ?? '';
    expect(list).toContain(words['core.case.violation.commercial_use']!);
    expect(list).toContain(words['core.case.violation.out_of_scope_publication_a1']!);
    expect(list).not.toContain('a1_check');
    expect(list).not.toContain('commercial_use');
  });
});

// ui の決め97：G-16 の「法的な助言ではありません」は事件の読み込みの状態に依らず最下部に示す（第10章 6.2「常に示す」）
describe('g16_disclaimer_always', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const disclaimers = (root: ParentNode) =>
    [...root.querySelectorAll('p.disclaimer')].filter((p) =>
      p.textContent?.includes(words['legal.disclaimer']!),
    ).length;

  it('読めた事件でも、読めない事件でも1つ示す', async () => {
    record({});
    const ok = mountScreen('G16', { case: 'fixed-1' });
    await settle();
    expect(ok.target.querySelector('h1')).not.toBeNull();
    expect(disclaimers(ok.target)).toBe(1);
    record({ case_detail: () => Promise.reject(new AppError('CAS-001')) });
    const bad = mountScreen('G16', { case: 'fixed-9' });
    await settle();
    expect(bad.target.textContent).toContain('CAS-001');
    expect(disclaimers(bad.target)).toBe(1);
  });
});

// ui の決め98・app-client の決め95：第12章 6「画面へ戻すもの」の G-22 の一文と G-17 の注意の囲み
describe('legal_returns_to_screens', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;

  it('G-22 は文面を作ると、NRSD が受け取る物と使い道の一文（鍵の字でなく）と規約への案内を示す', async () => {
    record({});
    const { target } = mountScreen('G22');
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#fb-body')!, '動かない');
    button(target, words['g22.compose']!).click();
    await settle();
    const sentence = words['core.client.feedback.privacy'];
    expect(sentence).toBeTruthy();
    const note = [...target.querySelectorAll('p.note')].find((p) => p.textContent?.includes(sentence!));
    expect(note).toBeTruthy();
    expect(note!.textContent).toContain(words['g23.terms']!);
  });

  it('G-17 の「さらに備えるには」の注意（参照情報の note）は囲みで示す', async () => {
    const step = {
      country: 'JP',
      area: 'registration',
      L: 'L-22',
      summary: { ja: '著作権の登録', zh: '著作权登记', en: 'Copyright registration' },
      note: { ja: '実名の登録では本名が公開される', zh: '实名登记会公开本名', en: 'The real name is public' },
      url: 'https://www.bunka.go.jp/',
      official: true,
      checked_at: '2026-10-10',
    };
    record({ references: () => ({ laws: [], further_steps: [step] }) });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    const box = [...target.querySelectorAll('.warnbox')].find((e) =>
      e.textContent?.includes('実名の登録では本名が公開される'),
    );
    expect(box).toBeTruthy();
    expect(box!.getAttribute('role')).toBe('note');
  });
});

// ui の決め99・core-case の決め46：第2章が画面に返す3つ（G-24 の似た名前の注意、G-18 の相手が本アプリを使わない時、
// G-19 の進行中の書き出し）
describe('chapter2_returns_to_screens', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const hasText = (root: ParentNode, sel: string, text: string | undefined) =>
    !!text && [...root.querySelectorAll(sel)].some((e) => e.textContent?.includes(text));

  it('G-24 は署名者の名が見分けにくい時に注意を示す', async () => {
    const c = fixtureOf('clues') as Record<string, unknown>;
    record({ clues: () => ({ ...c, similar_handle: true }) });
    const { target } = mountScreen('G24', { path: '/a.jpg' });
    await settle();
    expect(hasText(target, '.warn', words['g13.similar_handle'])).toBe(true);
    record({ clues: () => ({ ...c, similar_handle: false }) });
    const other = mountScreen('G24', { path: '/b.jpg' });
    await settle();
    expect(hasText(other.target, '.warn', words['g13.similar_handle'])).toBe(false);
  });

  it('届いたテンプレートの知らせは G-25 を開き、G-25 はその道で1度取り込む（第13章 H-50。決め146）', async () => {
    const path = '/data/inbox/templates/t-0000aaaa.nrsdtpl';
    expect(noticeTarget('template_arrived', { path })).toEqual(['G25', { importTpl: path }]);
    const calls = record({ templates_import: () => 'AlreadyHave' });
    mountScreen('G25', { importTpl: path });
    await settle();
    expect(argsOf(calls, 'templates_import')).toEqual([{ path }]);
  });

  it('G-24 は画質の低い画像を「照合に向かない画像」と示す（第3章 6。決め144）', async () => {
    const c = fixtureOf('clues') as Record<string, unknown>;
    record({ clues: () => ({ ...c, pdq_distance: null, pdq_unusable: true }) });
    const { target } = mountScreen('G24', { path: '/a.jpg' });
    await settle();
    expect(byTestId(target, 'g24-pdq').textContent).toContain(words['match.pdq_unusable']!);
  });

  it('G-18 は共同の権利の書面の所で、相手が本アプリを入れれば作れると示す', async () => {
    record({});
    const { target } = mountScreen('G18');
    await settle();
    target.querySelector<HTMLInputElement>('input[name="tab"][value="co"]')!.click();
    await settle();
    expect(hasText(target, 'p.note', words['g18.co_help'])).toBe(true);
    expect(hasText(target, 'p.note', words['g18.co_needs_app'])).toBe(true);
  });

  it('G-19 は入力を直しても進行中の書き出しには効かないと示す', async () => {
    record({});
    const { target } = mountScreen('G19');
    await settle();
    expect(hasText(target, 'p.note', words['g19.edit_during_export'])).toBe(true);
  });
});

// ui の決め100・app-client の決め97・core-backup の決め50：第3〜13章が画面に返す物（(21)）
describe('chapters3to13_returns_to_screens', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const hasText = (root: ParentNode, sel: string, text: string | undefined) =>
    !!text && [...root.querySelectorAll(sel)].some((e) => e.textContent?.includes(text));

  it('G-12 の作品の詳細の識別番号を写せる（第3章 7.1）', async () => {
    let written = '';
    Object.defineProperty(navigator, 'clipboard', {
      value: { writeText: async (s: string) => void (written = s) },
      configurable: true,
    });
    try {
      record({});
      const { target } = mountScreen('G12', { work: 'fixed-1' });
      await settle();
      const id = target.querySelector('h2[lang="en"]')!.textContent!.trim();
      byTestId<HTMLButtonElement>(target, 'g12-copy-id').click();
      await settle();
      expect(written).toBe(id);
    } finally {
      Reflect.deleteProperty(navigator, 'clipboard');
    }
  });

  it('照合の段の名と事件の一覧の印は第6章 4.1 の表示の文', () => {
    expect(words['match_level.watermark']).toBe('一致（透かし）');
    expect(words['match_level.pdq_near']).toBe('ほぼ一致（見た目の指紋）');
    expect(words['match_level.pdq_similar']).toBe('似ている（見た目の指紋）：加工された同じ写真の可能性');
    expect(words['match_level.iscc']).toBe('ほぼ一致（内容の符号）');
    expect(words['match_level.other_owner']).toBe('他の人の番号の透かし');
    expect(words['match_level.unconfirmed']).toBe('一致を確認できません');
    expect(words['g15.unconfirmed_registration']).toBe('一致を確認できない登録');
  });

  it('G-13 は他の人の番号の透かしなら、他人の C2PA署名が無くても G-24 へ案内する', async () => {
    const insp = fixtureOf('inspect_image') as Record<string, unknown>;
    const m = fixtureOf('match_image') as Record<string, unknown>;
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({ ...insp, existing: 'None', signer: null }),
      match_image: () => ({ ...m, level: 'other_owner', work_refs: [], groups: [] }),
    });
    const { target, router } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await settle();
    button(target, words['g13.to_clues']!).click();
    await settle();
    expect(router.current).toBe('G24');
  });

  it('G-14 は他の人の番号の透かしなら、入力が残らない旨と G-24 への道を示す', async () => {
    const m = fixtureOf('match_image') as Record<string, unknown>;
    record({
      pick_files: () => ['/r.jpg'],
      match_image: () => ({ ...m, level: 'other_owner', work_refs: [], groups: [] }),
    });
    const { target, router } = mountScreen('G14');
    await settle();
    button(target, words['common.choose_file']!).click();
    await settle();
    expect(hasText(target, 'p.note', words['g14.other_owner_hint'])).toBe(true);
    button(target, words['g13.to_clues']!).click();
    await settle();
    expect(router.current).toBe('G24');
    expect(router.params.path).toBe('/r.jpg');
  });

  it('G-15 の一致を確認できない事件の印は「一致を確認できない登録」', async () => {
    const cases = fixtureOf('list_cases') as Record<string, unknown>[];
    record({ list_cases: () => cases.map((c) => ({ ...c, unconfirmed: true })) });
    const { target } = mountScreen('G15');
    await settle();
    expect(hasText(target, '.note', words['g15.unconfirmed_registration'])).toBe(true);
  });

  it('G-15 の転載サイトの束に最初の登録日を出す（第6章 8。決め126）', async () => {
    const cases = fixtureOf('list_cases') as Record<string, unknown>[];
    const at = '2026-01-02T03:04:05Z';
    record({ list_cases: () => cases.map((c) => ({ ...c, first_registered: at })) });
    const { target } = mountScreen('G15');
    await settle();
    const want = words['g15.first_registered']!.replace('{date}', formatDate('ja', at, { dateOnly: true }));
    expect(hasText(target, '.note', want)).toBe(true);
  });

  it('G-13 は画像の無いフォルダーで「画像がありません」と示し、件数を並べない（第5章 4）', async () => {
    const f = fixtureOf('verify_enclosure_folder') as Record<string, unknown>;
    record({ pick_folder: () => '/f', verify_enclosure_folder: () => ({ ...f, images: [] }) });
    const { target } = mountScreen('G13');
    button(target, words['g13.choose_folder']!).click();
    await settle();
    expect(hasText(target, 'p', words['g13.no_images'])).toBe(true);
    expect(target.querySelector('[data-testid="g13-folder-counts"]')).toBeNull();
  });

  it('G-07 は置き場ごとの最後に検証が通った日時を示す（第10章 3.5、第8章 5.5）', async () => {
    const h = fixtureOf('home_summary') as Record<string, unknown>;
    const dest = (id: string, kind: Record<string, string>) => ({
      id,
      ...kind,
      path: `/m/${id}`,
      added_at: '2026-12-01T00:00:00Z',
    });
    record({
      home_summary: () => ({
        ...h,
        backup_verified: [
          { dest: dest('d1', { kind: 'removable', label: 'USB-A' }), last_verified: '2026-12-05T01:02:03Z' },
          { dest: dest('d2', { kind: 'cloud_folder', provider: 'Dropbox' }), last_verified: null },
        ],
      }),
    });
    const { target } = mountScreen('G07');
    await settle();
    const top = byTestId(target, 'g07-backup-verified');
    expect(top.textContent).toContain('USB-A');
    expect(top.textContent).toContain('Dropbox');
    expect(top.textContent).toContain(words['g07.not_verified']!);
  });
});

// ui の決め101・core-case の決め48：G-07 の右に、進行中の事件を状況と次にすることの一言で（第10章 3.3）
describe('g07_cases_next_step', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;

  it('取り下げを除く新しい順に5件、状況と次にすること、押すと G-16', async () => {
    const h = fixtureOf('home_summary') as Record<string, unknown>;
    const c = (id: string, at: string, kind: string, withdrawn = false) => ({
      case_id: id,
      url: `https://ex.com/${id}`,
      registered_at: at,
      latest_kind: kind === 'filed' ? 'checked' : kind,
      state_kind: kind,
      last_checked: null,
      priority: false,
      unconfirmed: false,
      withdrawn,
      timestamp_pending: false,
    });
    const cases = [
      c('c1', '2026-12-01T00:00:00Z', 'registered'),
      c('c2', '2026-12-02T00:00:00Z', 'filed'),
      c('c3', '2026-12-03T00:00:00Z', 'response'),
      c('c4', '2026-12-04T00:00:00Z', 'removed'),
      c('c5', '2026-12-05T00:00:00Z', 'reposted'),
      c('c6', '2026-12-06T00:00:00Z', 'filed', true),
      c('c0', '2026-11-30T00:00:00Z', 'registered'),
    ];
    const domain = {
      host: 'ex.com',
      count: cases.length,
      first_registered: '2026-11-30T00:00:00Z',
      last_checked: null,
      priority: false,
      unconfirmed: false,
      cases,
    };
    for (const k of ['registered', 'filed', 'response', 'removed', 'reposted'])
      expect(words[`g07.next.${k}`], k).toBeTruthy();
    record({ home_summary: () => ({ ...h, cases: [domain] }) });
    const { target, router } = mountScreen('G07');
    await settle();
    const rows = [...target.querySelectorAll<HTMLButtonElement>('[data-testid="g07-case-row"]')];
    expect(rows.map((r) => r.dataset.case)).toEqual(['c5', 'c4', 'c3', 'c2', 'c1']);
    expect(rows[3]!.textContent).toContain(words['status.filed']!);
    expect(rows[3]!.textContent).toContain(words['g07.next.filed']!);
    rows[3]!.click();
    await settle();
    expect(router.current).toBe('G16');
    expect(router.params.case).toBe('c2');
  });
});

// ui の決め103 (b)(c)：G-14 の撮り方の案内と撮った日時の確かめ（第6章 2.2.2）、G-21 の先頭の更新のボタン（第10章 3.5）
describe('screen_elements_recheck', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;

  it('G-14 は画面の画像の撮り方を3つ示す', async () => {
    record({});
    const { target } = mountScreen('G14');
    await settle();
    for (const i of [1, 2, 3]) {
      expect(words[`g14.shot_howto_${i}`], `${i}`).toBeTruthy();
      expect(target.textContent).toContain(words[`g14.shot_howto_${i}`]!);
    }
  });

  it('G-14 の登録の結果の印で G-16 に撮った日時の確かめの文、印が無ければ出ない', async () => {
    const reg = fixtureOf('register_case') as Record<string, unknown>;
    record({ register_case: () => ({ ...reg, date_confirm_needed: true }) });
    // 初めてのページの記録の確かめの窓は済んだものとする（G14.svelte の register）
    sessionStorage.setItem('capture_confirmed', '1');
    const { target, router } = mountScreen('G14');
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#url')!, 'https://example.com/p/1');
    byTestId<HTMLButtonElement>(target, 'g14-register').click();
    await settle();
    sessionStorage.removeItem('capture_confirmed');
    expect(router.current).toBe('G16');
    expect(router.params.dateCheck).toBe(true);
    expect(words['g16.date_check']).toBeTruthy();
    const g16 = mountScreen('G16', { case: 'fixed-1', dateCheck: true });
    await settle();
    expect(g16.target.textContent).toContain(words['g16.date_check']!);
    const plain = mountScreen('G16', { case: 'fixed-1' });
    await settle();
    expect(plain.target.textContent).not.toContain(words['g16.date_check']!);
  });

  it('G-21 の先頭の更新の欄に今すぐ再起動のボタン、忙しい間は押せない', async () => {
    record({});
    store.updateReady = '2026.12.2';
    const { target } = mountScreen('G21');
    await settle();
    const card = [...target.querySelectorAll('section > .card')].find((c) =>
      c.textContent?.includes(words['g21.update_on_close']!),
    )!;
    const b = [...card.querySelectorAll('button')].find((x) =>
      x.textContent?.includes(words['g21.restart_now']!),
    );
    expect(b).toBeTruthy();
    expect(b!.disabled).toBe(false);
    store.busy = 'backup';
    flushSync();
    expect(b!.disabled).toBe(true);
    store.busy = null;
    store.updateReady = null;
  });
});

// ui の決め104（(26)）：設定の項目の読み手。G-20 の権利文書の告知の文例（第10章 10「3段の写し（G-04 と同じ）」）と、
// G-10 の許可範囲の始め（作業の許可範囲、無ければ設定の既定と「AI の学習の既定」）。
describe('settings_readers', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const opts = fixtureOf('get_scope_options') as T.app_client.commands.exporting.ScopeOptions;
  // fixture の id は正規化で `fixed-N` になるので、本物の id（P1・P2、A1〜A3）に直す
  const OPTIONS = {
    ...opts,
    bases: opts.bases.map((b, i) => ({ ...b, id: ['P1', 'P2'][i]! })),
    addons: opts.addons.map((a, i) => ({ ...a, id: ['A1', 'A2', 'A3'][i]! })),
    current_countries: ['JP'],
  };
  const scopeOf = (calls: Call[]) =>
    (argsOf(calls, 'set_scope').at(-1) as { scope?: string } | undefined)?.scope;

  it('G-20 の権利文書に告知の文例の見出し・文・写す', async () => {
    const calls = record({});
    const { target } = mountScreen('G20');
    await settle();
    const sec = byTestId(target, 'g20-notice-texts');
    expect(sec.querySelector('h3')?.textContent).toBe(words['g20.notice_texts']);
    expect(sec.querySelector('pre')?.textContent).toBe((fixtureOf('notice_texts') as { text: string }).text);
    expect(button(sec, words['common.copy']!)).toBeTruthy();
    expect(argsOf(calls, 'notice_texts').at(-1)).toEqual({
      level: 'short',
      lang: 'ja',
      platform: 'x',
      registration: null,
    });
  });

  it('G-04 は掲げ方の投稿先と文例の段を変えると文例を引き直す（部品に移した後も）', async () => {
    const calls = record({});
    const { target } = mountScreen('G04');
    await settle();
    const last = () => argsOf(calls, 'notice_texts').at(-1);
    expect(last()).toEqual({ level: 'short', lang: 'ja', platform: 'x', registration: null });
    target.querySelector<HTMLInputElement>('input[type="radio"][value="weibo"]')!.click();
    await settle();
    expect(last()).toEqual({ level: 'short', lang: 'ja', platform: 'weibo', registration: null });
    target.querySelector<HTMLInputElement>('input[type="radio"][value="long"]')!.click();
    await settle();
    expect(last()).toEqual({ level: 'long', lang: 'ja', platform: 'weibo', registration: null });
  });

  it('G-04 の長の段で作品登録番号を入れると文例に送り、短の段で自己紹介に入らない時は知らせる（第5章 6.1、第2章 2.2。決め137）', async () => {
    const calls = record({
      notice_texts: (a) => ({
        text: '文例',
        chars: 170,
        fits: (a as { level: string }).level === 'long' ? null : false,
      }),
    });
    const { target } = mountScreen('G04');
    await settle();
    // 短の段：上限に入らない
    expect(byTestId(target, 'notice-fits').textContent).toContain('170');
    expect(target.querySelector('[data-testid="notice-registration"]')).toBeNull();
    target.querySelector<HTMLInputElement>('input[type="radio"][value="long"]')!.click();
    await settle();
    setValue(byTestId<HTMLInputElement>(target, 'notice-registration'), ' 第123号 ');
    await settle();
    expect(argsOf(calls, 'notice_texts').at(-1)).toMatchObject({ level: 'long', registration: '第123号' });
    // 長の段は自己紹介の上限を示さない
    expect(target.querySelector('[data-testid="notice-fits"]')).toBeNull();
  });

  it('G-20 は門が文例を断る状態（引き継ぎの窓）では文例を呼ばない', async () => {
    store.startup = { ...STARTUP, state: 'successor', has_identity: true, successor_instance: true };
    const calls = record({});
    const { target } = mountScreen('G20', {}, 'successor');
    await settle();
    expect(target.querySelector('[data-testid="g20-notice-texts"]')).toBeNull();
    expect(argsOf(calls, 'notice_texts')).toEqual([]);
  });

  it('G-10 は作業の許可範囲（P2+A1）で始める', async () => {
    const calls = record({
      get_scope_options: () => OPTIONS,
      open_session: () => ({ ...SESSION, rights: 'P2+A1' }),
    });
    mountScreen('G10', { session: SESSION.id });
    await settle();
    expect(scopeOf(calls)).toBe('P2+A1');
  });

  it('G-10 は作業に許可範囲が無ければ設定の既定で始め、AI の学習の既定が真なら A3 を入れる', async () => {
    store.settings = [
      { key: 'export.ai_training', value: true, is_default: false, device_scoped: false },
    ] as never;
    const calls = record({
      get_scope_options: () => OPTIONS,
      open_session: () => ({ ...SESSION, rights: null }),
    });
    mountScreen('G10', { session: SESSION.id });
    await settle();
    expect(scopeOf(calls)).toBe('P1+A3');
    store.settings = [];
    const plain = record({
      get_scope_options: () => OPTIONS,
      open_session: () => ({ ...SESSION, rights: null }),
    });
    mountScreen('G10', { session: SESSION.id });
    await settle();
    expect(scopeOf(plain)).toBe('P1');
  });

  it('G-10 は国を選ばない時もプレビューを出し、国なしで同封する物を示す（第5章 5。決め139）', async () => {
    const calls = record({
      get_scope_options: () => ({ ...OPTIONS, current_countries: [] }),
      preview_enclosure: () => [
        ['00_RIGHTS_README.txt', '共通部'],
        ['00_RIGHTS.json', '{}'],
      ],
    });
    const { target } = mountScreen('G10', { session: SESSION.id });
    await settle();
    expect(argsOf(calls, 'preview_enclosure').length).toBeGreaterThan(0);
    expect(target.querySelector('pre')?.textContent).toBe('共通部');
    expect(byTestId(target, 'g10-no-country').textContent).toBe(words['g10.no_country']);
  });
});

// ui の決め105（(27A)。台帳 INP-001〜006・011 の「欄の下に理由」「打ち間違いの可能性」「例を示す」）：欄の誤りは欄の下に出し、
// G-18 は確認済みの相手から選べる。
describe('ledger_fields', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const errText = (root: ParentNode, id: string) => root.querySelector(`#${id}-err`)?.textContent ?? '';
  const blur = (el: Element) => {
    el.dispatchEvent(new FocusEvent('blur'));
    flushSync();
  };
  const peer = (id: string, name: string, code: string, state: 'confirmed' | 'pending') => ({
    id,
    notice_code: code,
    root_sha256: '00',
    root_cert: '',
    name,
    state,
    confirmed_at: null,
    devices: [],
  });

  it('G-18 は確認済みの相手だけを選びに出し、選ぶと相手が入る。INP-005 は告知コードの欄の下に', async () => {
    const peers = () => [
      peer('p1', 'ちえ', 'NRSD-AAAAA-BBBBB-CCCCC-DDDDD', 'confirmed'),
      peer('p2', 'まだ', 'NRSD-EEEEE-FFFFF-GGGGG-HHHHH', 'pending'),
    ];
    const calls = record({ peers, pick_folder: () => '/out' });
    const { target } = mountScreen('G18');
    await settle();
    const sel = byTestId<HTMLSelectElement>(target, 'g18-pick-partner');
    expect([...sel.options].map((o) => o.value)).toEqual(['', 'p1']);
    setValue(sel, 'p1', 'change');
    expect(target.querySelector<HTMLInputElement>('#g-handle')!.value).toBe('ちえ');
    expect(target.querySelector<HTMLInputElement>('#g-code')!.value).toBe('NRSD-AAAAA-BBBBB-CCCCC-DDDDD');
    button(target, words['g18.create']!).click();
    await settle();
    expect((argsOf(calls, 'create_grant').at(-1) as { input: { to: unknown } }).input.to).toEqual({
      handle: 'ちえ',
      notice_code: 'NRSD-AAAAA-BBBBB-CCCCC-DDDDD',
    });
    record({
      peers,
      pick_folder: () => '/out',
      create_grant: () => {
        throw new AppError('INP-005');
      },
    });
    button(target, words['g18.create']!).click();
    await settle();
    expect(errText(target, 'g-code')).toContain(JA['err.INP-005.what']!);
    expect(target.querySelector('[data-testid="error-view"]')).toBeNull();
  });

  it('G-12 の識別番号の欄：通れば1件に絞り、INP-002 は欄の下に打ち間違いの可能性', async () => {
    const w = (fixtureOf('list_works') as Record<string, unknown>[])[0]!;
    record({
      list_works: () => [
        { ...w, id: 'AAAAA-BBBBB-CCC' },
        { ...w, id: 'DDDDD-EEEEE-FFF' },
      ],
      check_work_id: () => 'DDDDD-EEEEE-FFF',
    });
    const { target } = mountScreen('G12');
    await settle();
    const wid = target.querySelector<HTMLInputElement>('#wid')!;
    setValue(wid, 'ddddd eeeee fff');
    blur(wid);
    await settle();
    expect(target.textContent).toContain('DDDDD-EEEEE-FFF');
    expect(target.textContent).not.toContain('AAAAA-BBBBB-CCC');
    record({
      list_works: () => [{ ...w, id: 'AAAAA-BBBBB-CCC' }],
      check_work_id: () => {
        throw new AppError('INP-002');
      },
    });
    setValue(wid, 'ddddd eeeee ffg');
    blur(wid);
    await settle();
    expect(errText(target, 'wid')).toContain(JA['err.INP-002.next']!);
  });

  it('G-14 の転載の URL：正規化の INP-006 は欄の下に', async () => {
    record({
      normalize_url: () => {
        throw new AppError('INP-006');
      },
    });
    const { target } = mountScreen('G14');
    await settle();
    const url = target.querySelector<HTMLInputElement>('#url')!;
    setValue(url, 'not a url');
    blur(url);
    await settle();
    expect(errText(target, 'url')).toContain(JA['err.INP-006.what']!);
  });

  it('G-12 は同封文書を作り直した時に記録と合わないファイルを示す（第5章 4。決め138）', async () => {
    const detail = fixtureOf('work_detail') as { data: { id: { display: string } } };
    record({
      pick_folder: () => '/out',
      regenerate_enclosure: () => ['/out', ['00_RIGHTS_JP.txt']],
    });
    const { target } = mountScreen('G12', { work: detail.data.id.display });
    await settle();
    button(target, JA['g12.regenerate']!).click();
    await settle();
    expect(byTestId(target, 'g12-regenerated-differs').textContent).toContain('00_RIGHTS_JP.txt');
  });

  it('G-12 は訂正が効く作品を並べ、1つのボタンで作品ごとに訂正版を作る（第10章 3.7。決め136）', async () => {
    const row = (work_id: string, file: string) => ({
      work_id,
      file,
      since: 1,
      fixed: 2,
      reason: '窓口の訂正',
    });
    const calls = record({
      list_works: () => [],
      corrections_pending: () => [
        row('W1', 'texts/common/ja.md'),
        row('W1', 'texts/country/jp.ja.md'),
        row('W2', 'texts/common/ja.md'),
      ],
      errata: (a) => {
        const id = (a as { id: string }).id;
        return {
          files: id === 'W1' ? ['00_RIGHTS_ERRATA_2.txt'] : [],
          untraceable: false,
          name: id === 'W1' ? '00_RIGHTS_ERRATA_2.txt' : '',
          needs_dest: id === 'W2',
          default_dest: null,
        };
      },
    });
    const { target } = mountScreen('G12');
    await settle();
    // 作品ごとに1行（ファイルごとの行を重ねない）
    expect(byTestId(target, 'g12-errata-list').querySelectorAll('li').length).toBe(2);
    byTestId<HTMLButtonElement>(target, 'g12-errata-all').click();
    await settle();
    expect(argsOf(calls, 'errata')).toEqual([
      { id: 'W1', dest: null },
      { id: 'W2', dest: null },
    ]);
    const done = byTestId(target, 'g12-errata-all-done').textContent ?? '';
    expect(done).toContain('訂正版を 1 件作りました');
    expect(done).toContain('出力の場所が無い作品が 1 件あります');
  });

  it('G-16 の証拠一式の取り出しで、報告書に書き足した欄だけを送る（第6章 3.4。決め133）', async () => {
    const detail = fixtureOf('case_detail') as { view: { case: { case_id: string } } };
    const calls = record({ pick_folder: () => '/out', export_bundle: () => '/out/e.zip' });
    const { target } = mountScreen('G16', { case: detail.view.case.case_id });
    await settle();
    button(target, JA['g16.export_bundle']!).click();
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#bf-name')!, '山田');
    await settle();
    byTestId<HTMLButtonElement>(target, 'dialog-export').click();
    await settle();
    expect(argsOf(calls, 'export_bundle')[0]?.userFields).toEqual({ name: '山田' });
  });

  it('G-18 は共同の権利の書面の範囲（撮影日の期間を含む）と期限を送る（第2章 5.3。決め132）', async () => {
    const peers = fixtureOf('peers') as { id: string; state: string }[];
    const peer = { ...peers[0]!, state: 'confirmed' };
    const calls = record({
      list_grants: () => [],
      peers: () => [peer],
      renewals_due: () => [],
      co_rights_draft: () => ({ id: 'd' }),
      send_document: () => ({}),
    });
    const { target } = mountScreen('G18');
    await settle();
    target.querySelector<HTMLInputElement>('input[name="tab"][value="co"]')!.click();
    await settle();
    setValue(target.querySelector<HTMLSelectElement>('select')!, peer.id, 'change');
    byTestId<HTMLInputElement>(target, 'g18-co-all').click();
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#co-shoots')!, '夏のロケ');
    setValue(target.querySelector<HTMLInputElement>('#co-pstart')!, '2026-07-01');
    setValue(target.querySelector<HTMLInputElement>('#co-pend')!, '2026-07-31');
    setValue(target.querySelector<HTMLInputElement>('#co-start')!, '2026-08-01');
    setValue(target.querySelector<HTMLInputElement>('#co-end')!, '2027-07-31');
    await settle();
    button(target, JA['g18.co_send']!).click();
    await settle();
    const a = argsOf(calls, 'co_rights_draft')[0]!;
    expect(a.scope).toEqual({
      all: false,
      shoots: ['夏のロケ'],
      period: { start: '2026-07-01', end: '2026-07-31' },
    });
    expect(a.term).toEqual({ start: '2026-08-01', end: '2027-07-31' });
  });

  it('G-25 で作業を開いた時も写真の問題と控えから戻した版を示し、G-09 で直す道を置く（第4章 11.4・11.6。決め147）', async () => {
    record({
      open_session: () => ({ ...SESSION, missing: [0], changed: [], broken: [], restored_from: 2 }),
    });
    const { target, router } = mountScreen('G25', { target: { kind: 'session', id: SESSION.id, photo: 0 } });
    await settle();
    expect(byTestId(target, 'g25-restored').textContent).toContain('2');
    expect(byTestId(target, 'g25-missing').textContent).toContain('1');
    byTestId<HTMLButtonElement>(target, 'g25-fix-in-grid').click();
    await settle();
    expect(router.current).toBe('G09');
  });

  it('G-25 は確認済みの相手へテンプレートを直接送る（第4章 8.3。決め131）', async () => {
    const peers = fixtureOf('peers') as { id: string; name: string; state: string }[];
    const peer = { ...peers[0]!, state: 'confirmed' };
    const id = DOC.template.id as string;
    const calls = record({
      peers: () => [peer],
      templates_list: () => [{ ...DOC.template, assets: [] }],
      send_template: () => ({}),
    });
    const { target } = mountScreen('G25', { target: { kind: 'template', id } });
    await settle();
    byTestId<HTMLButtonElement>(target, 'g25-send-tpl').click();
    await settle();
    // フォントの行が無ければ窓を出さずに入れずに送る（決め135）
    expect(argsOf(calls, 'send_template')).toEqual([{ peer: peer.id, templateId: id, includeFonts: false }]);
  });

  it('G-25 は持ち込みのフォントのあるテンプレートを送る前に入れるかを確かめる（第4章 8.3。決め135）', async () => {
    const peers = fixtureOf('peers') as { id: string; name: string; state: string }[];
    const peer = { ...peers[0]!, state: 'confirmed' };
    const id = DOC.template.id as string;
    const font = { sha256: 'a'.repeat(64), kind: 'font', name: '持ち込みの書体' };
    const calls = record({
      peers: () => [peer],
      templates_list: () => [{ ...DOC.template, assets: [font] }],
      send_template: () => ({}),
    });
    const { target } = mountScreen('G25', { target: { kind: 'template', id } });
    await settle();
    byTestId<HTMLButtonElement>(target, 'g25-send-tpl').click();
    await settle();
    expect(argsOf(calls, 'send_template')).toEqual([]);
    byTestId<HTMLButtonElement>(target, 'dialog-with_fonts').click();
    await settle();
    expect(argsOf(calls, 'send_template')).toEqual([{ peer: peer.id, templateId: id, includeFonts: true }]);
  });

  it('G-18 は相手が作った共同の権利の書面に署名を加えて送り返す（第2章 5.2。決め130）', async () => {
    const peers = fixtureOf('peers') as { id: string; notice_code: string; state: string }[];
    const peer = { ...peers[0]!, state: 'confirmed' };
    const g = (fixtureOf('list_grants') as Record<string, unknown>[]).find((d) => d.kind === 'grant')!;
    const issuer = g.issuer as Record<string, unknown>;
    const doc = {
      ...g,
      id: 'co-1',
      kind: 'co_rights',
      issuer: { ...issuer, handle: 'あや', notice_code: peer.notice_code },
      co_party: { ...issuer, handle: 'わたし' },
      text: '撮影者と半分ずつ',
      signatures: [{}],
    };
    const calls = record({
      list_grants: () => [doc],
      peers: () => [peer],
      renewals_due: () => [],
      co_rights_countersign: () => ({ ...doc, signatures: [{}, {}] }),
      send_document: () => ({}),
    });
    const { target } = mountScreen('G18');
    await settle();
    target.querySelector<HTMLInputElement>('input[name="tab"][value="co"]')!.click();
    await settle();
    byTestId<HTMLButtonElement>(target, 'g18-co-countersign').click();
    await settle();
    expect(byTestId(target, 'g18-co-text').textContent).toContain('撮影者と半分ずつ');
    button(target, JA['g18.co_countersign_send']!).click();
    await settle();
    expect(argsOf(calls, 'co_rights_countersign')).toHaveLength(1);
    expect(argsOf(calls, 'send_document')[0]?.peer).toBe(peer.id);
  });

  it('消す前の窓に損害賠償の請求の期間と書き出しの勧めを出す（第1章 8.4。決め128）', async () => {
    const keys = ['case.retention.jp_cn', 'case.retention.us', 'case.retention.export'];
    const notice = fixtureOf('retention_notice') as Record<string, unknown>;
    record({ retention_notice: () => ({ ...notice, filed_cases: 1, retention_keys: keys }) });
    const g20 = mountScreen('G20').target;
    await tick();
    flushSync();
    button(g20, JA['g20.wipe']!).click();
    await tick();
    flushSync();
    const lines = [...g20.querySelectorAll('[data-testid="g20-retention"]')].map((e) =>
      e.textContent?.trim(),
    );
    expect(lines).toEqual(keys.map((k) => JA[k]));
    const detail = fixtureOf('case_detail') as { view: { case: { case_id: string } } };
    const g16 = mountScreen('G16', { case: detail.view.case.case_id }).target;
    await tick();
    flushSync();
    button(g16, JA['g16.withdraw']!).click();
    await tick();
    flushSync();
    expect(g16.querySelector('[data-testid="g16-retention-jp-cn"]')?.textContent).toContain(
      JA['case.retention.jp_cn']!,
    );
  });

  it('消す窓は消えるもの・消えないもの・最後の控えを示し、控えを勧める時は先に控えを作る道を置く（第9章 2.3。決め143）', async () => {
    const notice = fixtureOf('retention_notice') as Record<string, unknown>;
    const calls = record({
      retention_notice: () => ({ ...notice, backup_recommended: true, last_backup_at: null }),
      wipe_device: () => null,
    });
    const { target, router } = mountScreen('G20');
    await tick();
    flushSync();
    button(target, JA['g20.wipe']!).click();
    await tick();
    flushSync();
    expect(byTestId(target, 'g20-wipe-removed').textContent).toBe(JA['dialog.wipe.removed']);
    expect(byTestId(target, 'g20-wipe-kept').textContent).toBe(JA['dialog.wipe.kept']);
    expect(byTestId(target, 'g20-wipe-last-backup').textContent?.trim()).toBe(
      JA['dialog.wipe.never_backed_up'],
    );
    byTestId<HTMLButtonElement>(target, 'dialog-backup').click();
    await tick();
    flushSync();
    expect(router.current).toBe('G05');
    expect(argsOf(calls, 'wipe_device')).toEqual([]);
  });

  it('消せなかった物があれば G-20 はその一覧を App に渡す（第9章 2.3 の4。決め148）', async () => {
    const failed: [string, string][] = [['/data/works/a.jsonl', 'Permission denied (os error 13)']];
    const calls = record({
      wipe_device: () => ({ announced_to: [], keys_wiped: true, removed: [], failed }),
    });
    const { target } = mountScreen('G20');
    await tick();
    flushSync();
    byTestId<HTMLButtonElement>(target, 'g20-wipe').click();
    await tick();
    flushSync();
    setValue(target.querySelector<HTMLInputElement>('#wipe-word')!, '消す');
    byTestId<HTMLButtonElement>(target, 'dialog-wipe').click();
    await tick();
    flushSync();
    expect(argsOf(calls, 'wipe_device')).toEqual([{ confirmWord: '消す' }]);
    expect(store.wipeFailed).toEqual(failed);
  });

  it('消せなかった物がある間、App はナビ・画面の代わりに一覧と「終了する」だけを描き、F1 でも移らない（第9章 2.3 の5。決め148・WF6）', async () => {
    const calls = record({
      get_startup_state: () => ({ ...STARTUP, state: 'normal', has_identity: true, consented_version: '1' }),
      crash_reports: () => [],
      notices: () => [],
      exit_app: () => null,
    });
    const root = document.createElement('div');
    document.body.append(root);
    mounted.push(mount(App, { target: root }) as Record<string, unknown>);
    await tick();
    await tick();
    flushSync();
    expect(document.querySelector('[data-testid^="nav-"]')).not.toBeNull();
    const screen = byTestId(document, 'app').getAttribute('data-screen');
    store.wipeFailed = [['/data/works/a.jsonl', 'Permission denied (os error 13)']];
    flushSync();
    expect(document.querySelector('[data-testid^="nav-"]')).toBeNull();
    expect(document.querySelectorAll('main h1').length).toBe(1);
    const box = byTestId(document, 'g20-wipe-failed');
    expect(box.textContent).toContain(JA['g20.wipe_failed']!);
    expect(box.textContent).toContain('/data/works/a.jsonl');
    expect(box.textContent).toContain('Permission denied (os error 13)');
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'F1' }));
    await tick();
    expect(byTestId(document, 'app').getAttribute('data-screen')).toBe(screen);
    expect(argsOf(calls, 'exit_app')).toEqual([]);
    byTestId<HTMLButtonElement>(document, 'g20-wipe-exit').click();
    await tick();
    expect(argsOf(calls, 'exit_app').length).toBe(1);
  });

  it('G-14 で記録のファイルを選ぶと記録の頁の URL が空の欄に入る（第6章 2.2.2。決め129）', async () => {
    const cap = fixtureOf('import_capture') as Record<string, unknown>;
    record({
      pick_files: () => ['/d/c.wacz'],
      import_capture: () => ({ ...cap, page_url: 'https://example.com/p/9' }),
    });
    const { target } = mountScreen('G14');
    await settle();
    button(target, JA['g14.wacz']!).click();
    await settle();
    expect(target.querySelector<HTMLInputElement>('#url')!.value).toBe('https://example.com/p/9');
  });

  it('G-14 は同じ URL を既に登録した件数を知らせる（第6章 2.1 の段1。決め127）', async () => {
    const hint = fixtureOf('normalize_url') as Record<string, unknown>;
    record({ normalize_url: () => ({ ...hint, same_domain: 3, same_url: 2 }) });
    const { target } = mountScreen('G14');
    await settle();
    const url = target.querySelector<HTMLInputElement>('#url')!;
    setValue(url, 'https://example.com/p/1');
    blur(url);
    await settle();
    const el = target.querySelector('[data-testid="g14-same-url"]');
    expect(el?.textContent).toContain(JA['g14.same_url']!.replace('{n}', '2'));
  });

  it('G-03 は中心の欄の名（handle・accounts[0]）で理由と例を出し、知らないホストに一言', async () => {
    const st = fixtureOf('identity_status') as Record<string, unknown>;
    record({
      identity_status: () => ({ ...st, accounts: ['https://x.com/aya/status/1', 'https://example.org/me/'] }),
      validate_identity_input: () => ({
        ok: false,
        handle: null,
        accounts: [],
        errors: [
          { field: 'handle', number: 'INP-010', example: null },
          { field: 'accounts[0]', number: 'INP-011', example: 'https://x.com/…' },
        ],
        unknown_hosts: [1],
      }),
    });
    const { target } = mountScreen('G03');
    await settle();
    blur(target.querySelector('#acc-0')!);
    await settle();
    expect(errText(target, 'handle')).toContain(JA['err.INP-010.what']!);
    expect(errText(target, 'acc-0')).toContain(JA['err.INP-011.what']!);
    expect(errText(target, 'acc-0')).toContain('https://x.com/…');
    expect(byTestId(target, 'g03-unknown-host-1').textContent).toContain(words['g03.account_unknown_host']!);
  });
});

// ui の決め106（(27B)。台帳 CAS-005・NET-007・008、第6章 5）：G-16 の証拠の無い印と「誰が・どこで」。
describe('case_evidence_and_whois', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  type Detail = {
    view: { case: { case_id: string; evidence: { sha256: string }[] } & Record<string, unknown> };
  };
  const detail = () => fixtureOf('case_detail') as Detail & Record<string, unknown>;

  it('G-16 の履歴の「確かめた」の行に、取得の結果・HTTP の状態・画像の有無を添える（第6章 6.2。決め145）', async () => {
    const d = detail() as Detail & { view: { status: { seq: number; row: Record<string, unknown> }[] } };
    const s0 = d.view.status[0]!;
    const checked = {
      ...s0,
      seq: 99,
      row: {
        ...s0.row,
        kind: 'checked',
        check: { outcome: 'gone', http_status: 404, has_images: false, warc_sha256: 'a'.repeat(64) },
      },
    };
    record({ case_detail: () => ({ ...d, view: { ...d.view, status: [...d.view.status, checked] } }) });
    const { target } = mountScreen('G16', { case: d.view.case.case_id });
    await settle();
    const text = byTestId(target, 'g16-check').textContent ?? '';
    expect(text).toContain(JA['fetch_outcome.gone']!);
    expect(text).toContain('HTTP 404');
    expect(text).toContain(JA['g16.check_no_images']!);
  });

  it('G-16 は証拠のファイルが無い行に印を付け、控えから戻す1行を出す', async () => {
    const d = detail();
    record({ case_detail: () => ({ ...d, missing_evidence: [d.view.case.evidence[0]!.sha256] }) });
    const { target } = mountScreen('G16', { case: d.view.case.case_id });
    await settle();
    expect(byTestId(target, 'g16-evidence-missing').textContent).toContain(JA['err.CAS-005.what']!);
    expect(target.textContent).toContain(words['g16.evidence_file_missing']!);
  });

  it('G-16 の誰が・どこでに窓口・登録事業者・取れなかった問い合わせと手で調べる一言', async () => {
    const d = detail();
    const whois = {
      host: 'loop.test',
      ip_rdap: [
        {
          ip: '127.0.0.1',
          rdap_url: 'http://rdap.test/ip',
          http_status: 200,
          country: 'JP',
          org: 'Loop Hosting',
          abuse_email: ['abuse@loop.test'],
          abuse_tel: [],
          asn: [],
        },
      ],
      domain_rdap: {
        rdap_url: 'http://rdap.test/domain',
        http_status: 200,
        registrar: 'Example Registrar',
        abuse_email: ['abuse@registrar.test'],
        abuse_tel: ['+81.300000000'],
        status: [],
      },
      failures: ['dns NET-007', 'rdap domain no-bootstrap'],
    };
    record({ case_detail: () => ({ ...d, view: { ...d.view, case: { ...d.view.case, whois } } }) });
    const { target } = mountScreen('G16', { case: d.view.case.case_id });
    await settle();
    const text = target.textContent ?? '';
    expect(text).toContain('abuse@loop.test');
    expect(text).toContain('Example Registrar');
    expect(text).toContain('abuse@registrar.test');
    expect(text).toContain(JA['err.NET-007.what']!);
    expect(text).toContain(words['g16.whois_no_bootstrap']!);
    expect(text).toContain(words['g16.whois_manual']!);
  });
});

// ui の決め107（(27C)。第9章 4.1 の段2・3、台帳 UPD-001〜003・STO-002）：G-21 は中心の新しい項目を文で出す（鍵の字を
// 出さない）。理由の3つの選びも文になる。
describe('update_and_record_notices', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const item = (id: string, kind: string, key: string, detail: Record<string, unknown>) => ({
    id,
    kind,
    key,
    date: null,
    number: null,
    detail,
    read: false,
  });
  it('更新の準備・待ち（3つの理由）・失敗・検証の失敗と、退けた記録', async () => {
    record({
      notices: () => [
        item('a', 'update', 'notice.update_preparing', { version: '9.9.9' }),
        item('b', 'update', 'notice.update_waiting_metered', {}),
        item('c', 'update', 'notice.update_waiting_space', {}),
        item('d', 'update', 'notice.update_waiting_unreachable', {}),
        item('e', 'update', 'notice.update_failed', {}),
        item('f', 'update', 'notice.update_unverified', {}),
        item('g', 'records', 'notice.records_set_aside', { n: 2, name: 'works.json' }),
      ],
    });
    const { target } = mountScreen('G21');
    await settle();
    const text = target.textContent ?? '';
    expect(text).not.toContain('notice.');
    expect(text).not.toContain('notice_kind.');
    expect(text).toContain('9.9.9');
    expect(text).toContain('works.json');
    const rows = [...target.querySelectorAll('button.notice')].map((b) => b.textContent ?? '');
    expect(new Set(rows.slice(1, 4)).size).toBe(3);
  });
});

// ui の決め108（(27D)。台帳 REF-012・BAK-002・INP-013・SIG-006）：誤りの詳しく、断る合言葉にも解読の時間、読めない許可範囲の
// 印、書き出しの失敗の理由。
describe('error_details_and_passphrase', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const errText = (root: ParentNode, id: string) => root.querySelector(`#${id}-err`)?.textContent ?? '';

  it('G-10 は参照情報の文言のファイルが無い時に誤りの表示と無いファイルの道', async () => {
    const opts = fixtureOf('get_scope_options') as T.app_client.commands.exporting.ScopeOptions;
    record({
      get_scope_options: () => ({ ...opts, current_countries: ['JP'] }),
      preview_enclosure: () => {
        throw new AppError('REF-012', [{ Text: 'texts/country/JP.ja.md' }]);
      },
    });
    const { target } = mountScreen('G10', { session: SESSION.id });
    await settle();
    const ev = byTestId(target, 'error-view');
    expect(ev.getAttribute('data-number')).toBe('REF-012');
    expect(ev.textContent).toContain('texts/country/JP.ja.md');
  });

  it('G-05 は断る合言葉にも解読の時間の目安を出す', async () => {
    record({
      check_passphrase: () => ({ accepted: false, reasons: ['too_short'], score: 0, crack_time_secs: 3 }),
    });
    const { target } = mountScreen('G05');
    await settle();
    setValue(target.querySelector<HTMLInputElement>('#bk-pp')!, 'abc');
    await settle();
    expect(byTestId(target, 'g05-crack-time').textContent).toContain('3');
  });

  it('G-20 の回復の鍵の作り直しは弱い合言葉に理由と解読の時間を出し、作り直すを押せない', async () => {
    record({
      check_passphrase: () => ({ accepted: false, reasons: ['common'], score: 0, crack_time_secs: 1 }),
    });
    const { target } = mountScreen('G20');
    await settle();
    button(target, words['g20.recreate_recovery']!).click();
    flushSync();
    const pp = target.querySelector<HTMLInputElement>('#rk-pp')!;
    setValue(pp, 'password123');
    pp.dispatchEvent(new FocusEvent('blur'));
    await settle();
    expect(errText(target, 'rk-pp')).toContain(words['g05.weak_common']!);
    expect(byTestId(target, 'g20-crack-time')).toBeTruthy();
    // 「作り直す」は「回復の鍵を作り直す」にも含まれるので、字の一致で選ぶ（8.7）
    const confirm = [...target.querySelectorAll('button')].find(
      (b) => b.textContent?.trim() === words['g20.recreate_recovery_confirm'],
    );
    expect(confirm?.disabled).toBe(true);
  });

  it('G-12 は読めない許可範囲に印を付ける', async () => {
    const detail = fixtureOf('work_detail') as Record<string, unknown>;
    record({ work_detail: () => ({ ...detail, scope_unreadable: true }) });
    const { target } = mountScreen('G12', { work: 'fixed-1' });
    await settle();
    expect(target.textContent).toContain(words['g12.scope_unreadable']!);
  });

  it('G-11 は書き出しの失敗の理由（読み戻しのどの確かめか）を誤りの表示に添える', async () => {
    const pre = fixtureOf('precheck') as Record<string, unknown>;
    const res = fixtureOf('export_result') as Record<string, unknown>;
    record({
      open_session: () => ({ ...SESSION, dest: '/rec' }),
      platform_residual: () => null,
      precheck: () => ({ ...pre, issues: [], can_start: true, refuse: null }),
      export_result: () => ({
        ...res,
        running: false,
        failures: [
          {
            session: SESSION.id,
            photo: 0,
            preset: 'X',
            stage: 'Readback',
            number: 'SIG-006',
            detail: 'watermark',
          },
        ],
      }),
    });
    const { target } = mountScreen('G11', { session: SESSION.id });
    await settle();
    byTestId<HTMLButtonElement>(target, 'g11-start').click();
    await new Promise((r) => setTimeout(r, 1200));
    flushSync();
    const ev = byTestId(target, 'error-view');
    expect(ev.getAttribute('data-number')).toBe('SIG-006');
    expect(ev.textContent).toContain('watermark');
    store.busy = null;
  });
});

// ui の決め109（(28)。第8章 3.4 の確かめの表の5・届いた包みの印、第1章 4.2 の DHT の行）。
describe('reference_dates', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const checked = '2026-12-01T03:00:00Z';
  it('G-21 の参照情報の古さの行に最終の確かめの日付', async () => {
    record({
      notices: () => [
        {
          id: 'ref-expired',
          kind: 'reference',
          key: 'notice.reference_expired',
          date: null,
          number: 'REF-006',
          detail: { date: checked },
          read: false,
        },
      ],
    });
    const { target } = mountScreen('G21');
    await settle();
    expect(target.textContent ?? '').toContain(formatDate(store.lang, checked, { dateOnly: true }));
  });
  it('G-23 の参照情報の版に確かめの日付が古い印（無ければ出さない）', async () => {
    record({ about: () => ({ ...(fixtureOf('about') as object), reference_stale_check: checked }) });
    let { target } = mountScreen('G23');
    await settle();
    const mark = target.querySelector('[data-testid="g23-stale-check"]');
    expect(mark?.textContent ?? '').toContain(formatDate(store.lang, checked, { dateOnly: true }));
    record({ about: () => ({ ...(fixtureOf('about') as object), reference_stale_check: null }) });
    ({ target } = mountScreen('G23'));
    await settle();
    expect(target.querySelector('[data-testid="g23-stale-check"]')).toBeNull();
  });
  it('G-17 の上端（期限から30日を過ぎた時）にも最終の確かめの日付', async () => {
    record({
      guidance_options: () => ({
        ...(fixtureOf('guidance_options') as object),
        reference_overdue: true,
        reference_last_check: checked,
      }),
    });
    const { target } = mountScreen('G17', { case: 'fixed-1' });
    await settle();
    const warn = [...target.querySelectorAll('p.warn')].map((p) => p.textContent ?? '').join(' ');
    expect(warn).toContain(formatDate(store.lang, checked, { dateOnly: true }));
  });
  it('帯の日付も整える（RFC 3339 の字のまま出さない）', () => {
    const target = document.createElement('div');
    document.body.appendChild(target);
    const c = mount(Banner, {
      target,
      props: {
        items: [{ id: 1, key: 'notice.reference_expired', number: 'REF-006', args: { date: checked } }],
        onclose: () => {},
      },
    });
    flushSync();
    const text = target.textContent ?? '';
    expect(text).toContain(formatDate(store.lang, checked, { dateOnly: true }));
    expect(text).not.toContain(checked);
    unmount(c);
    target.remove();
  });
  it('合い言葉でつながらない時は QR とファイルの道も示す（SYN-005）', () => {
    const next = (ja as Record<string, string>)['err.SYN-005.next'];
    expect(next).toContain('QR');
    expect(next).toContain('ファイル');
  });
});

// ui の決め110・111（(29)。第2章 7.5・8 の1行目、第3章 2、第10章 G-08 の R-3-1-1）。
describe('fingerprint_and_keystore', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const words = ja as Record<string, string>;
  const firstRun = (canFile: boolean) =>
    record({
      keystore_status: () => 'os',
      identity_draft_load: () => null,
      validate_identity_input: () => ({
        ok: true,
        handle: 'あや',
        accounts: ['https://x.com/aya'],
        errors: [],
        unknown_hosts: [],
      }),
      create_identity: () => Promise.reject(new AppError('AUT-001')),
      keystore_can_use_file: () => canFile,
      use_passphrase_keystore: () => 'file_unset',
    });
  it('G-03：鍵保管に書けない Linux の初回は、合言葉で守る保管を選ぶと合言葉の欄が出る', async () => {
    store.startup = { ...STARTUP, state: 'before_first_run', has_identity: false, successor_instance: false };
    const calls = firstRun(true);
    const { target } = mountScreen('G03');
    await settle();
    byTestId<HTMLButtonElement>(target, 'g03-create').click();
    await settle();
    const use = byTestId<HTMLButtonElement>(target, 'g03-use-file-keystore');
    expect(use.textContent).toContain(words['g03.use_file_keystore']);
    expect(target.textContent).toContain(words['g03.use_file_keystore_help']);
    use.click();
    await settle();
    expect(argsOf(calls, 'use_passphrase_keystore')).toHaveLength(1);
    expect(target.textContent).toContain(words['g03.passphrase.label']);
    expect(target.querySelector('[data-testid="g03-use-file-keystore"]')).toBeNull();
  });
  it('G-03：同意しなかった初回は、署名の情報を作って同意なしの状態に移っても G-04 へ進む（app-client の決め165）', async () => {
    store.startup = { ...STARTUP, state: 'before_first_run', has_identity: false, successor_instance: false };
    record({
      keystore_status: () => 'os',
      identity_draft_load: () => null,
      validate_identity_input: () => ({
        ok: true,
        handle: 'あや',
        accounts: ['https://x.com/aya'],
        errors: [],
        unknown_hosts: [],
      }),
      create_identity: () => fixtureOf('create_identity'),
      get_startup_state: () => ({ ...STARTUP, state: 'no_consent', has_identity: true }),
    });
    // 作った後の状態（中心が同意なしへ移す。commands/identity.rs）で画面の門を見る
    const { target, router } = mountScreen('G03', {}, 'no_consent');
    await settle();
    byTestId<HTMLButtonElement>(target, 'g03-create').click();
    await settle();
    expect(router.current).toBe('G04');
  });
  it('G-03：替えられない時（Windows・macOS、署名の情報がある等）はボタンを出さない', async () => {
    store.startup = { ...STARTUP, state: 'before_first_run', has_identity: false, successor_instance: false };
    firstRun(false);
    const { target } = mountScreen('G03');
    await settle();
    byTestId<HTMLButtonElement>(target, 'g03-create').click();
    await settle();
    expect(target.querySelector('[data-testid="g03-use-file-keystore"]')).toBeNull();
  });
  it('G-08：指紋だけの写真（RAW・HEIC と CMYK の TIFF）は読めない数に入り、それぞれの案内が出る', async () => {
    const base = (fixtureOf('probe_photos') as Record<string, unknown>[])[0]!;
    record({
      probe_photos: () => [
        { ...base, path: '/p/a.cr2', ok: false, error: 'IMG-006', unusable: 'format' },
        { ...base, path: '/p/b.tif', ok: false, error: 'IMG-006', unusable: 'cmyk' },
      ],
    });
    const { target } = mountScreen('G08', { paths: ['/p/a.cr2', '/p/b.tif'] });
    await settle();
    const notes = [...target.querySelectorAll('p.note')].map((p) => p.textContent ?? '');
    expect(notes).toContain(words['g08.unreadable_note']);
    expect(notes).toContain(words['g08.cmyk_note']);
  });
  it('G-08：壊れた写真だけの時は HEIC・RAW の案内を出さない', async () => {
    const base = (fixtureOf('probe_photos') as Record<string, unknown>[])[0]!;
    record({
      probe_photos: () => [{ ...base, path: '/p/c.jpg', ok: false, error: 'IMG-005', unusable: null }],
    });
    const { target } = mountScreen('G08', { paths: ['/p/c.jpg'] });
    await settle();
    const notes = [...target.querySelectorAll('p.note')].map((p) => p.textContent ?? '');
    expect(notes).not.toContain(words['g08.unreadable_note']);
  });
});

// ui の決め112（(30)。第1章 10.7）：時刻証明の時刻に「確認済み」、保留の間の記録の推定の時刻に「推定」、時計が変わった後の
// 記録に「時計が変わった」の印。端末の時計だけの時刻は印なし。
describe('time_marks', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  const marks = (root: ParentNode, kind: string) =>
    root.querySelectorAll(`[data-testid="time-mark-${kind}"]`).length;
  const gen = '2026-12-01T03:00:00Z';
  const est = '2026-12-01T04:05:00Z';
  it('G-12：時刻証明の時刻に確認済み、保留の作った日時は推定、時計が変わった作品に印', async () => {
    const detail = fixtureOf('work_detail') as T.core_sign.model.WorkView_Serialize;
    const ts = { tsa_id: 'a', gen_time: gen, response_b64: '', root_sha256: null };
    record({
      work_detail: () => ({
        ...detail,
        data: { ...detail.data, tsa: { state: 'attached', responses: [ts] } },
        created_estimated: est,
        clock_jumped: true,
      }),
    });
    let { target } = mountScreen('G12', { work: detail.data.id.display });
    await settle();
    expect(marks(target, 'verified')).toBe(1);
    expect(marks(target, 'estimated')).toBe(0);
    expect(marks(target, 'jumped')).toBe(1);
    record({
      work_detail: () => ({
        ...detail,
        data: { ...detail.data, tsa: { state: 'pending', responses: [] } },
        created_estimated: est,
        clock_jumped: false,
      }),
    });
    ({ target } = mountScreen('G12', { work: detail.data.id.display }));
    await settle();
    expect(marks(target, 'verified')).toBe(0);
    expect(marks(target, 'estimated')).toBe(1);
    expect(marks(target, 'jumped')).toBe(0);
    expect(target.textContent).toContain(formatDate(store.lang, est, { withOffset: true }));
  });
  it('G-13：署名の時刻（時刻証明）に確認済み、無ければ印なし', async () => {
    const insp = fixtureOf('inspect_image') as T.core_sign.inspector.Inspection;
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({ ...insp, signer: { ...insp.signer!, time: gen } }),
      match_image: () => null,
    });
    let { target } = mountScreen('G13');
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await settle();
    expect(marks(target, 'verified')).toBe(1);
    record({
      pick_files: () => ['/a.jpg'],
      inspect_image: () => ({ ...insp, signer: { ...insp.signer!, time: null } }),
      match_image: () => null,
    });
    ({ target } = mountScreen('G13'));
    byTestId<HTMLButtonElement>(target, 'g13-choose-image').click();
    await settle();
    expect(marks(target, 'verified')).toBe(0);
  });
  it('G-16：時刻証明の行は時刻証明の時刻と確認済み、保留の間の登録の行は推定、時計が変わった行に印', async () => {
    type Entry = {
      row: Record<string, unknown> & { timestamps: Record<string, unknown>[] };
      clock: Record<string, unknown>;
    };
    const detail = fixtureOf('case_detail') as {
      view: Record<string, unknown> & { case: Record<string, unknown>; status: Entry[] };
    };
    const id = detail.view.case.case_id as string;
    const [reg, tsd] = detail.view.status as [Entry, Entry];
    record({
      case_detail: () => ({
        ...detail,
        view: {
          ...detail.view,
          timestamp_pending: false,
          status: [
            { ...reg, clock: { ...reg.clock, jumped: true }, estimated_at: est },
            { ...tsd, row: { ...tsd.row, timestamps: [{ ...tsd.row.timestamps[0], gen_time: gen }] } },
          ],
        },
      }),
    });
    let { target } = mountScreen('G16', { case: id });
    await settle();
    expect(marks(target, 'verified')).toBe(1);
    expect(marks(target, 'estimated')).toBe(0);
    expect(marks(target, 'jumped')).toBe(1);
    expect(target.textContent).toContain(formatDate(store.lang, gen, { withOffset: true }));
    record({
      case_detail: () => ({
        ...detail,
        view: { ...detail.view, timestamp_pending: true, status: [{ ...reg, estimated_at: est }] },
      }),
    });
    ({ target } = mountScreen('G16', { case: id }));
    await settle();
    expect(marks(target, 'estimated')).toBe(1);
    expect(marks(target, 'verified')).toBe(0);
    expect(target.textContent).toContain(formatDate(store.lang, est, { withOffset: true }));
  });
  it('G-24：作品の時刻証明と画像の署名の時刻に確認済み', async () => {
    const c = fixtureOf('clues') as Record<string, unknown>;
    record({ clues: () => ({ ...c, work_timestamp: gen, image_signature_time: gen }) });
    let { target } = mountScreen('G24', { path: '/a.jpg' });
    await settle();
    expect(marks(target, 'verified')).toBe(2);
    record({ clues: () => ({ ...c, work_timestamp: null, image_signature_time: null }) });
    ({ target } = mountScreen('G24', { path: '/a.jpg' }));
    await settle();
    expect(marks(target, 'verified')).toBe(0);
  });
});

// ui の決め113（(33a)。第8章 6.1）：空きの知らせは、古い事件の証拠を控えを作ってから取り下げで消す案内を添え、事件の
// 一覧へ導く（請求の期間は取り下げの窓が示す）。
describe('free_space_guidance', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  it('空きの知らせの行に取り下げの案内があり、押すと G-15 へ移る', async () => {
    record({
      notices: () => [
        {
          id: 'free-space',
          kind: 'space',
          key: 'notice.free_space',
          date: null,
          number: 'STO-031',
          detail: { free: 500 },
          read: false,
        },
      ],
      mark_read: () => null,
    });
    const { target, router } = mountScreen('G21');
    await settle();
    const row = [...target.querySelectorAll<HTMLButtonElement>('button.notice')].find((b) =>
      b.textContent?.includes('1GB'),
    );
    expect(row).toBeDefined();
    expect(row!.textContent).toContain('取り下げ');
    row!.click();
    await settle();
    expect(router.current).toBe('G15');
  });
});

// ui の決め114（(33b-2)。第4章 11.5）：前回が正しく閉じられなかった時、G-07 の上端に作業と並べて、確定していない
// テンプレートの下書きを「続きから開く」。押すと G-25 をそのテンプレートで開く（中心の `open_edit` が下書きを開く）。
describe('crash_recovery_drafts', () => {
  const settle = async () => {
    await new Promise((r) => setTimeout(r, 30));
    flushSync();
  };
  it('異常終了の後の G-07 に下書きのボタンが出て、押すと G-25 へテンプレートで移る', async () => {
    const drafts = fixtureOf('template_drafts') as { id: string; name: string }[];
    const first = drafts[0]!;
    record({
      home_summary: () => ({ ...(fixtureOf('home_summary') as object), last_exit_was_clean: false }),
      recover_after_crash: () => [],
      template_drafts: () => drafts,
      notices: () => [],
    });
    const { target, router } = mountScreen('G07');
    await settle();
    const button = [...target.querySelectorAll<HTMLButtonElement>('.card button')].find((b) =>
      b.textContent?.includes(first.name),
    );
    expect(button).toBeDefined();
    expect(button!.textContent).toContain('下書き');
    button!.click();
    await settle();
    expect(router.current).toBe('G25');
    expect(router.params).toMatchObject({ target: { kind: 'template', id: first.id } });
  });
});

// ui の決め116（(35a)・(35b)。第4章 11.3「保存に失敗したら…理由を示す」、第10章 5 の時刻の示し方）
describe('save_failure_shows_the_reason', () => {
  it('G-25・G-09 の保存の失敗に番号と理由を添え、G-09 の保存の時刻は整えて出す', async () => {
    record({});
    store.saveState = {
      session: SESSION.id,
      saved_at: '2026-12-12T01:02:03Z',
      ok: false,
      error: 'STO-006',
    };
    const { target: g25 } = mountScreen('G25', { target: { kind: 'session', id: SESSION.id, photo: 0 } });
    await tick();
    flushSync();
    const failed25 = g25.querySelector('[data-testid="save-failed"]');
    expect(failed25?.textContent).toContain('STO-006');
    expect(failed25?.textContent).toContain('空きが足りないか');
    const { target: g09 } = mountScreen('G09', { session: SESSION.id });
    await tick();
    flushSync();
    expect(g09.querySelector('[data-testid="save-failed"]')?.textContent).toContain('STO-006');
    store.saveState = { session: SESSION.id, saved_at: '2026-12-12T01:02:03Z', ok: true, error: null };
    flushSync();
    expect(g09.textContent).not.toContain('2026-12-12T01:02:03Z');
    store.saveState = null;
  });
});

// 決め118（第4章 9.4）：窓が別の画面へ移った時・画面の ICC が変わった時は、見えているプレビューを求め直す。画像編集の
// 画面が見えている間、2秒ごとに中心の display_changed を呼び、真の時だけ preview をもう1度呼ぶ。画面を外せば呼ばない。
describe('display_icc_refresh', () => {
  it('G-25 は2秒ごとに display_changed を呼び、真の時だけプレビューを求め直す', async () => {
    vi.useFakeTimers();
    try {
      const answers = [true, false];
      const calls = record({ display_changed: () => answers.shift() ?? false });
      const count = (cmd: string) => calls.filter((c) => c.cmd === cmd).length;
      const id = DOC.template.id as string;
      const { component } = mountScreen('G25', { target: { kind: 'template', id } });
      await vi.advanceTimersByTimeAsync(100);
      flushSync();
      const before = count('preview');
      expect(before).toBeGreaterThan(0);
      expect(count('display_changed')).toBe(0);
      await vi.advanceTimersByTimeAsync(2000);
      flushSync();
      expect(count('display_changed')).toBe(1);
      expect(count('preview')).toBe(before + 1);
      await vi.advanceTimersByTimeAsync(2000);
      flushSync();
      expect(count('display_changed')).toBe(2);
      expect(count('preview')).toBe(before + 1);
      unmount(component);
      mounted.splice(mounted.indexOf(component), 1);
      await vi.advanceTimersByTimeAsync(4000);
      expect(count('display_changed')).toBe(2);
    } finally {
      vi.useRealTimers();
    }
  });
});
