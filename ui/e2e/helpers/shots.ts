// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// Flathub の screenshot の写しの流し（手順書 02 の「Flathub の screenshot」。P-9 の段1設計 決め52）。環境変数
// `E2E_SHOTS_DIR`（写しの置き場）が在る時だけ効き、無ければ e2e の値と道は全部ふだんのまま。写しの流しは
// tools/flathub_shots.sh が、画面の無い GNOME Shell（Wayland）の上で流れ 01〜04 を英語で流す。
import { spawnSync } from 'node:child_process';
import { copyFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';

import { browser } from '@wdio/globals';

import { CAP_MS, QUIET_MS, settlePage } from './settle.ts';
import { SHOTS, SHOTS_DIR } from './shotsflag.ts';

export { SHOTS, SHOTS_DIR };

const FIXTURES = join(import.meta.dirname, '..', 'fixtures');

/** 写しの流しの写真の置き場（The Met の CC0 の写真 `met-*.jpg` と転載の頁の画像 `repost-screen.png`）。 */
function shotsPhotos(): string {
  const dir = process.env.E2E_SHOTS_PHOTOS ?? '';
  if (dir === '') throw new Error('E2E_SHOTS_PHOTOS is not set for the screenshot run');
  return dir;
}

/**
 * 見本の写真の i 番目（1から）を dir に写して道を返す。写しの流しは The Met の CC0 の写真（名の順の i 番目。Flathub の
 * 手引きの「実際の中身」）、ふだんは fixtures の単色の `photo<i>.png`（中身の違う物。ui の段1設計 決め235）。
 */
export function samplePhoto(i: number, dir: string): string {
  if (SHOTS) {
    const all = readdirSync(shotsPhotos())
      .filter((n) => /^met-\d+\.jpg$/.test(n))
      .sort();
    const name = all[i - 1];
    if (name === undefined) throw new Error(`no sample photo ${i} in ${shotsPhotos()}`);
    const dest = join(dir, `p${i}.jpg`);
    copyFileSync(join(shotsPhotos(), name), dest);
    return dest;
  }
  const dest = join(dir, `p${i}.png`);
  copyFileSync(join(FIXTURES, `photo${i}.png`), dest);
  return dest;
}

/** 転載の頁の画面の画像の見本を dest に写す（写しの流しは例の域名の頁の画像、ふだんは fixtures の photo2.png）。 */
export function sampleScreen(dest: string): string {
  copyFileSync(SHOTS ? join(shotsPhotos(), 'repost-screen.png') : join(FIXTURES, 'photo2.png'), dest);
  return dest;
}

/**
 * 焦点の窓（殻の窓）を GNOME Shell の写しの口で `<置き場>/<name>.png` に写す（題の帯・影・丸い角ごと）。写しの流しで
 * なければ何もしない。写す前に知らせの帯（Banner.svelte。e2e が流れの間で殻を止めるので「前回は正しく閉じなかった」が
 * 出る）を閉じ、頁と main の送りの位置を上端に戻し、画面が落ち着くのを待つ（ui の段1設計 決め213 と同じ待ち）。
 */
export async function shot(name: string): Promise<void> {
  if (!SHOTS) return;
  for (let i = 0; i < 10; i++) {
    const left = await browser.execute(() => {
      const close = document.querySelectorAll<HTMLButtonElement>('.banner button.close');
      close.forEach((b) => b.click());
      return close.length;
    });
    if (left === 0) break;
    await browser.execute(settlePage, QUIET_MS, CAP_MS);
  }
  // 送りの位置は頁と main だけを上端に戻す（欄の中の送りは流れが写す所に合わせて置く。流れ3 の 2.png）
  await browser.execute(() => {
    for (const e of [document.scrollingElement, document.getElementById('main')]) if (e) e.scrollTop = 0;
  });
  await browser.execute(settlePage, QUIET_MS, CAP_MS);
  // 写した時の窓の中の大きさと、頁・main の送りの高さ（client と scroll）、main の子の高さを記録に出す（手引きの大きさで
  // 撮れたか、画面が窓に収まったかを記録で読む。ui の段1設計 決め256）
  const facts = await browser.execute(() => {
    const page = document.scrollingElement ?? document.documentElement;
    const main = document.getElementById('main');
    const tall = (e: Element) => Math.round(e.getBoundingClientRect().height);
    // 写真の画布（G-09・G-25）があれば、画布の大きさ、描いた写真と切り出しの矩形（画布の左上から）、「表示を動かす」の
    // 押せる向き（第4章 9.2 の「写真の端より先へは動かさず」を写しの上で読む）
    const canvas = document.querySelector<HTMLElement>('.canvas');
    const rect = (sel: string) => {
      const e = canvas?.querySelector(sel);
      if (!canvas || !e) return 'none';
      const c = canvas.getBoundingClientRect();
      const r = e.getBoundingClientRect();
      return `${Math.round(r.x - c.x)},${Math.round(r.y - c.y)} ${Math.round(r.width)}x${Math.round(r.height)}`;
    };
    return {
      inner: `${window.innerWidth}x${window.innerHeight}`,
      page: `${page.clientHeight}/${page.scrollHeight}`,
      main: main ? `${main.clientHeight}/${main.scrollHeight}` : 'none',
      children: main
        ? Array.from(main.children).map((c) => `${c.tagName.toLowerCase()}.${c.className} ${tall(c)}`)
        : [],
      canvas: canvas
        ? {
            size: `${canvas.clientWidth}x${canvas.clientHeight}`,
            photo: rect('img.photo'),
            region: rect('img.region'),
            movable: ['left', 'up', 'down', 'right'].filter(
              (d) => !document.querySelector<HTMLButtonElement>(`[data-testid="canvas-view-${d}"]`)?.disabled,
            ),
          }
        : 'none',
    };
  });
  console.log(`SHOT ${name} ${JSON.stringify(facts)}`);
  const tool = join(import.meta.dirname, '..', '..', '..', 'tools', 'gnome_shot.py');
  const out = join(SHOTS_DIR, `${name}.png`);
  const r = spawnSync('python3', ['-I', tool, '--bus', process.env.E2E_SHOTS_BUS ?? '', out], {
    encoding: 'utf8',
    timeout: 60_000,
  });
  if (r.status !== 0) throw new Error(`screenshot ${name} failed: ${r.stdout}${r.stderr}`);
}
