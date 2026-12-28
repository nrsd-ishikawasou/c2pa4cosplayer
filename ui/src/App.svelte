<!--
SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)

SPDX-License-Identifier: Apache-2.0
-->

<script lang="ts">
  // 殻：起動（S-01）→ ナビ・段階・帯・進み・確かめの窓 → 画面（G-01〜G-25）。
  import { onMount } from 'svelte';
  import { commands } from '$lib/bindings';
  import { AppError } from '$lib/runtime';
  import { connect, on, onDrop } from '$lib/events';
  import { dropTarget } from '$lib/drop';
  import { asLang, defaultLang, LANG_ATTR } from '$lib/i18n';
  import { Router, STEPS } from '$lib/router.svelte';
  import { firstScreen } from '$lib/router.svelte';
  import { store } from '$lib/store.svelte';
  import type { BannerItem } from '$lib/store.svelte';
  import { t } from '$lib/t.svelte';
  import { MIN_WINDOW } from '$lib/a11y';
  import { announce, announcer } from '$lib/announce.svelte';
  import { restartForUpdate } from '$lib/update';
  import { busyOpKey, closeAfterStopping } from '$lib/close';
  import { NOTICE_LINK, noticeName, noticeTarget } from '$lib/notices';
  import Nav from '$components/Nav.svelte';
  import Banner from '$components/Banner.svelte';
  import Stepper from '$components/Stepper.svelte';
  import Progress from '$components/Progress.svelte';
  import ConfirmDialog from '$components/ConfirmDialog.svelte';
  import OsPasswordDialog from '$components/OsPasswordDialog.svelte';
  import ErrorView from '$components/ErrorView.svelte';
  import Field from '$components/Field.svelte';
  import Button from '$components/Button.svelte';
  import WipeFailed from '$components/WipeFailed.svelte';
  import { screens } from '$screens/index';

  const router = new Router(
    () => store.appState,
    () => ({ termsChanged: store.startup?.terms_changed ?? false }),
  );
  /** 帯の「開く」（第10章 2.6・3.7 の表の後。ui の段1設計 決め73・115）：直す操作が別の画面にある知らせだけに出し、帯を
   *  閉じてからその画面へ移る。移る先は G-21 の行と同じ表（拡張の記録は G-14 を記録と URL を入れて開く、または選ばせる）。 */
  const bannerTarget = (b: BannerItem) => noticeTarget(noticeName(b.key), b.args);
  // 移る画面が無く閲覧器で開く URL がある知らせ（更新の取得の失敗は公開ページの入口。ui の決め116）
  const bannerLink = (b: BannerItem) => NOTICE_LINK[noticeName(b.key)]?.(store.lang) ?? null;
  function openBanner(b: BannerItem) {
    const target = bannerTarget(b);
    const link = bannerLink(b);
    store.closeBanner(b.id);
    if (target) router.go(...target);
    else if (link) void commands.open_url(link);
  }
  let booted = $state(false);
  let bootError = $state<string | null>(null);
  let collapsed = $state(false);
  let passphrase = $state('');
  let passphraseError = $state<string | null>(null);
  let crashReport = $state<{ id: string; number: string | null } | null>(null);
  /** 個人のルートが20年を過ぎた時の起動の窓（第10章 3.7。ui の段1設計 決め69、段2設計 項7）。 */
  let askRoot20 = $state(false);

  const Screen = $derived(screens[router.current]);
  const step = $derived(STEPS[router.current]);
  const work = $derived(router.current === 'G25' || router.current === 'G09');
  // 作業を直す画面（G-25）の間は main を窓の高さに収め、画面は欄の中を送る（画布を窓の中に。ui の段1設計 決め256）
  const fill = $derived(router.current === 'G25');

  function applyDisplaySettings() {
    const theme = (store.setting<string>('device.display.theme') ?? 'system') as string;
    document.documentElement.dataset.theme = theme;
    const size = store.setting<string>('device.display.font_size') ?? 'standard';
    const scale: Record<string, number> = { small: 0.9, standard: 1, large: 1.2, xlarge: 1.4, max: 2.0 };
    document.documentElement.style.setProperty('--scale', String(scale[size] ?? 1));
    const motion = store.setting<string>('device.display.reduce_motion') ?? 'system';
    document.documentElement.dataset.reduceMotion = motion;
  }

  async function loadSettings() {
    try {
      store.settings = await commands.get_settings();
    } catch {
      store.settings = [];
    }
    applyDisplaySettings();
  }

  async function boot() {
    const lang = defaultLang(navigator.language);
    try {
      await commands.webview_info(
        navigator.userAgent,
        navigator.languages?.join(',') ?? navigator.language,
        lang,
      );
      const s = await commands.get_startup_state();
      store.startup = s;
      store.lang = asLang(s.lang);
      await loadSettings();
      router.replace(firstScreen(s.state, { termsChanged: s.terms_changed, hasIdentity: s.has_identity }));
      if (s.keystore_locked) store.startupPrompt = 'passphrase';
      if (s.state === 'over20_years') askRoot20 = true;
      try {
        const reports = await commands.crash_reports();
        if (reports.length) crashReport = { id: reports[0]!.id, number: reports[0]!.error_number };
      } catch {
        /* 報告の無い環境 */
      }
    } catch (e) {
      bootError = e instanceof AppError ? e.number : 'STO-000';
    }
    booted = true;
  }

  onMount(() => {
    const offs = (
      [
        'progress',
        'notice',
        'save_state',
        'update_ready',
        'startup_prompt',
        'dropped_files',
        'peer_event',
        'close_blocked',
      ] as const
    ).map((n) => on(n, (e) => store.receive(e)));
    // 窓に落とした物は、今の画面が受け先の時だけ中心へ渡す（範囲に足して `dropped_files` で返る。決め156）
    offs.push(
      onDrop((paths) => {
        const screen = dropTarget(router.current, store.wipeFailed.length > 0);
        if (screen && paths.length) commands.dropped(paths, screen).catch(() => undefined);
      }),
    );
    connect().catch(() => undefined);
    const resize = () => (collapsed = window.innerWidth < MIN_WINDOW.width);
    resize();
    window.addEventListener('resize', resize);
    const keys = (e: KeyboardEvent) => {
      // 記録を消して消せなかった物を示している間は他の画面へ移さない（決め148・WF6）
      if (store.wipeFailed.length) return;
      if (e.key === 'F1') {
        e.preventDefault();
        router.go('G22', { from: router.current });
      }
    };
    window.addEventListener('keydown', keys);
    boot();
    return () => {
      offs.forEach((f) => f());
      window.removeEventListener('resize', resize);
      window.removeEventListener('keydown', keys);
    };
  });

  $effect(() => {
    document.documentElement.lang = LANG_ATTR[store.lang];
  });

  async function unlock() {
    try {
      await commands.unlock_keystore(passphrase);
      passphrase = '';
      passphraseError = null;
      store.startupPrompt = null;
    } catch (e) {
      passphraseError = e instanceof AppError ? e.number : 'AUT-000';
    }
  }

  async function verifyOnly() {
    const st = await commands.verify_only();
    if (store.startup) store.startup = { ...store.startup, state: st };
    store.startupPrompt = null;
    router.replace('G13');
  }

  async function crashChoice(v: string | null) {
    if (!crashReport) return;
    if (v === 'send') {
      const fb = await commands.send_crash_report(crashReport.id, true);
      if (fb?.mailto) await commands.open_mailto(fb.to, fb.subject, fb.body);
    } else if (v === 'discard') {
      await commands.send_crash_report(crashReport.id, false);
    } else if (v === 'view') {
      router.go('G22', { crash: crashReport.id });
      return;
    }
    crashReport = null;
  }
