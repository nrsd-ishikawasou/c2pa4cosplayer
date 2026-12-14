<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 選んだ要素の設定（第4章 3.2・7.1・7.4、第10章 G-25 右）。数で入れる欄（第4章 9.1）。
  import { t } from '$lib/t.svelte';
  import { store } from '$lib/store.svelte';
  import { formatNumberRange } from '$lib/format';
  import { clampRotation } from '$lib/geometry';
  import { ANCHORS } from '$lib/anchors';
  import type { T } from '$lib/bindings';
  type Block = T.core_render.snapshot.Block_Deserialize;
  type Layer = T.core_render.snapshot.Layer;
  type Anchor = T.core_render.style.Anchor;
  type Placement = T.core_render.style.Placement;
  type Align = T.core_render.style.Align;
  type Direction = T.core_render.style.Direction;
  type Pattern = T.core_render.style.Pattern;
  type Color = string;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  import Choice from '$components/Choice.svelte';
  import Field from '$components/Field.svelte';
  type FontInfo = T.app_client.commands.editor.FontInfo;
  type InsertValue = T.app_client.commands.editor.InsertValue;
  type TextStyle = T.core_render.style.TextStyle;
  let {
    block,
    layer,
    fonts,
    inserts = [],
    templateColors = [],
    photoOnly = false,
    recentColors,
    sessionMode = null,
    onop,
    onpickColor,
    onusedcolor,
    oncopystyle,
    onpastestyle,
  }: {
    block: Block;
    layer: Layer | null;
    /** 読み込んだフォント（決め60・61。同梱でない物は SHA-256 を付けて送る）。 */
    fonts: FontInfo[];
    /** 差し込みの名と今の値（第4章 3.1）。 */
    inserts?: InsertValue[];
    /** テンプレートの色（第10章 3.5 G-25 の色の選び方）。 */
    templateColors?: string[];
    /** 選んだ層がその写真だけの層か。 */
    photoOnly?: boolean;
    recentColors: string[];
    /** 作業を直す状態：この作業のすべての写真／この写真だけ。 */
    sessionMode?: 'all' | 'photo' | null;
    onop: (op: EditOp | { kind: 'set_edit_scope'; scope: string }) => Promise<void>;
    /** 写真から拾う（次に Canvas を押した点の色。中心が元の写真から sRGB で拾う。決め61）。 */
    onpickColor?: () => Promise<Color | null>;
    /** 自動でない色を当てた（最近使った色。決め63 の(a)）。 */
    onusedcolor?: (c: Color) => void;
    oncopystyle?: (s: TextStyle) => void;
    onpastestyle?: () => void;
  } = $props();
  /** 文字の欄の焦点の位置（差し込みを入れる所）。欄を離れる時に覚える。 */
  let caret = $state<number | null>(null);
  let scope = $state<string>(sessionMode ?? 'all');
  /** 写真の範囲：まとまりは位置・大きさ・回転だけ、テンプレートの層は色だけ（`SetLayerColor`）。中心の
   *  `apply_to_photo` は他を INP-015 で断る（ui の段2設計 項10・UG14・UG15）。その写真だけの層は全部を直せる。 */
  const photoScope = $derived(sessionMode === 'photo');
  const lockLayer = $derived(photoScope && !photoOnly);
  async function photoColor(v: string | string[] | boolean) {
    if (!layer) return;
    const m = String(v);
    let color: string | null =
      m === 'auto' ? 'auto' : m === 'white' ? '#ffffff' : m === 'black' ? '#000000' : null;
    if (m === 'pick' && onpickColor) color = await onpickColor();
    if (!color) return;
    await onop({ kind: 'set_layer_color', layer: layer.id, color });
    if (color.startsWith('#')) onusedcolor?.(color);
  }
  const hex = (c: Color | null | undefined) => c ?? '#ffffff';
  const fromHex = (h: string): Color => h;
  const text = $derived(layer && layer.kind === 'text' ? layer : null);
  /** 主のフォントが持つ太さの幅（可変のフォントだけ。固定の物は無し。第4章 3.2 の表の「太さ」。決め123）。 */
  const primaryWeights = $derived(
    fonts.find((f) => f.family === text?.style.fonts[0]?.name)?.weights ?? null,
  );
  /** 太さの選び肢：最小を100に切り上げた値から最大まで100ごと。 */
  const weightSteps = $derived.by(() => {
    const w = primaryWeights;
    if (!w) return [] as number[];
    const out: number[] = [];
    for (let v = Math.ceil(w[0] / 100) * 100; v <= w[2]; v += 100) out.push(v);
    return out;
  });
  const colorMode = $derived(
    text
      ? text.style.color === 'auto'
        ? 'auto'
        : text.style.color === '#ffffff'
          ? 'white'
          : text.style.color === '#000000'
            ? 'black'
            : 'custom'
      : 'auto',
  );

  async function style(patch: Partial<T.core_render.style.TextStyle_Deserialize>) {
    if (!layer || !text) return;
    await onop({
      kind: 'set_style',
      layer: layer.id,
      style: { ...text.style, ...patch },
    });
    if (typeof patch.color === 'string' && patch.color.startsWith('#')) onusedcolor?.(patch.color);
  }
  /** フォントの選び（同梱でないフォントは名前と SHA-256 で指す。第4章 6.4。決め60）。 */
  function chooseFont(family: string) {
    if (!text) return;
    const f = fonts.find((x) => x.family === family);
    const ref = f && !f.bundled ? { name: family, sha256: f.sha256 } : { name: family };
    void style({ fonts: [ref, ...text.style.fonts.slice(1)] });
  }
  /** 差し込みの名を文字の欄の焦点の位置に入れる（第4章 3.1・8.4。決め61）。 */
  function insertName(name: string) {
    if (!layer || !text) return;
    const c = text.content;
    const at = caret ?? c.length;
    const next = `${c.slice(0, at)}{${name}}${c.slice(at)}`;
    caret = at + name.length + 2;
    void onop({ kind: 'set_text', layer: layer.id, content: next });
  }
  async function setColorMode(v: string | string[] | boolean) {
    const m = String(v);
    if (m === 'auto') await style({ color: 'auto' });
    else if (m === 'white') await style({ color: '#ffffff' });
    else if (m === 'black') await style({ color: '#000000' });
    else if (m === 'pick' && onpickColor) {
      const c = await onpickColor();
      if (c) await style({ color: c });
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
    disabled={photoScope}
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
          anchor: (e.currentTarget as HTMLSelectElement).value as Anchor,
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
      value={String(Math.round((block.scale ?? 1) * 100))}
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
  <fieldset class="plain" disabled={photoScope}>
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
      onchange={(v) =>
        onop({
          kind: 'set_placement',
          block: block.id,
          placement: String(v) as Placement,
          tile: block.tile ?? null,
        })}
    />
    {#if block.placement === 'tile'}
      {@const tile = block.tile ?? { pattern: 'diagonal', angle: -30, spacing: [0.25, 0.25], opacity: 0.2 }}
      {@const setTile = (patch: Partial<typeof tile>) =>
        onop({
          kind: 'set_placement',
          block: block.id,
          placement: block.placement,
          tile: { ...tile, ...patch },
        })}
      {@const clamp = (v: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, v))}
      <!-- 並べ方・横と縦の間隔・範囲（第4章 7.4 の表。中心は範囲の外を断る。決め124） -->
      <Choice
        kind="radio"
        name="tpat"
        testid="g25-tile-pattern"
        legend={t('g25.tile_pattern')}
        options={[
          { value: 'grid', label: t('g25.tile_grid') },
          { value: 'diagonal', label: t('g25.tile_diagonal') },
        ]}
        value={tile.pattern}
        onchange={(v) => setTile({ pattern: String(v) as Pattern })}
      />
      <div class="row">
        <Field
          id="tang"
          type="number"
          label={t('g25.tile_angle')}
          value={String(tile.angle)}
          oninput={(v) =>
            onop({
              kind: 'set_placement',
              block: block.id,
              placement: block.placement,
              tile: { ...tile, angle: Math.max(-45, Math.min(45, Number(v))) },
            })}
        />
        <Field
          id="tsx"
          type="number"
          label={t('g25.tile_spacing_x')}
          help={formatNumberRange(store.lang, 0.1, 0.6, { style: 'percent' })}
          value={String(Math.round(tile.spacing[0] * 100))}
          oninput={(v) => setTile({ spacing: [clamp(Number(v) / 100, 0.1, 0.6), tile.spacing[1]] })}
        />
        <Field
          id="tsy"
          type="number"
          label={t('g25.tile_spacing_y')}
          help={formatNumberRange(store.lang, 0.1, 0.6, { style: 'percent' })}
          value={String(Math.round(tile.spacing[1] * 100))}
          oninput={(v) => setTile({ spacing: [tile.spacing[0], clamp(Number(v) / 100, 0.1, 0.6)] })}
        />
        <Field
          id="top"
          type="number"
          label={t('g25.tile_opacity')}
          help={formatNumberRange(store.lang, 0.1, 1, { style: 'percent' })}
          value={String(Math.round(tile.opacity * 100))}
          oninput={(v) => setTile({ opacity: clamp(Number(v) / 100, 0.1, 1) })}
        />
      </div>
    {/if}
  </fieldset>
  {#if layer && lockLayer}
    <!-- 写真の範囲のテンプレートの層：写真ごとには色だけ（表示は層の一覧） -->
    <h2>{layer.name}</h2>
    <p class="note" data-testid="g25-template-layer-note">{t('g25.template_layer_photo')}</p>
    <Choice
      kind="radio"
      name="pcolor"
      legend={t('g25.color')}
      options={[
        { value: 'auto', label: t('color.auto') },
        { value: 'white', label: t('color.white') },
        { value: 'black', label: t('color.black') },
        ...(onpickColor ? [{ value: 'pick', label: t('color.pick') }] : []),
      ]}
      value={colorMode}
      onchange={photoColor}
    />
  {:else if layer}
    <h2>{layer.name}</h2>
    <Field
      id="lname"
      label={t('g25.layer_name')}
      value={layer.name}
      oninput={(v) => onop({ kind: 'rename_layer', layer: layer!.id, name: v })}
    />
    {#if text}
      <div
        onfocusout={(e) => {
          const el = e.target as HTMLTextAreaElement | null;
          if (el && typeof el.selectionStart === 'number') caret = el.selectionStart;
        }}
      >
        <Field
          id="content"
          label={t('g25.text')}
          help={t('g25.placeholders_help')}
          multiline
          rows={3}
          value={text.content}
          oninput={(v) => onop({ kind: 'set_text', layer: layer!.id, content: v })}
        />
      </div>
      {#if inserts.length}
        <div class="row inserts" role="group" aria-label={t('g25.inserts')}>
          {#each inserts as i (i.name)}<button
              class="chip"
              data-testid={`g25-insert-${i.name}`}
              title={i.value ?? t('g25.insert_empty')}
              onclick={() => insertName(i.name)}>{`{${i.name}}`}</button
            >{/each}
        </div>
      {/if}
      <label class="sel"
        >{t('g25.font')}
        <select
          value={text.style.fonts[0]?.name ?? ''}
          onchange={(e) => chooseFont((e.currentTarget as HTMLSelectElement).value)}
        >
          {#each fonts as f (f.sha256)}<option value={f.family}>{f.family}</option>{/each}
        </select>
      </label>
      {#if weightSteps.length}
        <label class="sel"
          >{t('g25.weight')}
          <select
            data-testid="g25-weight"
            value={text.style.weight === null || text.style.weight === undefined
              ? ''
              : String(text.style.weight)}
            onchange={(e) => {
              const v = (e.currentTarget as HTMLSelectElement).value;
              void style({ weight: v === '' ? null : Number(v) });
            }}
          >
            <option value="">{t('g25.weight_default')}</option>
            {#each weightSteps as w (w)}<option value={String(w)}>{w}</option>{/each}
          </select>
        </label>
      {/if}
      <div class="row">
        <button class="chip" data-testid="g25-copy-style" onclick={() => oncopystyle?.(text!.style)}
          >{t('g25.copy_style')}</button
        >
        <button class="chip" data-testid="g25-paste-style" onclick={() => onpastestyle?.()}
          >{t('g25.paste_style')}</button
        >
      </div>
      <div class="row">
        <Field
          id="fsize"
          type="number"
          label={t('g25.font_size')}
          help={formatNumberRange(store.lang, 0.005, 0.2, { style: 'percent', maximumFractionDigits: 1 })}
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
      {#if colorMode === 'custom' || text.style.color !== 'auto'}
        <div class="row">
          <label
            >{t('color.hex')}
            <input
              type="color"
              value={text.style.color === 'auto' ? '#ffffff' : hex(text.style.color)}
              onchange={(e) => style({ color: fromHex((e.currentTarget as HTMLInputElement).value) })}
            /></label
          >
          {#each recentColors as c (c)}<button
              class="swatch"
              style={`background:${c}`}
              aria-label={`${t('color.recent')} ${c}`}
              onclick={() => style({ color: fromHex(c) })}
            ></button>{/each}
        </div>
        {#if templateColors.length}
          <div class="row" role="group" aria-label={t('color.template')}>
            {#each templateColors as c (c)}<button
                class="swatch"
                style={`background:${c}`}
                aria-label={`${t('color.template')} ${c}`}
                onclick={() => style({ color: fromHex(c) })}
              ></button>{/each}
          </div>
        {/if}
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
        onchange={(v) => style({ align: String(v) as Align })}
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
        onchange={(v) => style({ direction: String(v) as Direction })}
      />
      {#if text.style.direction === 'vertical'}
        <!-- 2桁までの数字を1文字の枠に横に並べる（第4章 3.3。決め123） -->
        <Choice
          kind="switch"
          name="tcy"
          testid="g25-tcy"
          legend={t('g25.tcy')}
          value={!!text.style.tcy}
          onchange={(v) => style({ tcy: !!v })}
        />
      {/if}
      <Field
        id="trot"
        type="number"
        label={t('g25.rotation')}
        help={formatNumberRange(store.lang, -180, 180)}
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
          help={formatNumberRange(store.lang, 0, 0.3, { style: 'percent' })}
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
            shadow: v ? { angle: 135, distance: 0.05, blur: 0.05, color: '#000000', opacity: 0.5 } : null,
          })}
      />
      <Choice
        kind="switch"
        name="plate"
        legend={t('g25.plate')}
        value={!!text.style.plate}
        onchange={(v) =>
          style({
            plate: v ? { color: '#000000', opacity: 0.4, radius: 0.2, padding: 0.3 } : null,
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
          onop({
            kind: 'set_image_layer',
            layer: layer!.id,
            width: Number(v) / 100,
            recolor: layer!.kind === 'image' ? (layer!.recolor ?? 'none') : 'none',
          })}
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
        onchange={(v) =>
          onop({
            kind: 'set_image_layer',
            layer: layer!.id,
            width: layer!.kind === 'image' ? (layer!.width ?? 0.2) : 0.2,
            recolor: String(v) as T.core_render.style.Recolor,
          })}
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
  .plain {
    border: 0;
    padding: 0;
    margin: 0;
    min-inline-size: 0;
  }
  .chip {
    min-height: var(--target);
    padding: 0 var(--sp-2);
    border: 1px solid var(--c-border);
    border-radius: 999px;
    background: var(--c-surface);
    color: var(--c-text);
    font: inherit;
    cursor: pointer;
  }
  .swatch {
    /* 押せる的は44×44（第10章 2.7。ui の段1設計 決め186） */
    width: var(--target);
    height: var(--target);
    border-radius: 50%;
    border: 2px solid var(--c-border);
    cursor: pointer;
  }
  input[type='color'] {
    width: var(--target);
    height: var(--target);
  }
</style>
