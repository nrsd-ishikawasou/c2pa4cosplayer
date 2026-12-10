<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 名前を入れる窓（第10章 2.6 の確かめの窓と同じ形。ui の段1設計 決め58）。釦は操作の名前。Enter は前後の空白を
  // 除いて空でない時だけ決め、Esc はやめる。`window.prompt` を使わない（macOS の WKWebView では出ない）。
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Field from './Field.svelte';

  let {
    open,
    title,
    label,
    value = '',
    okLabel,
    testid = 'text-dialog',
    onchoose,
  }: {
    open: boolean;
    title: string;
    label: string;
    value?: string;
    okLabel: string;
    testid?: string;
    onchoose: (value: string | null) => void;
  } = $props();

  let text = $state('');
  $effect(() => {
    if (open) text = value;
  });
  const ok = $derived(text.trim().length > 0);

  function choose(v: string | null) {
    if (v === 'ok') {
      if (!ok) return;
      onchoose(text.trim());
    } else onchoose(null);
  }
  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.isComposing) {
      e.preventDefault();
      choose('ok');
    }
  }
</script>

<ConfirmDialog {open} {title} actions={[{ value: 'ok', label: okLabel, enabled: ok }]} onchoose={choose}>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div {onkeydown}>
    <Field id={`${testid}-field`} testid={`${testid}-field`} {label} bind:value={text} />
  </div>
</ConfirmDialog>