</script>

<div
  class="app"
  class:work
  data-testid="app"
  data-screen={booted && !bootError ? router.current : undefined}
  lang={LANG_ATTR[store.lang]}
>
  <!-- ナビ（DD-10-3）はどの状態でも出し、開けない画面の項目は押せない形にする。ヘルプの印をどの画面にも置くため
       （第10章 3.2・2.7。ui の段1設計 決め184）。出さないのは消せなかった物の一覧の間だけ -->
  {#if booted && store.startup && !store.wipeFailed.length}
    <Nav
      current={router.current}
      {collapsed}
      canOpen={(s) => router.canOpen(s)}
      onselect={(s) =>
        // ヘルプの印は F1 と同じく今の画面を渡し、G-22 がその画面の説明を出す（第10章 G-22。決め220）
        router.go(s, s === 'G22' && router.current !== 'G22' ? { from: router.current } : {})}
      unread={store.notices.filter((n) => !n.read).length}
    />
  {/if}
  <main id="main" tabindex="-1" class:fill>
    <!-- 記録を消して消せなかった物がある間は、一覧と「終了する」だけ（第9章 2.3 の4・5。決め148・WF6） -->
    {#if store.wipeFailed.length}
      <WipeFailed list={store.wipeFailed} />
    {:else}
      {#if store.updateReady}
        <div class="update-bar">
          <span use:announce>{t('notice.update_ready.text', { version: store.updateReady })}</span>
          <Button onclick={restartForUpdate} disabled={!!store.busy}>{t('g21.restart_now')}</Button>
        </div>
      {/if}
      <Banner
        items={store.banners}
        onclose={(id) => store.closeBanner(id)}
        opens={(b) => bannerTarget(b) !== null || bannerLink(b) !== null}
        onopen={openBanner}
      />
      {#if store.progress}
        <Progress
          progress={store.progress}
          oncancel={store.busy === 'export'
            ? () => commands.cancel_export()
            : store.busy === 'backup' || store.busy === 'restore'
              ? () => commands.cancel_backup()
              : store.busy === 'autoplace'
                ? () => commands.cancel_auto_place()
                : store.busy === 'register'
                  ? () => commands.cancel_register()
                  : undefined}
        />
      {/if}
      {#if step}<Stepper keys={step.keys} index={step.index} />{/if}
      {#if bootError}
        <ErrorView number={bootError} withMascot />
      {:else if !booted}
        <p use:announce>{t('common.loading')}</p>
      {:else}
        <Screen {router} />
      {/if}
    {/if}
  </main>

  <ConfirmDialog
    open={store.startupPrompt === 'passphrase'}
    title={t('dialog.passphrase.title')}
    body={t('dialog.passphrase.body')}
    cancelLabel={t('dialog.passphrase.verify_only')}
    actions={[{ value: 'open', label: t('dialog.passphrase.open'), enabled: passphrase.length > 0 }]}
    onchoose={(v) => (v === 'open' ? unlock() : verifyOnly())}
  >
    <Field
      id="startup-passphrase"
      testid="startup-passphrase"
      type="password"
      autocomplete="current-password"
      label={t('dialog.passphrase.field')}
      bind:value={passphrase}
      error={passphraseError ? t(`err.${passphraseError}.what`) : null}
    />
  </ConfirmDialog>

  <!-- AUT-016 の OS のパスワードの窓（段1設計 決め30） -->
  <OsPasswordDialog />

  <!-- 20年の起動の窓（パスワードの窓の後に出す。決め69） -->
  <ConfirmDialog
    open={askRoot20 && store.startupPrompt !== 'passphrase'}
    title={t('dialog.root_20y.title')}
    body={t('dialog.root_20y.body')}
    cancelLabel={t('dialog.root_20y.later')}
    actions={[{ value: 'recreate', label: t('dialog.root_20y.recreate') }]}
    onchoose={(v) => {
      askRoot20 = false;
      if (v === 'recreate') router.go('G19');
    }}
  />

  <ConfirmDialog
    open={crashReport !== null}
    title={t('dialog.crash.title')}
    body={t('dialog.crash.body', { number: crashReport?.number ?? '' })}
    cancelLabel={t('dialog.crash.discard')}
    actions={[
      { value: 'view', label: t('dialog.crash.view'), kind: 'secondary' },
      { value: 'send', label: t('dialog.crash.send') },
    ]}
    onchoose={(v) => crashChoice(v ?? 'discard')}
  />

  <!-- 長い処理の途中の閉じる（第1章 10.5。決め245）：止めて閉じるか、閉じない -->
  <ConfirmDialog
    open={store.closeBlocked}
    title={t('dialog.close_busy.title')}
    body={t('dialog.close_busy.body', { op: t(busyOpKey(store.busy)) })}
    actions={[{ value: 'close', label: t('dialog.close_busy.close'), kind: 'danger' }]}
    onchoose={(v) => {
      store.closeBlocked = false;
      if (v === 'close') closeAfterStopping().catch(() => undefined);
    }}
  />

  <!-- 状態の知らせの告げ役（WCAG 4.1.3。知らせの前から在る入れ物。画面の知らせは use:announce で字を写す。決め199） -->
  <div class="visually-hidden" role="status" aria-atomic="true" data-testid="announce-status">
    {announcer.status}
  </div>
  <div class="visually-hidden" role="alert" aria-atomic="true" data-testid="announce-alert">
    {announcer.alert}
  </div>
</div>

<style>
  .app {
    display: flex;
    min-height: 100vh;
  }
  main {
    flex: 1;
    padding: var(--sp-6);
    min-width: 0;
    overflow: auto;
  }
  /* 高さを窓に決め、画面（G-25 の .layout）が残りを縦に埋める。中身の最小より窓が低い時は main が送る（決め256） */
  main.fill {
    box-sizing: border-box;
    height: 100vh;
    display: flex;
    flex-direction: column;
  }
  .update-bar {
    display: flex;
    gap: var(--sp-3);
    align-items: center;
    padding: var(--sp-2) var(--sp-3);
    border: 2px solid var(--c-accent);
    border-radius: var(--radius-sm);
    margin-bottom: var(--sp-3);
    background: var(--c-surface);
  }
</style>
