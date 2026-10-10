// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 押し釦1つの流れ（第6章 2.2.2。段1設計 3）。Firefox は event page、Chrome は sw.js が importScripts で読む。
(function (root) {
  const api = root.browser || root.chrome;
  const C = root.NrsdCapture;
  const VERSION = api.runtime.getManifest().version;
  const MAX_IMAGES = 20;
  /** 進行中のダウンロード（番号 → {objectUrl}）。service worker が落ちれば失われるが、保存した .wacz は監視のフォルダー・手での取り込みで拾える。 */
  const pending = new Map();
  let busy = false;

  const msg = (k) => api.i18n.getMessage(k) || k;

  function browserTag() {
    const ua = root.navigator ? root.navigator.userAgent : '';
    const m = ua.match(/(Firefox|Edg|OPR|Chrome)\/([\d.]+)/);
    if (!m) return 'Unknown/0';
    const name = { Edg: 'Edge', OPR: 'Opera' }[m[1]] || m[1];
    return name + '/' + m[2];
  }

  async function badge(text, title, tabId) {
    try {
      await api.action.setBadgeText({ text, tabId });
      await api.action.setTitle({ title, tabId });
    } catch {
      /* 表示だけ */
    }
  }

  async function exec(tabId, func, args) {
    const results = await api.scripting.executeScript({ target: { tabId }, func, args: args || [] });
    return results && results[0] ? results[0].result : undefined;
  }

  function openInApp(filename) {
    const url = 'c2pa4cosplayer://import?path=' + encodeURIComponent(filename);
    api.tabs.create({ url, active: false }).then((t) => {
      setTimeout(() => api.tabs.remove(t.id).catch(() => {}), 3000);
    });
  }

  api.downloads.onChanged.addListener((delta) => {
    const p = pending.get(delta.id);
    if (!p || !delta.state) return;
    if (delta.state.current === 'complete') {
      pending.delete(delta.id);
      if (p.objectUrl) URL.revokeObjectURL(p.objectUrl);
      api.downloads.search({ id: delta.id }).then((items) => {
        if (items && items[0] && items[0].filename) openInApp(items[0].filename);
      });
    } else if (delta.state.current === 'interrupted') {
      pending.delete(delta.id);
      if (p.objectUrl) URL.revokeObjectURL(p.objectUrl);
      badge('!', msg('failed'), p.tabId);
    }
  });

  async function capture(tab) {
    if (busy) return;
    busy = true;
    const tabId = tab.id;
    try {
      await badge('…', msg('working'), tabId);
      const page = await exec(tabId, C.collect.collectPage, [MAX_IMAGES]);
      const fetched = await exec(tabId, C.collect.fetchImages, [page.images.map((i) => i.src)]);
      const images = (fetched || []).map((i) =>
        i.error ? i : { src: i.src, type: i.type, bytes: C.base64.decode(i.base64) },
      );
      const scroll = (y) => exec(tabId, C.collect.scrollTo, [y]);
      const screenshots = await C.stitch.captureFullPage(api, scroll, page.dims);
      const created = new Date().toISOString();
      const software = 'nrsd-capture/' + VERSION + ' (' + browserTag() + ')';
      const built = await C.wacz.build({ page, images, screenshots, created, software });
      const filename = C.wacz.downloadName(created, page.url);
      let url;
      let objectUrl = null;
      if (typeof URL.createObjectURL === 'function') {
        objectUrl = URL.createObjectURL(new Blob([built.zip], { type: 'application/zip' }));
        url = objectUrl;
      } else {
        if (!C.wacz.fitsDataUrl(built.zip)) {
          await badge('!', msg('too_large'), tabId);
          return;
        }
        url = 'data:application/zip;base64,' + C.base64.encode(built.zip);
      }
      const id = await api.downloads.download({ url, filename, conflictAction: 'uniquify', saveAs: false });
      pending.set(id, { objectUrl, tabId });
      await badge('✓', msg('done'), tabId);
    } catch (e) {
      await badge('!', msg('failed') + ' ' + ((e && e.message) || e), tabId);
    } finally {
      busy = false;
    }
  }

  api.action.onClicked.addListener((tab) => {
    capture(tab);
  });

  root.NrsdCaptureBackground = { capture, browserTag };
})(globalThis);
