<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 選んだ要素の設定（第4章 3.2・7.1・7.4、第10章 G-25 右）。数で入れる欄（第4章 9.1）。
  import { t } from '$lib/t.svelte';
  import { clampRotation } from '$lib/geometry';
  import { ANCHORS, type Block, type Color, type Layer } from '$lib/types';
  import Choice from '$components/Choice.svelte';
  import Field from '$components/Field.svelte';
  let {
    block,
    layer,
    fonts,
    recentColors,
    sessionMode = null,
    onop,
    onpickColor,
  }: {
    block: Block;
    layer: Layer | null;
    fonts: string[];
    recentColors: string[];
    /** 作業を直す状態：この作業のすべての写真／この写真だけ。 */
    sessionMode?: 'all' | 'photo' | null;
    onop: (op: unknown) => Promise<void>;
    onpickColor?: () => Promise<Color | null>;
  } = $props();
  let scope = $state<string>(sessionMode ?? 'all');
  const hex = (c: Color | null | undefined) =>
    c ? `#${[c.r, c.g, c.b].map((v) => v.toString(16).padStart(2, '0')).join('')}` : '#ffffff';
  const fromHex = (h: string): Color => ({
    r: parseInt(h.slice(1, 3), 16),
    g: parseInt(h.slice(3, 5), 16),
    b: parseInt(h.slice(5, 7), 16),
  });
  const text = $derived(layer && layer.kind === 'text' ? layer : null);
  const colorMode = $derived(
    text
      ? text.style.color === 'Auto'
        ? 'auto'
        : hex(text.style.color.Fixed) === '#ffffff'
          ? 'white'
          : hex(text.style.color.Fixed) === '#000000'
            ? 'black'
            : 'custom'
      : 'auto',
  );

  async function style(patch: Record<string, unknown>) {
    if (!layer) return;
    await onop({
      kind: 'set_text_style',
      block: block.id,
      layer: layer.id,
      style: { ...(text?.style ?? {}), ...patch },
    });
  }
  async function setColorMode(v: string | string[] | boolean) {
    const m = String(v);
    if (m === 'auto') await style({ color: 'Auto' });
    else if (m === 'white') await style({ color: { Fixed: { r: 255, g: 255, b: 255 } } });
    else if (m === 'black') await style({ color: { Fixed: { r: 0, g: 0, b: 0 } } });
    else if (m === 'pick' && onpickColor) {
      const c = await onpickColor();
      if (c) await style({ color: { Fixed: c } });
    }
  }
</script>

