<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 縮小画像（asset:// の URL。第10章 3.4）。代替の文を必ず持つ。
  import { convertFileSrc } from '@tauri-apps/api/core';
  let { path, alt, size = 120 }: { path: string | null; alt: string; size?: number } = $props();
  const src = $derived(path ? convertFileSrc(path) : '');
</script>

{#if src}
  <img {src} {alt} width={size} height={size} loading="lazy" />
{:else}
  <div class="empty" style={`width:${size}px;height:${size}px`} role="img" aria-label={alt}></div>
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
