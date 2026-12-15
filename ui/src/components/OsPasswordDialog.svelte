<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // AUT-016：OS の利用者のパスワードで確かめ、通れば命令の包み（runtime.ts）が同じ命令をやり直す（段1設計 決め30、
  // app-client の段1設計 決め35）。パスワードは窓を閉じたら消す（store にも記録にも置かない）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError, setPasswordPrompt } from '$lib/runtime';
  import { t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Field from './Field.svelte';

  let password = $state('');
  let error = $state<string | null>(null);
  let busy = $state(false);
  let resolveWith = $state<((ok: boolean) => void) | null>(null);

  onMount(() => {
    setPasswordPrompt(
      () =>
        new Promise<boolean>((resolve) => {
          password = '';
          error = null;
          resolveWith = resolve;
        }),
    );
    return () => setPasswordPrompt(null);
  });

  async function choose(v: string | null) {
    const resolve = resolveWith;
    if (!resolve || busy) return;
    if (v !== 'verify') {
      password = '';
      error = null;
      resolveWith = null;
      resolve(false);
      return;
    }
    busy = true;
    try {
      await commands.verify_os_password(password);
      password = '';
      error = null;
      resolveWith = null;
      resolve(true);
    } catch (e) {
      password = '';
      error = e instanceof AppError ? e.number : 'AUT-000';
    } finally {
      busy = false;
    }
  }
</script>

<ConfirmDialog
  open={resolveWith !== null}
  title={t('dialog.os_password.title')}
  body={t('dialog.os_password.body')}
  actions={[{ value: 'verify', label: t('dialog.os_password.ok'), enabled: password.length > 0 && !busy }]}
  onchoose={choose}
>
  <Field
    id="os-password"
    testid="os-password"
    type="password"
    autocomplete="current-password"
    label={t('dialog.os_password.field')}
    bind:value={password}
    error={error ? t(`err.${error}.what`) : null}
  />
  {#if busy}<p use:announce>{t('dialog.os_password.checking')}</p>{/if}
</ConfirmDialog>
