<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-03 署名の情報（第10章 3.5、第2章 2）。ハンドルネーム・（Linux の合言葉）・役割・告知先アカウント。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { store } from '$lib/store.svelte';
  import { paren, t } from '$lib/t.svelte';
  import { announce } from '$lib/announce.svelte';
  import type { T } from '$lib/bindings';
  type IdentityInput = T.core_identity.validator.IdentityInput;
  type Role = T.core_identity.validator.Role;
  type Validated = T.app_client.commands.identity.Validated;
  import type { ScreenProps } from './index';
  import Button from '$components/Button.svelte';
  import Choice from '$components/Choice.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  let { router }: ScreenProps = $props();
  const editing = $derived(store.appState !== 'before_first_run');
  let handle = $state('');
  let role = $state<string>('');
  let accounts = $state<string[]>(['']);
  let passphrase = $state('');
  let passphrase2 = $state('');
  let needPassphrase = $state(false);
  let validated = $state<Validated | null>(null);
  let creating = $state(false);
  let failure = $state<string | null>(null);
  let strengthError = $state<string | null>(null);
  // 鍵保管に書けない Linux の初回の選び（第2章 7.5・8 の1行目。ui の段1設計 決め110）
  let canFile = $state(false);

  function input(): IdentityInput {
    return {
      handle,
      role: (role || null) as Role | null,
      accounts: accounts.map((a) => a.trim()).filter(Boolean),
    };
  }
  function fieldError(field: string): string | null {
    const e = validated?.errors.find((x) => x.field === field);
    if (!e) return null;
    // 形の合わない主な投稿先の URL には例を添える（第2章 2.3、台帳 INP-011。ui の決め105 (d)）
    const what = t(`err.${e.number}.what`);
    return e.example ? `${what} ${t('g03.account_example', { example: e.example })}` : what;
  }
  async function validate() {
    validated = await commands.validate_identity_input(input());
  }
  async function saveDraft() {
    if (!editing) await commands.identity_draft_save(input()).catch(() => undefined);
  }
  onMount(async () => {
    needPassphrase = (await commands.keystore_status().catch(() => 'os')) === 'file_unset';
    if (editing) {
      const st = await commands.identity_status();
      handle = st.handle;
      role = st.role;
      accounts = st.accounts.length ? [...st.accounts] : [''];
    } else {
      const d = await commands.identity_draft_load();
      if (d) {
        handle = d.handle;
        role = d.role ?? '';
        accounts = d.accounts.length ? [...d.accounts] : [''];
      }
    }
  });
  async function create() {
    failure = null;
    await validate();
    if (!validated?.ok) return;
    if (needPassphrase) {
      if (passphrase !== passphrase2) {
        strengthError = t('g03.passphrase_mismatch');
        return;
      }
      try {
        const s = await commands.set_keystore_passphrase(passphrase);
        if (!s.accepted) {
          strengthError = t('g03.passphrase_weak', { seconds: s.crack_time_secs });
          return;
        }
      } catch (e) {
        strengthError = e instanceof AppError ? t(`err.${e.number}.what`) : String(e);
        return;
      }
    }
    creating = true;
    try {
      if (editing) {
        await commands.update_identity(input());
        router.back();
      } else {
        await commands.create_identity(input());
        // 中心が状態を normal に変える（identity.rs）ので起動の状態を読み直す（L4 の流れ1で露見）
        store.startup = await commands.get_startup_state();
        router.replace('G04');
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
      // 鍵保管に書けない・読めない時は、替えられるかを中心に聞く（Windows・macOS・署名の情報がある時は偽）
      if (!editing && (failure === 'AUT-001' || failure === 'AUT-002'))
        canFile = await commands.keystore_can_use_file().catch(() => false);
    } finally {
      creating = false;
    }
  }
  async function useFileKeystore() {
    try {
      await commands.use_passphrase_keystore();
      // 状態は file_unset になり、既にある合言葉の欄の道に乗る
      needPassphrase = true;
      canFile = false;
      failure = null;
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
      canFile = false;
    }
  }
</script>

<section aria-labelledby="g03-title">
  <h1 id="g03-title">{editing ? t('g03.title_edit') : t('g03.title')}</h1>
  <Field
    id="handle"
    testid="g03-handle"
    autocomplete="nickname"
    label={t('g03.handle.label')}
    help={t('g03.handle.help')}
    required
    bind:value={handle}
    error={fieldError('handle')}
    onblur={() => {
      validate();
      saveDraft();
    }}
  />
  {#if needPassphrase}
    <Field
      id="pp1"
      testid="g03-pp1"
      type="password"
      autocomplete="new-password"
      label={t('g03.passphrase.label')}
      help={t('g03.passphrase.help')}
      required
      bind:value={passphrase}
      error={strengthError}
    />
    <Field
      id="pp2"
      testid="g03-pp2"
      type="password"
      autocomplete="new-password"
      label={t('g03.passphrase2.label')}
      required
      bind:value={passphrase2}
    />
  {/if}
  <Choice
    kind="radio"
    name="role"
    testid="g03-role"
    legend={`${t('g03.role.label')}${paren(t('common.required'))}`}
    options={[
      { value: 'cosplayer', label: t('role.cosplayer') },
      { value: 'photographer', label: t('role.photographer') },
      { value: 'authorized', label: t('role.authorized') },
    ]}
    bind:value={role}
    onchange={() => {
      validate();
      saveDraft();
    }}
  />
  <p class="note">{t('g03.role.help')}</p>
  <fieldset>
    <legend>{t('g03.accounts.label')}{paren(t('common.required'))}</legend>
    <p class="note">{t('g03.accounts.help')}</p>
    {#each accounts as _a, i (i)}
      <div class="row">
        <div class="grow">
          <Field
            id={`acc-${i}`}
            type="url"
            autocomplete="url"
            label={t('g03.accounts.item', { n: i + 1 })}
            testid={`g03-account-${i + 1}`}
            bind:value={accounts[i]}
            error={fieldError(`accounts[${i}]`) ?? (i === 0 ? fieldError('accounts') : null)}
            onblur={() => {
              validate();
              saveDraft();
            }}
          />
          <!-- 知らないホストは受け付けるが確かめの一言（第2章 2.3「それ以外のホスト名は、確かめの一言を示して受け付ける」） -->
          {#if validated?.unknown_hosts?.includes(i)}<p class="note" data-testid={`g03-unknown-host-${i}`}>
              {t('g03.account_unknown_host')}
            </p>{/if}
        </div>
        <Button
          ariaLabel={t('common.remove')}
          disabled={accounts.length === 1}
          onclick={() => (accounts = accounts.filter((_, j) => j !== i))}>−</Button
        >
      </div>
    {/each}
    <Button onclick={() => (accounts = [...accounts, ''])}>{t('g03.accounts.add')}</Button>
  </fieldset>
  {#if failure}<ErrorView number={failure} />{/if}
  {#if canFile}
    <p class="note">{t('g03.use_file_keystore_help')}</p>
    <Button testid="g03-use-file-keystore" onclick={useFileKeystore}>{t('g03.use_file_keystore')}</Button>
  {/if}
  <div class="row">
    <Button variant="primary" testid="g03-create" busy={creating} onclick={create}
      >{editing ? t('g03.update') : t('g03.create')}</Button
    >
    {#if creating}<span use:announce>{t('g03.creating')}</span>{/if}
    <Button variant="link" onclick={() => router.back()}>{t('common.back')}</Button>
  </div>
</section>

<style>
  fieldset {
    border: 0;
    padding: 0;
    margin: 0 0 var(--sp-4);
  }
  legend {
    font-weight: 700;
  }
</style>
