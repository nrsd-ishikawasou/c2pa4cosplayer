<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 縮小画像（asset:// の URL。第10章 3.4）。代替の文を必ず持つ。画面は中心がキャッシュに作った絵だけを描き、
  // 利用者のファイルを直に読まない（第1章 6.1・6.2。ui の段1設計 決め54）。`key` と `load` を渡すと、つけた時に
  // 待ち行列で頼み、外した時に捨てる（決め37）。`version` は持ち直しの印（URL の問い合わせ）。
  import { fileSrc } from '$lib/runtime';
  import * as queue from '$lib/thumbqueue';
  let {
    path = null,
    alt,
    size = 120,
    key = null,
    load = null,
    version = 0,
  }: {
    path?: string | null;
    alt: string;
    size?: number;
    key?: string | null;
    load?: (() => Promise<string | null>) | null;
    version?: number;
  } = $props();

  let loaded = $state<string | null>(null);
  $effect(() => {
    if (!key || !load) return;
    const k = key;
    const fn = load;
    void version;
    let alive = true;
    void queue.request(k, fn).then((p) => {
      if (alive && p) loaded = p;
    });
    return () => {
      alive = false;
      queue.cancel(k);
    };
  });
  const shown = $derived(key ? loaded : path);
  const src = $derived(shown ? fileSrc(shown) + (version ? `?v=${version}` : '') : '');
</script>

{#if src}
  <img {src} {alt} width={size} height={size} loading="lazy" />
{:else if alt}
  <div class="empty" style={`width:${size}px;height:${size}px`} role="img" aria-label={alt}></div>
{:else}
  <!-- 代わりの文が空（隣に同じ字句がある飾り）なら支援技術から隠す -->
  <div class="empty" style={`width:${size}px;height:${size}px`} aria-hidden="true"></div>
{/if}

<style>
  img {
    object-fit: cover;
    border-radius: var(--radius-sm);
    background: var(--c-work-bg);
  }
  .empty {
    border-radius: var(--radius-sm);
    background: var(--c-work-bg);
  }
</style>
