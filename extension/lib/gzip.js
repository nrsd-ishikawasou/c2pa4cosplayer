// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// gzip のメンバー（RFC 1952）。WARC は記録ごとに1メンバー（ISO 28500 附属書 D）。CompressionStream は service worker・event page・Node 22 にある。
(function (root) {
  const NrsdCapture = root.NrsdCapture || (root.NrsdCapture = {});

  async function member(bytes) {
    const stream = new Blob([bytes]).stream().pipeThrough(new CompressionStream('gzip'));
    return new Uint8Array(await new Response(stream).arrayBuffer());
  }

  NrsdCapture.gzip = { member };
  if (typeof module !== 'undefined' && module.exports) module.exports = NrsdCapture.gzip;
})(globalThis);
