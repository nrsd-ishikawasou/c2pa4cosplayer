<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<!-- 失敗の表示（番号と文。app-operator の段2設計 項8）。 -->
<script lang="ts">
  import type { OpFailure } from '../lib/runtime';
  import { failureText } from '../lib/text';

  let { failure }: { failure: OpFailure | null } = $props();
</script>

{#if failure}
  <p class="failure" role="alert" data-testid="failure">
    {failureText(failure.number)}（{failure.number}）
  </p>
{/if}

<style>
  .failure {
    color: #8a1c1c;
    border-left: 4px solid #8a1c1c;
    padding: 0.25rem 0.5rem;
  }
</style>
