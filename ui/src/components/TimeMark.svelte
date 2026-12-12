<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->
<script lang="ts">
  // 記録の時刻の印（第1章 10.7）：時刻証明の時刻に「確認済み」、時刻証明の保留の間の推定の時刻に「推定」、時計が変わった
  // 後の記録に「時計が変わった」。端末の時計だけの時刻には付けない（ui の段1設計 決め112）。説明は title に置く。
  import { t } from '$lib/t.svelte';
  let { kind }: { kind: 'verified' | 'estimated' | 'jumped' } = $props();
</script>

<span class={`time-mark ${kind}`} title={t(`time_mark.${kind}_help`)} data-testid={`time-mark-${kind}`}
  >{t(`time_mark.${kind}`)}</span
>

<style>
  .time-mark {
    display: inline-block;
    margin-inline-start: var(--sp-1);
    padding: 0 var(--sp-1);
    border: 1px solid currentColor;
    border-radius: var(--radius-sm);
    font-size: var(--fs-note);
    white-space: nowrap;
  }
  .verified {
    color: var(--c-success);
  }
  .estimated {
    color: var(--c-muted);
  }
  .jumped {
    color: var(--c-warn);
  }
</style>
