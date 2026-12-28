// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 流れ3（第10章 2.4）：書き出し G-08 → G-09 → G-11、G-13 で書き出した物を確かめる。T-L4-03。
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

import { $, $$, browser, expect } from '@wdio/globals';

import {
  boot,
  dataDir,
  dropFiles,
  handFiles,
  measureAll,
  savedAt,
  saveStateChanges,
  tid,
  waitScreen,
} from '../helpers/app.ts';
import { SHOTS, samplePhoto, shot } from '../helpers/shots.ts';
import { assertTargets, measureCovered } from '../helpers/targets.ts';
import { PASSPHRASE } from '../helpers/user.ts';

function listOutputs(dir: string): string[] {
  const out: string[] = [];
  const walk = (d: string) => {
    for (const e of readdirSync(d, { withFileTypes: true })) {
      const p = join(d, e.name);
      if (e.isDirectory()) walk(p);
      else if (/\.(jpe?g|png|webp)$/i.test(e.name)) out.push(p);
    }
  };
  walk(dir);
  return out;
}

describe('流れ3 書き出し', () => {
  const home = process.env.C2PA4COSPLAYER_E2E_HOME!;
  const shoot = join(home, 'shoot');
  const photos = join(shoot, 'photos');
  const inputs: string[] = [];

  before(() => {
    mkdirSync(photos, { recursive: true });
    // 中身の違う10枚（同じ中身は1枚に寄せられる。T-L4-03。ui の段1設計 決め235）。Flathub の screenshot の写しの流しは
    // The Met の CC0 の写真（helpers/shots.ts。P-9 の段1設計 決め52）
    for (let i = 1; i <= 10; i++) inputs.push(samplePhoto(i, photos));
  });

  it('10枚の写真を SNS 用に書き出し、識別番号が出る', async function (this: Mocha.Context) {
    // 自動配置と書き出しは枚数に比例する。3枚の時の待ち（120秒・240秒）と試験の上限（300秒）を10枚に合わせる
    this.timeout(1_400_000);
    await boot(PASSPHRASE);
    await waitScreen('G07');
    await tid('g07-export').click();
    await waitScreen('G08');
    await handFiles(inputs);
    await tid('g08-purpose-sns').click();
    await tid('g08-next').waitForEnabled({ timeout: 60_000 });
    // 書き出し先は選ばない：既定（写真のフォルダーの隣。第10章 10）
    expect(await tid('g08-dest').getText()).toContain(shoot);
    await tid('g08-next').click();
    await waitScreen('G09', 60_000);
    // 1枚だけ選んだ時に右に出る写真の道具の的も測る（ui の段1設計 決め183。選びは次へに響かない）
    await tid('g09-cell-0').click();
    await tid('g09-photo-tools').waitForExist({ timeout: 60_000 });
    await measureAll('G09');
    // 拡大の画布の「表示を動かす」の列と写真の道具が、画布に覆われていない（T-L4-09。決め189）
    await measureCovered('G09', 'canvas-view');
    await measureCovered('G09', 'g09-photo-tools');
    // 作業を直す G-25（G-09 の「署名を直す」。選んだ1枚の範囲）：文字を足して上端の保存の状態が作業の自動の保存で
    // 変わり、戻って書き出しを続ける（T-L4-02 の「作業を直す」「保存済み」。ui の段1設計 決め238）
    await tid('g09-fix-signature').waitForClickable({ timeout: 60_000 });
    // 写しの流しは自動配置が済んでから G-25 を開く（2.png の署名の位置が自動配置の進みで変わらないように）
    if (SHOTS) await tid('g09-next').waitForClickable({ timeout: 400_000 });
    await tid('g09-fix-signature').click();
    await waitScreen('G25');
    await tid('g25-add-text').waitForClickable({ timeout: 30_000 });
    const savedBefore = await savedAt();
    await browser.pause(1100);
    await tid('g25-add-text').click();
    expect((await saveStateChanges(savedBefore)).sameDocument).toBe(true);
    // Flathub の screenshot の 2.png（G-25。写しの流しの時だけ。helpers/shots.ts）。足した層（まとまりの一番上）を選び、
    // 右の欄に文字の設定を出してから写す（説明の「文字と画像の層で可視署名を作る」。P-9 の段1設計 決め52）
    if (SHOTS) {
      await $$('.layers li button.lname')[0]!.click();
      // 層の設定（文字の欄。Inspector.svelte）が出るまで待つ
      await $('#content').waitForExist({ timeout: 30_000 });
      // 全体の表示では可視署名（短い辺の 3%）が数画素なので、画布を等倍（Ctrl+1。第4章 9.2）にして、まとまりの矩形が
      // 画布の真ん中の半分に入るまで「表示を動かす」で送り、読める大きさで写す（まとまりの置き場は自動配置が写真ごとに決める）
      await browser.execute(() => document.querySelector<HTMLElement>('.canvas')?.focus());
      await browser.keys(['Control', '1']);
      for (let i = 0; i < 16; i++) {
        // 横と縦の寄せたい向き（真ん中の半分に入っていれば無し）。端まで来て押せない向きは飛ばす
        const want = await browser.execute(() => {
          const c = document.querySelector('.canvas')?.getBoundingClientRect();
          const b = document.querySelector('.canvas .block')?.getBoundingClientRect();
          if (!c || !b) return [];
          const x = b.x + b.width / 2;
          const y = b.y + b.height / 2;
          const out: string[] = [];
          if (x < c.x + c.width / 4) out.push('left');
          else if (x > c.right - c.width / 4) out.push('right');
          if (y < c.y + c.height / 4) out.push('up');
          else if (y > c.bottom - c.height / 4) out.push('down');
          return out;
        });
        let moved = false;
        for (const dir of want) {
          if (!(await tid(`canvas-view-${dir}`).isEnabled())) continue;
          await tid(`canvas-view-${dir}`).click();
          moved = true;
          break;
        }
        if (!moved) break;
      }
      await browser.pause(1500);
      // 右の欄は文字の設定が、左の欄は「まとまりと層」の見出しが上に来るまで送る（頁の中の scrollIntoView で。wdio の
      // scrollIntoView は先に WebDriver の回す操作を試し、上に揃わない事があった）
      await browser.execute(() => {
        document.getElementById('content')?.scrollIntoView({ block: 'start' });
        document.querySelector('.layers')?.scrollIntoView({ block: 'start' });
      });
    }
    await shot('2');
    await tid('g25-back').click();
    await waitScreen('G09');
    await tid('g09-next').waitForClickable({ timeout: 400_000 });
    // 1.png（G-09 の一括適用の格子。自動配置が済んだ所）
    await shot('1');
    await tid('g09-next').click();
    await waitScreen('G11');
    await tid('g11-start').waitForEnabled({ timeout: 60_000 });
    await tid('g11-start').click();
    // 進みの表示（部品の一覧。第10章 2.6）の的を、描かれている間に測る（短い時は終わりの画面を測る。ui の段1設計 決め179）
    await measureAll('G11');
    await tid('g11-output').waitForExist({ timeout: 800_000 });
    const ids = await tid('g11-ids').$$('li');
    expect(ids.length).toBe(10);
    // 識別番号は13文字を 5-5-3 に区切った表示（第3章 7.1）
    for (const li of ids) expect(await li.getText()).toMatch(/^[0-9A-Z]{5}-[0-9A-Z]{5}-[0-9A-Z]{3}/);
    const outDir = await tid('g11-output-dir').getText();
    expect(outDir.startsWith(shoot)).toBe(true);
    expect(listOutputs(outDir).length).toBe(10);
    expect(existsSync(join(dataDir(), 'works', 'index.json'))).toBe(true);
    // 外の網は切ってある（wdio.conf.ts の代理）ので、時刻証明は全部保留になり、待ちの件数が出る（T-L4-03。TSA-001。決め236）
    expect(await tid('g11-pending').getAttribute('data-value')).toBe('10');
    await tid('nav-G07').click();
    await waitScreen('G07');
    await browser.waitUntil(async () => (await tid('g07-pending').getAttribute('data-value')) === '10', {
      timeout: 30_000,
      timeoutMsg: 'the home screen does not show 10 pending timestamps',
    });
  });

  // T-L4-05（改ざんの検出。第1章 14.2 の4）：出力の画素を変えた写しを G-13 へ → 改ざんと示す
  it('G-13 で画素を変えた写しは改ざんと分かる', async () => {
    const file = listOutputs(shoot).filter((p) => !p.startsWith(photos))[0]!;
    const copy = join(home, 'tampered.jpg');
    const bytes = readFileSync(file);
    // JPEG の走査の途中（後ろ寄り）の1バイトを変える（見出しや C2PA の箱ではなく画素の側）
    const i = Math.floor(bytes.length * 0.9);
    bytes[i] = bytes[i]! ^ 0x55;
    writeFileSync(copy, bytes);
    await tid('nav-G13').click();
    await waitScreen('G13');
    await handFiles([copy]);
    await tid('g13-existing').waitForExist({ timeout: 60_000 });
    expect(await tid('g13-existing').getAttribute('data-value')).toBe('Tampered');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  it('G-13 で書き出した写真が自分の署名と分かる', async () => {
    // 書き出した物だけ（写真の元のフォルダーは除く）。窓に落として渡す（改ざんの方は2つ目の起動で渡す。ui の決め156）
    const file = listOutputs(shoot).filter((p) => !p.startsWith(photos))[0]!;
    await tid('nav-G13').click();
    await waitScreen('G13');
    await dropFiles([file]);
    await tid('g13-existing').waitForExist({ timeout: 60_000 });
    expect(await tid('g13-existing').getAttribute('data-value')).toBe('OwnRoot');
    // 3.png（G-13 の結果：自分の署名と分かった所）
    await shot('3');
    // 証明書の連なりから求めた告知コードが、利用者の告知コード（G-20 → G-19 → G-04 の掲示し直し）と同じ
    // （T-L4-03 の判定「告知コードと有効」。ui の段1設計 決め235・236）
    const expected = await tid('g13-expected-code').getText();
    expect(expected).toMatch(/^NRSD-[0-9A-Z]{5}-/);
    await tid('nav-G20').click();
    await waitScreen('G20');
    await tid('g20-open-g19').click();
    await waitScreen('G19');
    await tid('g19-repost').click();
    await waitScreen('G04');
    await browser.waitUntil(async () => (await tid('g04-code').getText()) !== '', {
      timeout: 30_000,
      timeoutMsg: 'G-04 does not show the notice code',
    });
    expect(await tid('g04-code').getText()).toBe(expected);
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  // 誤りの状態も測りの標本にする（T-A-02。ui の段1設計 決め239）：画像でもフォルダーでもない物を G-13 に落とすと、
  // 同封文書のフォルダーとして確かめて読めず、誤りの表示（ErrorView。STO-006）が出る
  it('G-13 に画像でもフォルダーでもない物を落とすと誤りの表示が出る', async () => {
    const file = join(home, 'notes.txt');
    writeFileSync(file, 'not an image\n');
    await tid('nav-G13').click();
    await waitScreen('G13');
    await dropFiles([file]);
    await tid('error-view').waitForExist({ timeout: 60_000 });
    expect(await tid('error-view').getAttribute('data-number')).toBe('STO-006');
    await measureAll('G13');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  // 試験の設計書 04 の D-2（C2PA の公開の試験ファイル。tools/fetch_c2pa_testfiles.py が置く）：他の作り手の正しい署名は
  // 身元の記録を持たない署名（②）、署名が通らない見本は改ざん（⑤）と示す（ui の段1設計 決め234）
  it('G-13 で公開の試験ファイルの good と bad を分ける', async () => {
    const dir = process.env.NRSD_C2PA_SAMPLES;
    // 置き場が無ければ赤で止める（spec の字は言語の口の外なので英語）
    if (!dir) throw new Error('NRSD_C2PA_SAMPLES must name the folder of tools/fetch_c2pa_testfiles.py');
    const cases = [
      ['adobe-20220124-CA.jpg', 'ToolOnly'],
      ['adobe-20220124-E-sig-CA.jpg', 'Tampered'],
    ] as const;
    for (const [name, want] of cases) {
      // 書き出しの物の探し（shoot の下）に混ざらないよう、作業の場所の直下に写す
      const file = join(home, name);
      copyFileSync(join(dir, name), file);
      await tid('nav-G13').click();
      await waitScreen('G13');
      await dropFiles([file]);
      await tid('g13-existing').waitForExist({ timeout: 60_000 });
      expect(await tid('g13-existing').getAttribute('data-value')).toBe(want);
      await tid('nav-G07').click();
      await waitScreen('G07');
    }
  });

  // 知らない番号の透かしの画像（fixtures/other-owner.jpg。core-mark の example e2e_other_owner で作った）を G-13 に落とすと、
  // 照合の段が「他の人の番号」になり、手がかりの比較（G-24）へ進める（ui の段1設計 決め177）
  it('他の人の番号の透かしの画像は、G-13 から手がかりの比較（G-24）へ案内される', async () => {
    // 書き出しの物の探し（shoot の下）に混ざらないよう、作業の場所の直下に写す
    const file = join(home, 'other-owner.jpg');
    copyFileSync(join(import.meta.dirname, '..', 'fixtures', 'other-owner.jpg'), file);
    await tid('nav-G13').click();
    await waitScreen('G13');
    await dropFiles([file]);
    await tid('g13-to-clues').waitForClickable({ timeout: 120_000 });
    await tid('g13-to-clues').click();
    await waitScreen('G24');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  // 受け渡し用の書き出しだけが通る許可範囲の段（G-10。G09.svelte の次の行き先）を開いて的を測る（ui の段1設計 決め174 の (c)）。
  // 書き出しは始めずにホームへ戻る
  it('受け渡し用の書き出しは許可範囲の段（G-10）を通り、同封文書のフォルダーが G-13 で一致する', async function (this: Mocha.Context) {
    // 自動配置と書き出しの待ち（T-L4-03 の受け渡し用。ui の段1設計 決め241）
    this.timeout(900_000);
    await tid('g07-export').click();
    await waitScreen('G08');
    await handFiles(inputs.slice(0, 3));
    await tid('g08-purpose-delivery').click();
    await tid('g08-next').waitForEnabled({ timeout: 60_000 });
    await tid('g08-next').click();
    await waitScreen('G09', 60_000);
    await tid('g09-next').waitForClickable({ timeout: 120_000 });
    await tid('g09-next').click();
    await waitScreen('G10');
    // 国（同封する国。第5章 5）：今の国に JP が無ければ印を付ける。許可範囲の基は既定のまま
    const jp = tid('g10-countries-JP');
    await jp.waitForExist({ timeout: 30_000 });
    if (!(await jp.isSelected())) await jp.click();
    await tid('g10-next').waitForEnabled({ timeout: 30_000 });
    await tid('g10-next').click();
    await waitScreen('G11');
    await tid('g11-start').waitForEnabled({ timeout: 60_000 });
    await tid('g11-start').click();
    await tid('g11-output').waitForExist({ timeout: 600_000 });
    // 受け渡し用の出力：同封文書の一覧（00_INDEX.txt）と画像3つ（第3章 10.1、第5章 3）
    const dirs = await $$('[data-testid="g11-output-dir"]').map((e) => e.getText());
    const delivery = dirs.find((d) => existsSync(join(d, '00_INDEX.txt')));
    expect(delivery).toBeDefined();
    expect(listOutputs(delivery!).length).toBe(3);
    // G-13 に受け渡し用のフォルダーを落とすと、同封文書の一覧と全部が一致する（第5章 3.4、DD-5-4）
    await tid('nav-G13').click();
    await waitScreen('G13');
    await dropFiles([delivery!]);
    await tid('g13-folder-counts').waitForExist({ timeout: 60_000 });
    const counts = tid('g13-folder-counts');
    expect(await counts.getAttribute('data-matched')).toBe('3');
    expect(await counts.getAttribute('data-mismatched')).toBe('0');
    expect(await counts.getAttribute('data-missing')).toBe('0');
    expect(await counts.getAttribute('data-extra')).toBe('0');
    await measureAll('G13');
    await tid('nav-G07').click();
    await waitScreen('G07');
  });

  it('的は44×44 CSS 画素以上（第10章 2.7）', assertTargets);
});