<div class="inspector">
  {#if sessionMode}
    <Choice
      kind="radio"
      name="scope"
      legend={t('g25.effect_scope')}
      options={[
        { value: 'all', label: t('g25.effect_all') },
        { value: 'photo', label: t('g25.effect_photo') },
      ]}
      bind:value={scope}
      onchange={(v) => onop({ kind: 'set_edit_scope', scope: String(v) })}
    />
  {/if}
  <h2>{block.name}</h2>
  <Field
    id="bname"
    label={t('g25.block_name')}
    value={block.name}
    oninput={(v) => onop({ kind: 'rename_block', block: block.id, name: v })}
  />
  <label class="sel"
    >{t('g25.anchor')}
    <select
      value={block.anchor}
      onchange={(e) =>
        onop({
          kind: 'set_block_position',
          block: block.id,
          anchor: (e.currentTarget as HTMLSelectElement).value,
          inset: block.inset,
        })}
    >
      {#each ANCHORS as a (a)}<option value={a}>{t(`anchor.${a}`)}</option>{/each}
    </select>
  </label>
  <div class="row">
    <Field
      id="insx"
      type="number"
      label={t('g25.inset_x')}
      value={String(Math.round(block.inset[0] * 1000) / 10)}
      oninput={(v) =>
        onop({
          kind: 'set_block_position',
          block: block.id,
          anchor: block.anchor,
          inset: [Number(v) / 100, block.inset[1]],
        })}
    />
    <Field
      id="insy"
      type="number"
      label={t('g25.inset_y')}
      value={String(Math.round(block.inset[1] * 1000) / 10)}
      oninput={(v) =>
        onop({
          kind: 'set_block_position',
          block: block.id,
          anchor: block.anchor,
          inset: [block.inset[0], Number(v) / 100],
        })}
    />
    <Field
      id="bscale"
      type="number"
      label={t('g25.size')}
      value={String(Math.round(block.scale * 100))}
      oninput={(v) =>
        Number(v) > 0 && onop({ kind: 'set_block_scale', block: block.id, scale: Number(v) / 100 })}
    />
    <Field
      id="brot"
      type="number"
      label={t('g25.rotation')}
      value={String(block.rotation)}
      oninput={(v) =>
        onop({ kind: 'set_block_rotation', block: block.id, rotation: clampRotation(Number(v)) })}
    />
  </div>
  <Choice
    kind="switch"
    name="autoplace"
    legend={t('g25.auto_place')}
    value={block.auto_place}
    onchange={(v) => onop({ kind: 'set_auto_place', block: block.id, auto_place: !!v })}
  />
  <Choice
    kind="radio"
    name="placement"
    legend={t('g25.placement')}
    options={[
      { value: 'single', label: t('g25.placement_single') },
      { value: 'tile', label: t('g25.placement_tile') },
    ]}
    value={block.placement}
    onchange={(v) => onop({ kind: 'set_placement', block: block.id, placement: String(v) })}
  />
  {#if block.placement === 'tile'}
    {@const tile = block.tile ?? { pattern: 'diagonal', angle: -30, spacing: [0.25, 0.25], opacity: 0.2 }}
    <div class="row">
      <Field
        id="tang"
        type="number"
        label={t('g25.tile_angle')}
        value={String(tile.angle)}
        oninput={(v) =>
          onop({
            kind: 'set_tile',
            block: block.id,
            tile: { ...tile, angle: Math.max(-45, Math.min(45, Number(v))) },
          })}
      />
      <Field
        id="tsp"
        type="number"
        label={t('g25.tile_spacing')}
        value={String(Math.round(tile.spacing[0] * 100))}
        oninput={(v) =>
          onop({
            kind: 'set_tile',
            block: block.id,
            tile: { ...tile, spacing: [Number(v) / 100, Number(v) / 100] },
          })}
      />
      <Field
        id="top"
        type="number"
        label={t('g25.tile_opacity')}
        value={String(Math.round(tile.opacity * 100))}
        oninput={(v) =>
          onop({ kind: 'set_tile', block: block.id, tile: { ...tile, opacity: Number(v) / 100 } })}
      />
    </div>
  {/if}
  {#if layer}
    <h2>{layer.name}</h2>
    <Field
      id="lname"
      label={t('g25.layer_name')}
      value={layer.name}
      oninput={(v) => onop({ kind: 'rename_layer', block: block.id, layer: layer!.id, name: v })}
    />
    {#if text}
      <Field
        id="content"
        label={t('g25.text')}
        help={t('g25.placeholders_help')}
        multiline
        rows={3}
        value={text.content}
        oninput={(v) => onop({ kind: 'set_text', block: block.id, layer: layer!.id, content: v })}
      />
      <label class="sel"
        >{t('g25.font')}
        <select
          value={text.style.fonts[0]?.name ?? ''}
          onchange={(e) =>
            style({
              fonts: [{ name: (e.currentTarget as HTMLSelectElement).value }, ...text!.style.fonts.slice(1)],
            })}
        >
          {#each fonts as f (f)}<option value={f}>{f}</option>{/each}
        </select>
      </label>
      <div class="row">
        <Field
          id="fsize"
          type="number"
          label={t('g25.font_size')}
          help="0.5〜20%"
          value={String(Math.round(text.style.size_ratio * 1000) / 10)}
          oninput={(v) => style({ size_ratio: Math.max(0.005, Math.min(0.2, Number(v) / 100)) })}
        />
        <Field
          id="lh"
          type="number"
          label={t('g25.line_height')}
          value={String(text.style.line_height)}
          oninput={(v) => style({ line_height: Math.max(0.8, Math.min(3, Number(v))) })}
        />
        <Field
          id="ls"
          type="number"
          label={t('g25.letter_spacing')}
          value={String(Math.round(text.style.letter_spacing * 100))}
          oninput={(v) => style({ letter_spacing: Math.max(-0.1, Math.min(0.5, Number(v) / 100)) })}
        />
      </div>
      <Choice
        kind="radio"
        name="color"
        legend={t('g25.color')}
        options={[
          { value: 'auto', label: t('color.auto') },
          { value: 'white', label: t('color.white') },
          { value: 'black', label: t('color.black') },
          { value: 'custom', label: t('color.custom') },
          { value: 'pick', label: t('color.pick') },
        ]}
        value={colorMode}
        onchange={setColorMode}
      />
      {#if colorMode === 'custom' || text.style.color !== 'Auto'}
        <div class="row">
          <label
            >{t('color.hex')}
            <input
              type="color"
              value={text.style.color === 'Auto' ? '#ffffff' : hex(text.style.color.Fixed)}
              onchange={(e) =>
                style({ color: { Fixed: fromHex((e.currentTarget as HTMLInputElement).value) } })}
            /></label
          >
          {#each recentColors as c (c)}<button
              class="swatch"
              style={`background:${c}`}
              aria-label={`${t('color.recent')} ${c}`}
              onclick={() => style({ color: { Fixed: fromHex(c) } })}
            ></button>{/each}
        </div>
      {/if}
      <Choice
        kind="radio"
        name="align"
        legend={t('g25.align')}
        options={[
          { value: 'start', label: t('align.start') },
          { value: 'center', label: t('align.center') },
          { value: 'end', label: t('align.end') },
        ]}
        value={text.style.align}
        onchange={(v) => style({ align: String(v) })}
      />
      <Choice
        kind="radio"
        name="dir"
        legend={t('g25.direction')}
        options={[
          { value: 'horizontal', label: t('direction.horizontal') },
          { value: 'vertical', label: t('direction.vertical') },
        ]}
        value={text.style.direction}
        onchange={(v) => style({ direction: String(v) })}
      />
      <Field
        id="trot"
        type="number"
        label={t('g25.rotation')}
        help="−180〜180"
        value={String(text.style.rotation)}
        oninput={(v) => style({ rotation: clampRotation(Number(v)) })}
      />
      <Choice
        kind="switch"
        name="outline"
        legend={t('g25.outline')}
        value={!!text.style.outline}
        onchange={(v) => style({ outline: v ? { width: 0.06, color: null } : null })}
      />
      {#if text.style.outline}
        <Field
          id="ow"
          type="number"
          label={t('g25.outline_width')}
          help="0〜30%"
          value={String(Math.round(text.style.outline.width * 100))}
          oninput={(v) =>
            style({
              outline: { ...text!.style.outline!, width: Math.max(0, Math.min(0.3, Number(v) / 100)) },
            })}
        />
      {/if}
      <Choice
        kind="switch"
        name="shadow"
        legend={t('g25.shadow')}
        value={!!text.style.shadow}
        onchange={(v) =>
          style({
            shadow: v
              ? { angle: 135, distance: 0.05, blur: 0.05, color: { r: 0, g: 0, b: 0 }, opacity: 0.5 }
              : null,
          })}
      />
      <Choice
        kind="switch"
        name="plate"
        legend={t('g25.plate')}
        value={!!text.style.plate}
        onchange={(v) =>
          style({
            plate: v ? { color: { r: 0, g: 0, b: 0 }, opacity: 0.4, radius: 0.2, padding: 0.3 } : null,
          })}
      />
      <Field
        id="lop"
        type="number"
        label={t('g25.opacity')}
        value={String(Math.round(layer.opacity * 100))}
        oninput={(v) =>
          onop({
            kind: 'set_layer_opacity',
            block: block.id,
            layer: layer!.id,
            opacity: Math.max(0, Math.min(1, Number(v) / 100)),
          })}
      />
    {:else if layer.kind === 'image'}
      <p class="note">{t('g25.image_asset', { asset: layer.asset.slice(0, 12) })}</p>
      <Field
        id="iw"
        type="number"
        label={t('g25.image_width')}
        value={String(Math.round(layer.width * 1000) / 10)}
        oninput={(v) =>
          onop({ kind: 'set_image_width', block: block.id, layer: layer!.id, width: Number(v) / 100 })}
      />
      <Choice
        kind="radio"
        name="recolor"
        legend={t('g25.recolor')}
        options={[
          { value: 'none', label: t('recolor.none') },
          { value: 'white', label: t('color.white') },
          { value: 'black', label: t('color.black') },
          { value: 'auto', label: t('color.auto') },
        ]}
        value={typeof layer.recolor === 'string' ? layer.recolor : 'none'}
        onchange={(v) => onop({ kind: 'set_recolor', block: block.id, layer: layer!.id, recolor: String(v) })}
      />
      <p class="note">{t('g25.image_material_note')}</p>
    {/if}
  {/if}
</div>

<style>
  .inspector {
    overflow: auto;
  }
  .sel {
    display: flex;
    flex-direction: column;
    margin-bottom: var(--sp-2);
    font-weight: 700;
  }
  select {
    font: inherit;
    min-height: var(--target);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
    color: var(--c-text);
  }
  .swatch {
    width: 32px;
    height: 32px;
    border-radius: 50%;
    border: 2px solid var(--c-border);
    cursor: pointer;
  }
  input[type='color'] {
    width: var(--target);
    height: var(--target);
  }
</style>
