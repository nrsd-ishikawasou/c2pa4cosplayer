// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// WACZ 1.1.1 の組み立て（第6章 2.2.1・2.2.2。B-320）。archive/data.warc.gz、indexes/index.cdx、pages/pages.jsonl、screenshots/、datapackage.json、datapackage-digest.json（signedData は空）。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});
  const enc = new TextEncoder();

  const WACZ_VERSION = '1.1.1';
  const WARC_NAME = 'data.warc.gz';
  /** 第6章 2.2.2：ZIP の中のファイル 200、展開後 400MB。 */
  const MAX_ENTRIES = 200;
  const MAX_TOTAL = 400 * 1024 * 1024;
  /** Chrome の service worker は data URL でしか保存できず、64MB まで（段1設計 7）。 */
  const MAX_DATA_URL = 64 * 1024 * 1024;

  function basename(p) {
    return p.slice(p.lastIndexOf('/') + 1);
  }

  async function resourceEntry(path, bytes) {
    return {
      name: basename(path),
      path,
      hash: 'sha256:' + (await NrsdCapture.warc.sha256Hex(bytes)),
      bytes: bytes.length,
    };
  }

  /** 保存の名前（既定のダウンロードの場所からの相対。`..`・絶対のパスは使わない）。 */
  function downloadName(created, pageUrl) {
    const stamp = created.replace(/[-:]/g, '').replace(/\..*$/, '').replace('Z', '');
    let host = 'page';
    try {
      host = new URL(pageUrl).hostname.toLowerCase();
    } catch {
      /* 名前だけ */
    }
    host = host.replace(/[^a-z0-9.-]/g, '_').slice(0, 60) || 'page';
    return 'c2pa4cosplayer/capture-' + stamp + '-' + host + '.wacz';
  }

  function fitsDataUrl(bytes) {
    return bytes.length <= MAX_DATA_URL;
  }

  /**
   * page: {url, title, html, lang, ua, dims}、images: [{src, type, bytes} | {src, error}]、
   * screenshots: [{name, bytes}]、created: RFC 3339（UTC）、software: `nrsd-capture/<版> (<ブラウザ>)`。
   * 戻り：{zip, datapackage, digest, dropped}（dropped は上限で落とした画像の数）。
   */
  async function build({ page, images, screenshots, created, software }) {
    const warc = NrsdCapture.warc;
    const members = [];
    const cdx = [];
    let offset = 0;
    const push = (rec, gz, entry) => {
      members.push(gz);
      if (entry) cdx.push({ ...entry, digest: rec.digest, offset, length: gz.length });
      offset += gz.length;
    };
    const info = await warc.warcinfo(created, software);
    push(info, await NrsdCapture.gzip.member(info.bytes), null);
    const htmlBytes = enc.encode(page.html);
    const htmlRec = await warc.resource(created, info.id, page.url, 'text/html; charset=utf-8', htmlBytes);
    push(htmlRec, await NrsdCapture.gzip.member(htmlRec.bytes), {
      url: page.url,
      ts: created,
      mime: 'text/html',
    });

    // 上限（第6章 2.2.2）に収まるまで、大きい画像から落とす。
    const ok = images.filter((i) => i.bytes && !i.error);
    ok.sort((a, b) => a.bytes.length - b.bytes.length);
    const failed = images.filter((i) => i.error).map((i) => i.src);
    let budget =
      MAX_TOTAL - htmlBytes.length - screenshots.reduce((n, s) => n + s.bytes.length, 0) - 1024 * 1024;
    let slots = MAX_ENTRIES - 6 - screenshots.length;
    const kept = [];
    let dropped = 0;
    for (const i of ok) {
      if (kept.length < slots && i.bytes.length <= budget) {
        kept.push(i);
        budget -= i.bytes.length;
      } else {
        dropped++;
      }
    }
    for (const i of kept) {
      const rec = await warc.resource(created, info.id, i.src, i.type || 'application/octet-stream', i.bytes);
      push(rec, await NrsdCapture.gzip.member(rec.bytes), {
        url: i.src,
        ts: created,
        mime: (i.type || 'application/octet-stream').split(';')[0],
      });
    }
    const meta = await warc.metadata(created, info.id, page.url, [
      ['capture-time', created],
      ['page-url', page.url],
      ['page-title', page.title || ''],
      ['browser', page.ua || ''],
      ['extension-software', software],
      ['viewport', page.dims ? page.dims.innerWidth + 'x' + page.dims.innerHeight : ''],
      ['device-pixel-ratio', page.dims ? String(page.dims.dpr) : ''],
      ['page-size', page.dims ? page.dims.scrollWidth + 'x' + page.dims.scrollHeight : ''],
      ['images-captured', String(kept.length)],
      ['images-dropped', String(dropped)],
      ['images-failed', failed.join(' ')],
      ['screenshot-parts', String(screenshots.length)],
    ]);
    push(meta, await NrsdCapture.gzip.member(meta.bytes), null);
    const warcBytes = NrsdCapture.zip.concat(members);

    const cdxText = enc.encode(NrsdCapture.cdxj.index(cdx, WARC_NAME));
    const pagesText = enc.encode(
      JSON.stringify({ format: 'json-pages-1.0', id: 'pages', title: 'All Pages' }) +
        '\n' +
        JSON.stringify({ id: crypto.randomUUID(), url: page.url, ts: created, title: page.title || '' }) +
        '\n',
    );

    const entries = [
      { path: 'archive/' + WARC_NAME, bytes: warcBytes },
      { path: 'indexes/index.cdx', bytes: cdxText },
      { path: 'pages/pages.jsonl', bytes: pagesText },
      ...screenshots.map((s) => ({ path: 'screenshots/' + s.name, bytes: s.bytes })),
    ];
    const resources = [];
    for (const e of entries) resources.push(await resourceEntry(e.path, e.bytes));
    const datapackage = {
      profile: 'data-package',
      wacz_version: WACZ_VERSION,
      created,
      software,
      title: page.title || page.url,
      mainPageUrl: page.url,
      mainPageDate: created,
      resources,
    };
    const dpBytes = enc.encode(JSON.stringify(datapackage, null, 2));
    const digest = {
      path: 'datapackage.json',
      hash: 'sha256:' + (await warc.sha256Hex(dpBytes)),
      signedData: {},
    };
    entries.push({ path: 'datapackage.json', bytes: dpBytes });
    entries.push({ path: 'datapackage-digest.json', bytes: enc.encode(JSON.stringify(digest, null, 2)) });
    const zip = NrsdCapture.zip.write(entries, new Date(created));
    return { zip, datapackage, digest, dropped, failed };
  }

  NrsdCapture.wacz = { build, downloadName, fitsDataUrl, WACZ_VERSION, MAX_ENTRIES, MAX_TOTAL, MAX_DATA_URL };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.wacz;
})(globalThis);
