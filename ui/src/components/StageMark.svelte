<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
SPDX-License-Identifier: Apache-2.0
-->
<script module lang="ts">
  // 段階・状況の印（第10章 2.3「照合の段階、事件の状況…は段階ごとに形の違う印と文字で示す（印の形は担当開発者が決め、
  // 画面の凡例に意味を書く）」、3.5 の G-12 の原本の印）。今の形は仮（assets/placeholders.txt。担当開発者が描いたら
  // 置き換える）。族の中で形を重ねない。字が意味を持つので印は飾り。ui の段1設計 決め182。
  export type Family = 'match' | 'status' | 'original';
  export const MARKS: Record<Family, Record<string, string>> = {
    // 照合の段階（第6章 4.1）
    match: {
      watermark: 'M12 3l2.6 5.6 6.1.7-4.5 4.2 1.2 6L12 16.6l-5.4 2.9 1.2-6-4.5-4.2 6.1-.7z',
      pdq_near: 'M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0z',
      pdq_similar: 'M12 4l9 16H3z',
      iscc: 'M12 3l9 9-9 9-9-9z',
      other_owner: 'M7 4h10l5 8-5 8H7l-5-8z',
      unconfirmed: 'M6 6l12 12M18 6L6 18',
    },
    // 事件の状況（第6章 6.1）
    status: {
      registered: 'M5 5h14v14H5z',
      filed: 'M4 12h14M13 6l6 6-6 6',
      response: 'M4 5h16v10H9l-5 4z',
      removed: 'M4 12l5 5L20 6',
      reposted: 'M12 3l10 18H2zM12 10v4M12 17v.5',
      checked: 'M4 10a6 6 0 1 0 12 0a6 6 0 1 0-12 0zM14.5 14.5L20 20',
      timestamped: 'M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0zM12 7v5l3 2',
      withdrawn: 'M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0zM8 12h8',
    },
    // 原本の確かめの結果（第2章 4.2）
    original: {
      missing: 'M5 9V5h4M15 5h4v4M19 15v4h-4M9 19H5v-4',
      changed: 'M12 4l9 16H3zM9 15c1-1 2-1 3 0s2 1 3 0',
      unreadable: 'M5 5h14v14H5zM9 9l6 6M15 9l-6 6',
    },
  };
</script>

<script lang="ts">
  let { family, stage }: { family: Family; stage: string } = $props();
</script>

<svg
  class="mark"
  viewBox="0 0 24 24"
  width="16"
  height="16"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
  aria-hidden="true"
  data-stage={`${family}.${stage}`}
>
  <path d={MARKS[family][stage] ?? ''} />
</svg>

<style>
  .mark {
    vertical-align: middle;
    flex: none;
  }
</style>
