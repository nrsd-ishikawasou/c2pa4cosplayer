<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-09 の右の手直しの道具（第10章 3.3 の G-09 の右「まとまりの位置の候補・大きさ・回転、層の表示・色、その写真だけの
  // 層を加える」、3.5 G-09「選んだ写真の拡大と手直しの道具」、第4章 12.1 の4。ui の段1設計 決め53、段2設計 項6）。
  // 位置の候補は第4章 7.2 の3「9点の基準点に既定の余白を足した位置」。文字・フォント・その写真だけの層の中身は
  // 「可視署名を直す」で G-25 へ。操作は写真の範囲（作業の、その写真）に当たる。
  import { t } from '$lib/t.svelte';
  import { ANCHORS } from '$lib/anchors';
  import { clampRotation } from '$lib/geometry';
  import { defaultTextStyle } from '$lib/editorDefaults';
  import type { T } from '$lib/bindings';
  type Template = T.core_work.model.Template;
  type Anchor = T.core_render.style.Anchor;
  type EditOp = T.core_work.editor.EditOp_Deserialize;
  let {
    doc,
    readonly = false,
    onop,
  }: {
    /** 写真の手直しを当てた文書（`edit_document` の作業の写真の範囲）。 */
    doc: Template;
    readonly?: boolean;
    onop: (op: EditOp) => Promise<void>;
  } = $props();

  function addPhotoLayer(block: string) {
    void onop({
      kind: 'add_layer',
      block,
      layer: {
        id: crypto.randomUUID(),
        name: t('g09.photo_layer'),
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
    } as unknown as EditOp);
  }
</script>

<div class="tools" data-testid="g09-photo-tools">
  {#each doc.blocks as b (b.id)}
    <fieldset disabled={readonly}>
      <legend>{b.name || t('g25.block')}</legend>
      <div class="anchors" role="group" aria-label={t('g09.anchor')}>
        {#each ANCHORS as a (a)}<button
            class="anchor"
            class:on={b.anchor === a}
            aria-pressed={b.anchor === a}
            aria-label={t(`anchor.${a}`)}
            data-testid={`g09-anchor-${b.id}-${a}`}
            onclick={() =>
              onop({
                kind: 'set_block_position',
                block: b.id,
                anchor: a as Anchor,
                inset: [b.inset[0], b.inset[1]],
              })}
          ></button>{/each}
      </div>
      <label
        >{t('g25.scale')}
        <input
          type="range"
          min="0.2"
          max="3"
          step="0.05"
          value={b.scale ?? 1}
          onchange={(e) =>
            onop({
              kind: 'set_block_scale',
              block: b.id,
              scale: Number((e.currentTarget as HTMLInputElement).value),
            })}
        /></label
      >
      <label
        >{t('g25.rotation')}
        <input
          type="number"
          min="-180"
          max="180"
          value={b.rotation ?? 0}
          onchange={(e) =>
            onop({
              kind: 'set_block_rotation',
              block: b.id,
              rotation: clampRotation(Number((e.currentTarget as HTMLInputElement).value)),
            })}
        /></label
      >
      <ul class="layers">
        {#each b.layers as l (l.id)}
          <li>
            <label
              ><input
                type="checkbox"
                checked={l.visible}
                onchange={(e) =>
                  onop({
                    kind: 'set_layer_visible',
                    layer: l.id,
                    visible: (e.currentTarget as HTMLInputElement).checked,
                  })}
              />
              {l.name}</label
            >
            <select
              aria-label={`${t('g09.color')} ${l.name}`}
              onchange={(e) => {
                const v = (e.currentTarget as HTMLSelectElement).value;
                if (v) void onop({ kind: 'set_layer_color', layer: l.id, color: v });
              }}
            >
              <option value="">—</option>
              <option value="auto">{t('color.auto')}</option>
              <option value="#ffffff">{t('color.white')}</option>
              <option value="#000000">{t('color.black')}</option>
            </select>
          </li>
        {/each}
      </ul>
      <button class="add" data-testid={`g09-add-photo-layer-${b.id}`} onclick={() => addPhotoLayer(b.id)}
        >{t('g09.add_photo_layer')}</button
      >
    </fieldset>
  {/each}
</div>

<style>
  .tools {
    display: grid;
    gap: var(--sp-2);
  }
  fieldset {
    border: 1px solid var(--c-border);
    border-radius: var(--radius-sm);
    padding: var(--sp-2);
  }
  .anchors {
    display: grid;
    grid-template-columns: repeat(3, var(--target));
    gap: var(--sp-1);
  }
  .anchor {
    width: var(--target);
    height: var(--target);
    border: 2px solid var(--c-border);
    border-radius: var(--radius-sm);
    background: var(--c-surface);
  }
  .anchor.on {
    background: var(--c-primary);
  }
  .layers {
    list-style: none;
    padding: 0;
  }
  .layers li {
    display: flex;
    gap: var(--sp-2);
    align-items: center;
    min-height: var(--target);
  }
  .add {
    min-height: var(--target);
  }
  /* 入力を包むラベルと色の選びは的の大きさ44（第10章 2.7。e2e の測りで 24・31 の高さだった。ui の段1設計 決め187） */
  label {
    display: flex;
    align-items: center;
    gap: var(--sp-2);
    min-height: var(--target);
  }
  select {
    min-height: var(--target);
  }
</style>
