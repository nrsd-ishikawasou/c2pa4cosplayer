<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // まとまりと層の一覧（第4章 4.2・4.3、第10章 G-25 左）。上ほど手前。並べ替えはポインターのイベント（DD-10-5）。
  import { sep, t } from '$lib/t.svelte';
  import type { T } from '$lib/bindings';
  import { defaultTextStyle } from '$lib/editorDefaults';
  type Block = T.core_render.snapshot.Block;
  type Layer = T.core_render.snapshot.Layer;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  import Button from '$components/Button.svelte';
  import Icon from '$components/Icon.svelte';
  let {
    blocks,
    selectedBlock,
    selectedLayer,
    onselect,
    onop,
    onaddimage,
  }: {
    blocks: Block[];
    selectedBlock: string | null;
    selectedLayer: string | null;
    onselect: (block: string, layer: string | null) => void;
    onop: (op: EditOp) => Promise<void>;
    onaddimage: (block: string) => Promise<void>;
  } = $props();
  let dragging: { block: string; layer: string } | null = null;
  let over = $state<string | null>(null);

  function startDrag(e: PointerEvent, b: Block, l: Layer) {
    dragging = { block: b.id, layer: l.id };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }
  function overLayer(l: Layer) {
    if (dragging) over = l.id;
  }
  async function endDrag(b: Block) {
    if (!dragging || !over || dragging.block !== b.id || over === dragging.layer) {
      dragging = null;
      over = null;
      return;
    }
    const ids = b.layers.map((l) => l.id);
    const from = ids.indexOf(dragging.layer);
    const to = ids.indexOf(over);
    await onop({ kind: 'reorder_layer', block: b.id, from, to });
    dragging = null;
    over = null;
  }
  async function moveKey(e: KeyboardEvent, b: Block, l: Layer) {
    if (!(e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown'))) return;
    e.preventDefault();
    const ids = b.layers.map((x) => x.id);
    const i = ids.indexOf(l.id);
    const j = e.key === 'ArrowUp' ? i - 1 : i + 1;
    if (j < 0 || j >= ids.length) return;
    await onop({ kind: 'reorder_layer', block: b.id, from: i, to: j });
  }
</script>

<div class="layers">
  <div class="row">
    <h2 class="grow">{t('g25.blocks')}</h2>
    <Button
      ariaLabel={t('g25.add_block')}
      disabled={blocks.length >= 4}
      onclick={() =>
        onop({
          kind: 'add_block',
          block: {
            id: crypto.randomUUID(),
            name: t('g25.new_block', { n: blocks.length + 1 }),
            anchor: 'bottom-right',
            inset: [0.03, 0.03],
            rotation: 0,
            auto_place: true,
            placement: 'single',
            layers: [],
            scale: 1,
          },
        })}><Icon name="plus" /></Button
    >
  </div>
  <p class="note">{t('g25.layer_order_help')}</p>
  {#each blocks as b (b.id)}
    <div class="block" class:sel={selectedBlock === b.id}>
      <button
        class="bname"
        data-testid="g25-block-select"
        onclick={() => onselect(b.id, null)}
        aria-pressed={selectedBlock === b.id && selectedLayer === null}
        >{b.name}
        <span class="note"
          >{t(`anchor.${b.anchor}`)}{b.auto_place ? '' : ` ${sep()} ${t('g25.fixed_position')}`}</span
        ></button
      >
      <ul role="list">
        {#each b.layers as l (l.id)}
          <li class:over={over === l.id} onpointerover={() => overLayer(l)}>
            <button
              class="grip"
              aria-label={t('g25.reorder', { name: l.name })}
              onpointerdown={(e) => startDrag(e, b, l)}
              onpointerup={() => endDrag(b)}
              onkeydown={(e) => moveKey(e, b, l)}>⋮⋮</button
            >
            <button class="lname" onclick={() => onselect(b.id, l.id)} aria-pressed={selectedLayer === l.id}>
              <!-- 文字の層は鉛筆、画像の層は絵。種類は境界の型の札 kind で見る（ui の段1設計 決め257） -->
              <Icon name={l.kind === 'text' ? 'pencil' : 'works'} />
              {l.name}
            </button>
            <!-- 表示・錠・不透明度は1つの組。左の欄（260px）の1行に収まらない時は、組ごと名の下の行へ折り返す
                 （横に動かさない。第10章 2.7「再配置」。ui の段1設計 決め208） -->
            <span class="ctrl">
              <button
                class="tog"
                aria-label={l.visible ? t('g25.hide') : t('g25.show')}
                aria-pressed={l.visible}
                onclick={() => onop({ kind: 'set_layer_visible', layer: l.id, visible: !l.visible })}
                ><Icon name={l.visible ? 'eye' : 'eyeoff'} /></button
              >
              <button
                class="tog"
                aria-label={l.locked ? t('g25.unlock') : t('g25.lock')}
                aria-pressed={l.locked}
                onclick={() => onop({ kind: 'set_layer_locked', layer: l.id, locked: !l.locked })}
                ><Icon name={l.locked ? 'lock' : 'unlock'} /></button
              >
              <input
                class="opacity"
                type="range"
                min="0"
                max="100"
                value={Math.round((l.opacity ?? 1) * 100)}
                aria-label={t('g25.opacity')}
                onchange={(e) =>
                  onop({
                    kind: 'set_layer_opacity',
                    layer: l.id,
                    opacity: Number((e.currentTarget as HTMLInputElement).value) / 100,
                  })}
              />
            </span>
          </li>
        {/each}
      </ul>
      <div class="row">
        <Button
          onclick={() =>
            onop({
              kind: 'add_layer',
              block: b.id,
              layer: {
                id: crypto.randomUUID(),
                // 名は空で送り、中心が「文字の最初の10文字」を付ける（第4章 4.2。core-work の決め60）
                name: '',
                visible: true,
                locked: false,
                opacity: 1,
                offset: [0, 0],
                rotation: 0,
                kind: 'text',
                content: '{handle}',
                style: defaultTextStyle(),
                date_format: 'iso',
              },
            })}
          testid="g25-add-text">{t('g25.add_text')}</Button
        >
        <Button onclick={() => onaddimage(b.id)}>{t('g25.add_image')}</Button>
        {#if selectedLayer && b.layers.some((l) => l.id === selectedLayer)}
          {@const li = b.layers.findIndex((l) => l.id === selectedLayer)}
          <!-- ドラッグしない並べ替え（WCAG 2.5.7。第4章 4.2。決め188）：選んだ層をまとまりの中で1つずつ動かす -->
          <Button
            testid="g25-layer-up"
            disabled={li <= 0}
            onclick={() => onop({ kind: 'reorder_layer', block: b.id, from: li, to: li - 1 })}
            >{t('g25.layer_up')}</Button
          >
          <Button
            testid="g25-layer-down"
            disabled={li >= b.layers.length - 1}
            onclick={() => onop({ kind: 'reorder_layer', block: b.id, from: li, to: li + 1 })}
            >{t('g25.layer_down')}</Button
          >
          <Button onclick={() => onop({ kind: 'duplicate_layer', layer: selectedLayer })}
            >{t('common.duplicate')}</Button
          >
          <Button variant="danger" onclick={() => onop({ kind: 'remove_layer', layer: selectedLayer })}
            >{t('common.delete')}</Button
          >
        {/if}
        <Button variant="danger" onclick={() => onop({ kind: 'remove_block', block: b.id })}
          >{t('g25.remove_block')}</Button
        >
      </div>
    </div>
  {/each}
</div>

<style>
  .block {
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-2);
    margin-bottom: var(--sp-2);
  }
  .block.sel {
    border-color: var(--c-primary);
  }
  .bname,
  .lname {
    background: none;
    border: 0;
    border-left: 4px solid transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
    min-height: var(--target);
    flex: 1;
  }
  .bname {
    font-weight: 700;
    width: 100%;
  }
  /* 名は利用者が入れる。空白の無い長い名も欄の中で折り返す（横に動かさない。決め208） */
  .bname,
  .lname {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .lname {
    flex: 1 1 8em;
  }
  /* 選んだ塊・層は左の帯と太字で示す（色だけにしない。第10章 2.7 の 1.4.1。ui の段1設計 決め180） */
  .bname[aria-pressed='true'],
  .lname[aria-pressed='true'] {
    border-left-color: var(--c-primary);
    font-weight: 700;
  }
  ul {
    list-style: none;
    padding: 0;
    margin: 0;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--sp-1);
    min-height: var(--target);
  }
  .ctrl {
    display: flex;
    align-items: center;
    gap: var(--sp-1);
  }
  li.over {
    outline: 2px dashed var(--c-accent);
  }
  .grip {
    cursor: grab;
    background: none;
    border: 0;
    color: var(--c-muted);
    min-width: var(--target);
    min-height: var(--target);
    touch-action: none;
  }
  .tog {
    background: none;
    border: 0;
    color: inherit;
    min-width: var(--target);
    min-height: var(--target);
    cursor: pointer;
  }
  .tog[aria-pressed='false'] {
    color: var(--c-muted);
  }
  .opacity {
    width: 64px;
    /* 範囲の入力は箱の全体が押しを受けるので、箱を的の大きさにする（第10章 2.7。ui の段1設計 決め174 の (d)） */
    min-height: var(--target);
  }
</style>
