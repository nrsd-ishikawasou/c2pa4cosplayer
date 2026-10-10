// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// ページ全体の画面の画像：見えている範囲を上から送りながら captureVisibleTab で撮り、OffscreenCanvas で継ぎ足す（第6章 2.2.2 の1。段1設計 3・4）。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});

  /** captureVisibleTab は1秒に2回まで（Chrome の MAX_CAPTURE_VISIBLE_TAB_CALLS_PER_SECOND）。 */
  const INTERVAL_MS = 600;
  /** 1枚の画像の高さの上限（画素）。ブラウザの canvas の上限の内。 */
  const MAX_PART_PX = 16384;

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  /** 撮る位置の一覧（CSS 画素）。最後は末尾に合わせる。 */
  function plan(scrollHeight, innerHeight) {
    const ys = [];
    for (let y = 0; y < scrollHeight; y += innerHeight) ys.push(y);
    if (ys.length === 0) ys.push(0);
    const last = Math.max(0, scrollHeight - innerHeight);
    if (ys[ys.length - 1] !== last) ys[ys.length - 1] = last;
    return ys;
  }

  /**
   * api: browser/chrome、scroll(y) → {x,y}（頁の中で scrollTo を実行する関数）、dims: collectPage の dims。
   * 戻り：[{name, bytes}]（PNG。高さが上限を超える頁は複数）。
   */
  async function captureFullPage(api, scroll, dims) {
    const dpr = dims.dpr || 1;
    const width = Math.round(dims.innerWidth * dpr);
    const parts = [];
    const ys = plan(dims.scrollHeight, dims.innerHeight);
    let canvas = null;
    let ctx = null;
    let partTop = 0;
    let partHeight = 0;
    const flush = async () => {
      if (!canvas) return;
      const blob = await canvas.convertToBlob({ type: 'image/png' });
      parts.push({
        name: 'page-' + (parts.length + 1) + '.png',
        bytes: new Uint8Array(await blob.arrayBuffer()),
      });
      canvas = null;
    };
    for (const y of ys) {
      const at = await scroll(y);
      await sleep(INTERVAL_MS);
      const dataUrl = await api.tabs.captureVisibleTab({ format: 'png' });
      const blob = await (await fetch(dataUrl)).blob();
      const bmp = await createImageBitmap(blob);
      const top = Math.round(at.y * dpr);
      if (!canvas || top + bmp.height > partTop + partHeight) {
        await flush();
        partTop = top;
        partHeight = Math.min(MAX_PART_PX, Math.round(dims.scrollHeight * dpr) - top);
        canvas = new OffscreenCanvas(width, Math.max(1, partHeight));
        ctx = canvas.getContext('2d');
      }
      ctx.drawImage(bmp, 0, top - partTop);
      bmp.close();
    }
    await flush();
    await scroll(dims.scrollY || 0);
    return parts;
  }

  NrsdCapture.stitch = { plan, captureFullPage, INTERVAL_MS, MAX_PART_PX };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.stitch;
})(globalThis);
