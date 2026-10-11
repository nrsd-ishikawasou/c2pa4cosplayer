<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 編集の画面の中央（第4章 9.1・9.2・9.4、第10章 DD-10-5）。描画は中心の preview の結果を重ねるだけ。
  // ポインターのイベントで選ぶ・動かす・大きさ・回転。吸着の線。キーの割り当て（9.3）。数で入れる欄は Inspector。
  import { fileSrc } from '$lib/runtime';
  import { commands } from '$lib/bindings';
  import { t } from '$lib/t.svelte';
  import { actionFor, detectPlatform, isTyping } from '$lib/keymap';
  import {
    angleFromHandle,
    fitZoom,
    guideLines,
    nextZoom,
    nudge,
    scaleFromHandle,
    snapRotation,
    snapTo,
  } from '$lib/geometry';
  import type { T } from '$lib/bindings';
  type Block = T.core_render.snapshot.Block;
  type EditTarget = T.app_client.commands.editor.EditTarget;
  type PreviewOut = T.app_client.commands.editor.PreviewOut;
  type Template = T.core_work.model.Template;
  let {
    target,
    template,
    selected = $bindable<string[]>([]),
    onchange,
    onaction,
  }: {
    target: EditTarget;
    template: Template | null;
    selected?: string[];
    /** 変更を中心へ（apply_edit の op）。 */
    onchange: (op: T.core_work.editor.EditOp_Deserialize) => Promise<void>;
    onaction?: (a: string) => void;
  } = $props();

  const platform = detectPlatform();
  let el = $state<HTMLDivElement | null>(null);
  let width = $state(800);
  let height = $state(600);
  let zoom = $state(0);
  let origin = $state<[number, number]>([0, 0]);
  let out = $state<PreviewOut | null>(null);
  let compare = $state(false);
  let drag: {
    kind: 'move' | 'scale' | 'rotate';
    id: string;
    startX: number;
    startY: number;
    rect: [number, number, number, number];
    moved: boolean;
  } | null = null;
  let guides = $state<{ x: number | null; y: number | null }>({ x: null, y: null });
  let photo = $state<{ w: number; h: number }>({ w: 0, h: 0 });
  let version = $state(0);

  export function refresh() {
    version++;
  }
  $effect(() => {
    void version;
    const tg = target;
    const z = zoom;
    const o = origin;
    commands
      .preview(tg, { width, height, scale: z, origin: o }, null)
      .then((r) => (out = r))
      .catch(() => undefined);
  });
  $effect(() => {
    if (!el) return;
    const ro = new ResizeObserver(() => {
      width = el!.clientWidth;
      height = el!.clientHeight;
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  function blockOf(id: string): Block | undefined {
    return template?.blocks.find((b) => b.id === id);
  }
  function rectOf(id: string): [number, number, number, number] | null {
    const b = out?.blocks.find((x) => x.id === id);
    return b ? [b.x, b.y, b.w, b.h] : null;
  }
  const shortEdge = $derived(Math.max(1, Math.min(photo.w || width, photo.h || height)));

  function onImgLoad(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    photo = { w: img.naturalWidth, h: img.naturalHeight };
    if (zoom === 0) zoom = fitZoom({ w: width, h: height }, photo);
  }

  function pointerDown(e: PointerEvent, id: string, kind: 'move' | 'scale' | 'rotate') {
    const b = blockOf(id);
    if (!b) return;
    const additive = e.shiftKey;
    if (kind === 'move') {
      if (additive) selected = selected.includes(id) ? selected.filter((s) => s !== id) : [...selected, id];
      else if (!selected.includes(id)) selected = [id];
    }
    const r = rectOf(id);
    if (!r) return;
    drag = { kind, id, startX: e.clientX, startY: e.clientY, rect: r, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function pointerMove(e: PointerEvent) {
    if (!drag) return;
    drag.moved = true;
    const dx = (e.clientX - drag.startX) / Math.max(1, zoom);
    const dy = (e.clientY - drag.startY) / Math.max(1, zoom);
    const [x, y, w, h] = drag.rect;
    if (drag.kind === 'move') {
      const others = (out?.blocks ?? [])
        .filter((x) => x.id !== drag!.id)
        .map((x) => ({ x: x.x / width, y: x.y / height, w: x.w / width, h: x.h / height }));
      const g = guideLines(others);
      const nx = snapTo((x + dx * zoom) / width, g.x, e.altKey);
      const ny = snapTo((y + dy * zoom) / height, g.y, e.altKey);
      guides = { x: nx.snapped, y: ny.snapped };
      void w;
      void h;
    }
  }
  async function pointerUp(e: PointerEvent) {
    if (!drag) return;
    const d = drag;
    drag = null;
    guides = { x: null, y: null };
    if (!d.moved) return;
    const b = blockOf(d.id);
    if (!b) return;
    const [x, y, w, h] = d.rect;
    const dx = (e.clientX - d.startX) / Math.max(1e-6, zoom);
    const dy = (e.clientY - d.startY) / Math.max(1e-6, zoom);
    if (d.kind === 'move') {
      // 余白（短辺に対する割合）を動かす。基準点はそのまま（第4章 7.1）。
      const sx = b.anchor.includes('right') ? -1 : b.anchor.includes('left') ? 1 : 0;
      const sy = b.anchor.includes('bottom') ? -1 : b.anchor.includes('top') ? 1 : 0;
      await onchange({
        kind: 'set_block_position',
        block: b.id,
        anchor: b.anchor,
        inset: [(b.inset[0] ?? 0) + (sx * dx) / shortEdge, (b.inset[1] ?? 0) + (sy * dy) / shortEdge],
      });
    } else if (d.kind === 'scale') {
      const origin = { x: x, y: y };
      const s = scaleFromHandle(
        origin,
        { x: x + w, y: y + h },
        { x: x + w + dx * zoom, y: y + h + dy * zoom },
      );
      await onchange({ kind: 'set_block_scale', block: b.id, scale: Math.max(0.05, (b.scale ?? 1) * s) });
    } else {
      const center = { x: x + w / 2, y: y + h / 2 };
      const deg = angleFromHandle(center, { x: x + w / 2 + dx * zoom, y: y - 24 + dy * zoom });
      await onchange({ kind: 'set_block_rotation', block: b.id, rotation: snapRotation(deg, e.shiftKey) });
    }
    refresh();
  }

  async function keydown(e: KeyboardEvent) {
    if (isTyping(e.target)) return;
    const a = actionFor(e, platform);
    if (!a) return;
    if (a === 'compare') {
      compare = true;
      e.preventDefault();
      return;
    }
    if (a.startsWith('nudge_')) {
      e.preventDefault();
      for (const id of selected) {
        const b = blockOf(id);
        if (!b) continue;
        const dir = a === 'nudge_left' || a === 'nudge_up' ? -1 : 1;
        const inset: [number, number] =
          a === 'nudge_left' || a === 'nudge_right'
            ? [
                nudge(b.inset[0] ?? 0, (b.anchor.includes('right') ? -dir : dir) as 1 | -1, e.shiftKey),
                b.inset[1] ?? 0,
              ]
            : [
                b.inset[0] ?? 0,
                nudge(b.inset[1] ?? 0, (b.anchor.includes('bottom') ? -dir : dir) as 1 | -1, e.shiftKey),
              ];
        await onchange({ kind: 'set_block_position', block: b.id, anchor: b.anchor, inset });
      }
      refresh();
      return;
    }
    if (a === 'zoom_in' || a === 'zoom_out') {
      e.preventDefault();
      zoom = nextZoom(zoom, a === 'zoom_in' ? 1 : -1);
      return;
    }
    if (a === 'zoom_fit') {
      e.preventDefault();
      zoom = fitZoom({ w: width, h: height }, photo);
      return;
    }
    if (a === 'zoom_actual') {
      e.preventDefault();
      zoom = 1;
      return;
    }
    if (a === 'deselect') {
      selected = [];
      return;
    }
    if (a === 'select_all') {
      e.preventDefault();
      selected = (template?.blocks ?? []).map((b) => b.id);
      return;
    }
    e.preventDefault();
    onaction?.(a);
  }
  function keyup(e: KeyboardEvent) {
    if (e.key === '\\' || e.key === '¥') compare = false;
  }
  function wheel(e: WheelEvent) {
    if (!(platform === 'mac' ? e.metaKey : e.ctrlKey)) return;
    e.preventDefault();
    zoom = nextZoom(zoom, e.deltaY < 0 ? 1 : -1);
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex a11y_no_noninteractive_element_interactions -->
<div
  class="canvas"
  bind:this={el}
  data-work
  tabindex="0"
  role="application"
  aria-label={t('g25.canvas')}
  onkeydown={keydown}
  onkeyup={keyup}
  onwheel={wheel}
  onpointermove={pointerMove}
  onpointerup={pointerUp}
>
  {#if out?.photo_preview}
    <img src={fileSrc(out.photo_preview)} alt={t('g25.preview_alt')} onload={onImgLoad} draggable="false" />
  {/if}
  {#if out && !compare}
    {#each out.blocks as blk (blk.id)}
      {@const id = blk.id}
      {@const [x, y, w, h] = [blk.x, blk.y, blk.w, blk.h]}
      {@const sel = selected.includes(id)}
      {@const locked = blockOf(id)?.layers.every((l) => l.locked) ?? false}
      <div
        class="block"
        class:sel
        class:locked
        style={`left:${x}px;top:${y}px;width:${w}px;height:${h}px`}
        role="button"
        tabindex="-1"
        aria-label={blockOf(id)?.name ?? id}
        aria-pressed={sel}
        onpointerdown={(e) => !locked && pointerDown(e, id, 'move')}
      >
        <img class="render" src={fileSrc(blk.path)} alt="" draggable="false" />
        {#if sel && !locked}
          <div
            class="handle rotate"
            role="slider"
            aria-label={t('g25.rotate_handle')}
            aria-valuenow={blockOf(id)?.rotation ?? 0}
            tabindex="-1"
            onpointerdown={(e) => {
              e.stopPropagation();
              pointerDown(e, id, 'rotate');
            }}
          ></div>
          <div
            class="handle corner"
            role="slider"
            aria-label={t('g25.scale_handle')}
            aria-valuenow={blockOf(id)?.scale ?? 1}
            tabindex="-1"
            onpointerdown={(e) => {
              e.stopPropagation();
              pointerDown(e, id, 'scale');
            }}
          ></div>
        {/if}
      </div>
    {/each}
    {#if guides.x !== null}<div class="guide v" style={`left:${guides.x * width}px`}></div>{/if}
    {#if guides.y !== null}<div class="guide h" style={`top:${guides.y * height}px`}></div>{/if}
    {#each out.issues as i (i)}<span class="issue">{t(`layout_issue.${i}`)}</span>{/each}
  {/if}
  <div class="zoom" aria-live="polite">
    {Math.round(zoom * 100)}%{compare ? ` ・ ${t('g25.comparing')}` : ''}
  </div>
</div>

<style>
  .canvas {
    position: relative;
    width: 100%;
    height: 100%;
    min-height: 480px;
    overflow: hidden;
    border-radius: var(--radius);
    touch-action: none;
    user-select: none;
  }
  img {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    pointer-events: none;
  }
  .block {
    position: absolute;
    border: 1px dashed rgba(255, 255, 255, 0.7);
    cursor: move;
  }
  .block.sel {
    border: 2px solid var(--c-focus-inner);
    box-shadow: 0 0 0 1px var(--c-focus-outer);
  }
  .block.locked {
    cursor: not-allowed;
    border-style: dotted;
  }
  .handle {
    position: absolute;
    width: 44px;
    height: 44px;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .handle::after {
    content: '';
    width: 14px;
    height: 14px;
    background: var(--c-focus-inner);
    border: 2px solid var(--c-focus-outer);
    border-radius: 50%;
  }
  .corner {
    right: -22px;
    bottom: -22px;
    cursor: nwse-resize;
  }
  .rotate {
    left: calc(50% - 22px);
    top: -46px;
    cursor: grab;
  }
  .guide {
    position: absolute;
    background: var(--c-accent);
    pointer-events: none;
  }
  .guide.v {
    top: 0;
    bottom: 0;
    width: 1px;
  }
  .guide.h {
    left: 0;
    right: 0;
    height: 1px;
  }
  .issue {
    position: absolute;
    left: 8px;
    bottom: 8px;
    background: var(--c-warn);
    color: #000;
    padding: 0 var(--sp-2);
    border-radius: 4px;
  }
  .zoom {
    position: absolute;
    right: 8px;
    bottom: 8px;
    color: var(--c-work-text);
    font-size: var(--fs-note);
  }
</style>
