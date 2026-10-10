<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // G-03 署名の情報（第10章 3.5、第2章 2）。ハンドルネーム・（Linux の合言葉）・役割・告知先アカウント。
  import { onMount } from 'svelte';
  import { api, AppError } from '$lib/api';
  import { store } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import type { IdentityInput, Role, Validated } from '$lib/types';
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

  function input(): IdentityInput {
    return {
      handle,
      role: (role || null) as Role | null,
      accounts: accounts.map((a) => a.trim()).filter(Boolean),
    };
  }
  function fieldError(field: string): string | null {
    const e = validated?.errors.find((x) => x.field === field);
    return e ? t(`err.${e.number}.what`) : null;
  }
  async function validate() {
    validated = await api.validateIdentityInput(input());
  }
  async function saveDraft() {
    if (!editing) await api.identityDraftSave(input()).catch(() => undefined);
  }
  onMount(async () => {
    needPassphrase = (await api.keystoreStatus().catch(() => 'os')) === 'file_unset';
    if (editing) {
      const st = await api.identityStatus();
      handle = st.handle;
      role = st.role;
      accounts = st.accounts.length ? [...st.accounts] : [''];
    } else {
      const d = await api.identityDraftLoad();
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
        const s = await api.setKeystorePassphrase(passphrase);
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
        await api.updateIdentity(input());
        router.back();
      } else {
        await api.createIdentity(input());
        if (store.startup) store.startup = { ...store.startup, has_identity: true };
        router.replace('G04');
      }
    } catch (e) {
      failure = e instanceof AppError ? e.number : 'AUT-000';
    } finally {
      creating = false;
    }
  }
</script>

<section aria-labelledby="g03-title">
  <h1 id="g03-title">{editing ? t('g03.title_edit') : t('g03.title')}</h1>
  <Field
    id="handle"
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
      type="password"
      label={t('g03.passphrase.label')}
      help={t('g03.passphrase.help')}
      required
      bind:value={passphrase}
      error={strengthError}
    />
    <Field id="pp2" type="password" label={t('g03.passphrase2.label')} required bind:value={passphrase2} />
  {/if}
  <Choice
    kind="radio"
    name="role"
    legend={`${t('g03.role.label')}（${t('common.required')}）`}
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
    <legend>{t('g03.accounts.label')}（{t('common.required')}）</legend>
    <p class="note">{t('g03.accounts.help')}</p>
    {#each accounts as _a, i (i)}
      <div class="row">
        <div class="grow">
          <Field
            id={`acc-${i}`}
            type="url"
            label={t('g03.accounts.item', { n: i + 1 })}
            bind:value={accounts[i]}
            error={fieldError(`accounts[${i}]`) ?? (i === 0 ? fieldError('accounts') : null)}
            onblur={() => {
              validate();
              saveDraft();
            }}
          />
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
  <div class="row">
    <Button variant="primary" busy={creating} onclick={create}
      >{editing ? t('g03.update') : t('g03.create')}</Button
    >
    {#if creating}<span aria-live="polite">{t('g03.creating')}</span>{/if}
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
