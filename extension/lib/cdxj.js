// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// CDXJ の索引（Webrecorder CDXJ 0.1.0）。SURT は core-case の warc.rs の surt と同じ規則。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});

  function surt(urlText) {
    const u = new URL(urlText);
    let host = u.hostname.toLowerCase();
    if (host.startsWith('www.')) host = host.slice(4);
    let s = host.split('.').reverse().join(',');
    if (u.port) s += ':' + u.port;
    s += ')' + u.pathname;
    if (u.search) s += u.search;
    return s;
  }

  /** RFC 3339 の UTC → 14桁。 */
  function ts14(iso) {
    return iso.replace(/[^0-9]/g, '').slice(0, 14);
  }

  /** entries: [{url, ts, mime, digest, offset, length}] → 行をバイトの順に並べた文字列。 */
  function index(entries, filename) {
    const lines = entries.map((e) => {
      let key;
      try {
        key = surt(e.url);
      } catch {
        key = e.url;
      }
      const v = {
        url: e.url,
        mime: e.mime,
        digest: e.digest,
        length: String(e.length),
        offset: String(e.offset),
        filename,
      };
      return key + ' ' + ts14(e.ts) + ' ' + JSON.stringify(v);
    });
    lines.sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    return lines.length ? lines.join('\n') + '\n' : '';
  }

  NrsdCapture.cdxj = { surt, ts14, index };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.cdxj;
})(globalThis);
