<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 照合の一致を原本の SHA-256 の束ごとに1行で示す（第6章 4.1。ui の決め77）。G-13・G-14・G-16 が使う。識別番号だけを
  // 英語の印にする（行の中の日本語の字句まで英語の印にしない。WCAG 3.1.2）。鍵は番号（同じ値が並んでも止まらない）。
  import type { T } from '$lib/bindings';
  import { sep, t } from '$lib/t.svelte';
  import { groupRows } from '$lib/match';
  import StageMark from './StageMark.svelte';
  let {
    groups,
    refs,
    distance = false,
  }: {
    groups: T.core_case.matcher.Group[] | undefined;
    refs: T.core_case.model.WorkRef[] | undefined;
    /** PDQ の距離も添える（G-14）。 */
    distance?: boolean;
  } = $props();
  const rows = $derived(groupRows(groups, refs));
</script>

<ul>
  {#each rows as g, i (i)}<li data-testid="match-group">
      <span lang="en">{g.ref.work_id}</span>{#if g.ref.stream}{t('match.kind', {
          kind: t(`g08.purpose_${g.ref.stream}`),
        })}{/if}
      {sep()}
      <StageMark family="match" stage={g.ref.level} />
      {t(`match_level.${g.ref.level}`)}{#if distance && g.ref.pdq_distance != null}
        {sep()} {t('g14.pdq_distance', { d: g.ref.pdq_distance })}{/if}{#if g.others > 0}
        {sep()} {t('match.others', { n: g.others })}{/if}
    </li>{/each}
</ul>
