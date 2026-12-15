<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 印（第10章 2.3「色だけで意味を伝えない」）：形の違う印。装飾は aria-hidden、意味のある物は名前を付ける。
  let { name, label }: { name: string; label?: string } = $props();
  const paths: Record<string, string> = {
    home: 'M4 11 12 4l8 7v9h-5v-6H9v6H4z',
    edit: 'M4 20h4l10-10-4-4L4 16zM14 6l4 4',
    export: 'M12 4v10m-4-4 4 4 4-4M5 20h14',
    works: 'M4 5h16v14H4zM4 15l5-5 4 4 3-3 4 4',
    cases: 'M4 7h16v12H4zM9 7V4h6v3',
    verify: 'M12 3l8 4v5c0 5-3.5 8-8 9-4.5-1-8-4-8-9V7zM9 12l2 2 4-4',
    settings:
      'M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8zM3 12h2m14 0h2M12 3v2m0 14v2M6 6l1.5 1.5M16.5 16.5 18 18M6 18l1.5-1.5M16.5 7.5 18 6',
    help: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9.5 9.5a2.5 2.5 0 1 1 3.5 2.3c-.7.3-1 .8-1 1.7M12 17h.01',
    close: 'M6 6l12 12M18 6 6 18',
    check: 'M5 12l4 4 10-10',
    warn: 'M12 3 2 21h20zM12 9v5m0 3h.01',
    error: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM9 9l6 6m0-6-6 6',
    info: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 11v6m0-9h.01',
    pencil: 'M4 20h4l10-10-4-4L4 16z',
    lock: 'M6 11h12v9H6zM9 11V8a3 3 0 0 1 6 0v3',
    // 開いた錠（弧の右の脚が本体に届かない）。錠の切り替えを色だけで示さない（ui の段1設計 決め181）
    unlock: 'M6 11h12v9H6zM9 11V8a3 3 0 0 1 6 0',
    eye: 'M2 12s4-6 10-6 10 6 10 6-4 6-10 6S2 12 2 12zm10-2a2 2 0 1 0 0 4 2 2 0 0 0 0-4z',
    eyeoff: 'M3 3l18 18M2 12s4-6 10-6c2 0 3.5.5 5 1.3M22 12s-4 6-10 6c-2 0-3.5-.5-5-1.3',
    up: 'M6 15l6-6 6 6',
    down: 'M6 9l6 6 6-6',
    left: 'M15 6l-6 6 6 6',
    right: 'M9 6l6 6-6 6',
    copy: 'M8 8h12v12H8zM4 16V4h12',
    folder: 'M3 6h6l2 2h10v11H3z',
    plus: 'M12 5v14M5 12h14',
    minus: 'M5 12h14',
    undo: 'M9 14 4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3',
    redo: 'm15 14 5-5-5-5M20 9H10a6 6 0 0 0 0 12h3',
    star: 'M12 3l2.7 5.6 6.3.9-4.5 4.4 1 6.1L12 17l-5.5 3 1-6.1L3 9.5l6.3-.9z',
    clock: 'M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18zM12 7v5l3 2',
    link: 'M10 14a4 4 0 0 0 5.7 0l3-3a4 4 0 0 0-5.7-5.7l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1',
  };
</script>

<svg
  class="icon"
  viewBox="0 0 24 24"
  width="20"
  height="20"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}
>
  <path d={paths[name] ?? paths.info} />
</svg>

<style>
  .icon {
    flex: 0 0 auto;
    vertical-align: middle;
  }
</style>
