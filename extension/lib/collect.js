// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 頁の中で動く関数（scripting.executeScript の func）。注入されるので、それぞれ自分だけで完結する（他の lib を参照しない）。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});

  /** 頁の URL・題・DOM の写し・画像の一覧（表示の大きい順に maxImages まで）・寸法・UA。 */
  function collectPage(maxImages) {
    const imgs = [];
    const seen = new Set();
    for (const img of document.images) {
      const src = img.currentSrc || img.src;
      if (!src || seen.has(src) || !/^https?:/.test(src)) continue;
      if (!img.complete || img.naturalWidth === 0) continue;
      seen.add(src);
      imgs.push({ src, w: img.naturalWidth, h: img.naturalHeight });
    }
    const og = document.querySelector('meta[property="og:image"]');
    if (og && og.content && /^https?:/.test(og.content) && !seen.has(og.content)) {
      imgs.push({ src: new URL(og.content, location.href).href, w: 1, h: 1, og: true });
    }
    imgs.sort((a, b) => b.w * b.h - a.w * a.h);
    const doctype = document.doctype
      ? '<!DOCTYPE ' +
        document.doctype.name +
        (document.doctype.publicId ? ' PUBLIC "' + document.doctype.publicId + '"' : '') +
        (document.doctype.systemId ? ' "' + document.doctype.systemId + '"' : '') +
        '>\n'
      : '';
    return {
      url: location.href,
      title: document.title,
      lang: document.documentElement.lang || '',
      html: doctype + document.documentElement.outerHTML,
      ua: navigator.userAgent,
      dims: {
        scrollWidth: document.documentElement.scrollWidth,
        scrollHeight: Math.max(
          document.documentElement.scrollHeight,
          document.body ? document.body.scrollHeight : 0,
        ),
        innerWidth: window.innerWidth,
        innerHeight: window.innerHeight,
        dpr: window.devicePixelRatio || 1,
        scrollX: window.scrollX,
        scrollY: window.scrollY,
      },
      images: imgs.slice(0, maxImages),
    };
  }

  /** 画像を頁の文脈で取る（頁自身と同じ要求。拡張は見出しを足さない）。読めなければ canvas、それも駄目なら error。 */
  async function fetchImages(srcs) {
    const toBase64 = (blob) =>
      new Promise((resolve, reject) => {
        const r = new FileReader();
        r.onload = () => resolve(String(r.result).split(',')[1] || '');
        r.onerror = () => reject(r.error);
        r.readAsDataURL(blob);
      });
    const out = [];
    for (const src of srcs) {
      try {
        const res = await fetch(src, { credentials: 'include', cache: 'force-cache', redirect: 'follow' });
        if (!res.ok) throw new Error('status ' + res.status);
        const blob = await res.blob();
        out.push({ src, type: blob.type || 'application/octet-stream', base64: await toBase64(blob) });
        continue;
      } catch (e) {
        try {
          const img = Array.from(document.images).find((i) => (i.currentSrc || i.src) === src);
          if (!img) throw e;
          const c = document.createElement('canvas');
          c.width = img.naturalWidth;
          c.height = img.naturalHeight;
          c.getContext('2d').drawImage(img, 0, 0);
          const blob = await new Promise((resolve) => c.toBlob(resolve, 'image/png'));
          if (!blob) throw new Error('canvas', { cause: e });
          out.push({ src, type: 'image/png', base64: await toBase64(blob), fromCanvas: true });
        } catch (e2) {
          out.push({ src, error: String((e2 && e2.message) || e2) });
        }
      }
    }
    return out;
  }

  /** 送る（撮る位置へ）。戻りは実際の位置。 */
  function scrollTo(y) {
    window.scrollTo(0, y);
    return { x: window.scrollX, y: window.scrollY };
  }

  NrsdCapture.collect = { collectPage, fetchImages, scrollTo };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.collect;
})(globalThis);
