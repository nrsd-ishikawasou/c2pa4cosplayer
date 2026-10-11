<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 中心の preview（写真の縮小とまとまりの枠）を重ねて見せるだけ（第4章 9.4、第1章 6.1）。G-09 の右の拡大に使う。
  import { fileSrc } from '$lib/runtime';
  import { commands } from '$lib/bindings';
  import { t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  type EditTarget = T.app_client.commands.editor.EditTarget;
  type PreviewOut = T.app_client.commands.editor.PreviewOut;
  let {
    target,
    width = 280,
    height = 280,
  }: { target: EditTarget; width?: number; height?: number } = $props();
  let out = $state<PreviewOut | null>(null);
  $effect(() => {
    const tg = target;
    commands
      .preview(tg, { width, height, scale: 1, origin: [0, 0] }, null)
      .then((o) => (out = o))
      .catch(() => (out = null));
  });
</script>

<div class="pane" style={`width:${width}px;height:${height}px`} data-work>
  {#if out?.photo_preview}
    <img src={fileSrc(out.photo_preview)} alt={t('g25.preview_alt')} />
  {/if}
  {#if out}
    {#each out.blocks as b (b.id)}
      <img
        class="block"
        src={fileSrc(b.path)}
        alt={b.id}
        style={`left:${b.x}px;top:${b.y}px;width:${b.w}px;height:${b.h}px`}
      />
    {/each}
    {#each out.issues as i (i)}
      <span class="issue">{t(`layout_issue.${i}`)}</span>
    {/each}
  {/if}
</div>

<style>
  .pane {
    position: relative;
    overflow: hidden;
    border-radius: var(--radius-sm);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .block {
    position: absolute;
    border: 1px solid var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
    pointer-events: none;
  }
  .issue {
    position: absolute;
    left: 4px;
    bottom: 4px;
    background: var(--c-warn);
    color: #000;
    padding: 0 var(--sp-1);
    border-radius: 4px;
    font-size: var(--fs-note);
  }
</style>
