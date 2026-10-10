// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 命令の包み（B-280〜B-293、B-295。名前は app-tauri の commands.rs と1対1。段1設計 2）。
// 画面は業務の確かめを持たず、ここを通して中心を呼ぶだけ（第1章 6.1・6.2）。

import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import type * as T from './types';

/** 失敗は番号（`REF-013` 等）の文字列で届く（app-tauri の `e`）。 */
export class AppError extends Error {
  constructor(public readonly number: string) {
    super(number);
  }
}

let impl: <R>(cmd: string, args?: Record<string, unknown>) => Promise<R> = async (cmd, args) => {
  try {
    return (await tauriInvoke(cmd, args)) as never;
  } catch (e) {
    throw new AppError(typeof e === 'string' ? e : String(e));
  }
};

/** 試験で中心の代わりを差し込む。 */
export function setInvoke(f: typeof impl) {
  impl = f;
}

function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  return impl<R>(cmd, args);
}

/** 画面が呼べる命令の名前（app-tauri の `handler()` と同じ集合。試験で照らす）。 */
export const COMMANDS = [
  'webview_info',
  'get_startup_state',
  'set_language',
  'get_terms',
  'record_consent',
  'verify_only',
  'validate_identity_input',
  'identity_draft_save',
  'identity_draft_load',
  'create_identity',
  'keystore_status',
  'set_keystore_passphrase',
  'unlock_keystore',
  'notice_code',
  'notice_texts',
  'backup_destinations',
  'add_destination',
  'remove_destination',
  'check_passphrase',
  'set_backup_options',
  'create_backup',
  'set_backup_schedule',
  'emergency_kit',
  'restore_backup',
  'decode_recovery_qr',
  'open_as_successor',
  'home_summary',
  'recover_after_crash',
  'pending_timestamps',
  'session_rename',
  'session_delete',
  'probe_photos',
  'create_session',
  'open_session',
  'list_presets',
  'session_grid',
  'auto_place_all',
  'adopt_template_version',
  'get_scope_options',
  'available_countries',
  'set_scope',
  'preview_enclosure',
  'precheck',
  'start_export',
  'cancel_export',
  'export_result',
  'platform_residual',
  'open_output_folder',
  'list_works',
  'work_detail',
  'regenerate_enclosure',
  'corrections_pending',
  'errata',
  'correct_work',
  'record_published',
  'link_original',
  'search_urls',
  'inspect_image',
  'match_image',
  'verify_enclosure_folder',
  'clues',
  'export_clues',
  'normalize_url',
  'import_capture',
  'register_case',
  'tsa_accounts',
  'list_cases',
  'case_detail',
  'check_now',
  'record_status',
  'export_bundle',
  'withdraw_case',
  'case_deadlines',
  'export_ics',
  'guidance_options',
  'guidance_draft',
  'record_filing',
  'references',
  'operator_steps',
  'list_grants',
  'create_grant',
  'create_revoke',
  'co_rights_draft',
  'co_rights_countersign',
  'import_grant',
  'renewals_due',
  'send_document',
  'contact_qr',
  'contact_passphrase',
  'add_contact',
  'safety_number',
  'confirm_contact',
  'remove_contact',
  'send_template',
  'peers',
  'identity_status',
  'update_identity',
  'rotate_root',
  'identity_history',
  'add_past_root_from_image',
  'get_settings',
  'set_setting',
  'open_log_dir',
  'device_link_qr',
  'link_device',
  'devices',
  'remove_device',
  'portable_kit',
  'import_update_file',
  'import_reference_file',
  'set_tsa_account',
  'remove_tsa_account',
  'retention_notice',
  'wipe_device',
  'consent',
  'notices',
  'mark_read',
  'help',
  'compose_feedback',
  'open_mailto',
  'crash_reports',
  'send_crash_report',
  'about',
  'licenses',
  'terms_full',
  'templates_list',
  'templates_create',
  'templates_duplicate',
  'templates_rename',
  'templates_delete',
  'templates_reorder',
  'templates_export',
  'templates_import',
  'open_edit',
  'preview',
  'apply_edit',
  'bulk_edit',
  'undo',
  'redo',
  'history',
  'goto',
  'import_layer_image',
  'import_font',
  'missing_glyphs',
  'set_sample_photo',
  'save_template',
  'open_url',
  'pick_files',
  'pick_folder',
  'dropped',
] as const;

export type CommandName = (typeof COMMANDS)[number];

export const api = {
  // B-295・B-280
  webviewInfo: (user_agent: string, accept_language: string, lang: string) =>
    call<void>('webview_info', { userAgent: user_agent, acceptLanguage: accept_language, lang }),
  getStartupState: () => call<T.StartupState>('get_startup_state'),
  setLanguage: (code: string) => call<void>('set_language', { code }),
  getTerms: () => call<T.TermsView>('get_terms'),
  recordConsent: (version: string, accepted: boolean) =>
    call<T.AppState>('record_consent', { version, accepted }),
  verifyOnly: () => call<T.AppState>('verify_only'),
  // B-281
  validateIdentityInput: (input: T.IdentityInput) => call<T.Validated>('validate_identity_input', { input }),
  identityDraftSave: (input: T.IdentityInput) => call<void>('identity_draft_save', { input }),
  identityDraftLoad: () => call<T.IdentityInput | null>('identity_draft_load'),
  createIdentity: (input: T.IdentityInput) => call<unknown>('create_identity', { input }),
  keystoreStatus: () => call<string>('keystore_status'),
  setKeystorePassphrase: (passphrase: string) => call<T.Strength>('set_keystore_passphrase', { passphrase }),
  unlockKeystore: (passphrase: string) => call<void>('unlock_keystore', { passphrase }),
  noticeCode: () => call<string>('notice_code'),
  noticeTexts: (level: string, lang: string, platform?: string | null) =>
    call<unknown>('notice_texts', { level, lang, platform: platform ?? null }),
  // B-282
  backupDestinations: () => call<T.DestinationsView>('backup_destinations'),
  addDestination: (kind: T.DestKind, path?: string | null) =>
    call<T.AddedDestination>('add_destination', { kind, path: path ?? null }),
  removeDestination: (id: string) => call<void>('remove_destination', { id }),
  checkPassphrase: (passphrase: string) => call<T.Strength>('check_passphrase', { passphrase }),
  setBackupOptions: (include_originals: boolean) =>
    call<void>('set_backup_options', { includeOriginals: include_originals }),
  createBackup: (dest_id: string, passphrase?: string | null) =>
    call<unknown>('create_backup', { destId: dest_id, passphrase: passphrase ?? null }),
  setBackupSchedule: (on: boolean) => call<boolean>('set_backup_schedule', { on }),
  emergencyKit: () => call<string>('emergency_kit'),
  restoreBackup: (path: string, secret: T.SecretInput, merge?: T.MergePolicy | null) =>
    call<unknown>('restore_backup', { path, secret, merge: merge ?? null }),
  decodeRecoveryQr: (image: string) => call<string>('decode_recovery_qr', { image }),
  openAsSuccessor: (path: string, recovery_key: string) =>
    call<unknown>('open_as_successor', { path, recoveryKey: recovery_key }),
  // B-283
  homeSummary: () => call<T.HomeSummary>('home_summary'),
  recoverAfterCrash: () => call<T.SessionBrief[]>('recover_after_crash'),
  pendingTimestamps: () => call<number>('pending_timestamps'),
  sessionRename: (id: string, name: string) => call<void>('session_rename', { id, name }),
  sessionDelete: (id: string) => call<void>('session_delete', { id }),
  // B-284
  probePhotos: (paths: string[]) => call<T.PhotoProbe[]>('probe_photos', { paths }),
  createSession: (input: T.CreateSessionInput) => call<T.SessionView>('create_session', { input }),
  openSession: (id: string) => call<T.SessionView>('open_session', { id }),
  listPresets: () => call<unknown[]>('list_presets'),
  sessionGrid: (id: string) => call<T.SessionSnapshot>('session_grid', { id }),
  autoPlaceAll: (id: string) => call<void>('auto_place_all', { id }),
  adoptTemplateVersion: (id: string) => call<T.SessionView>('adopt_template_version', { id }),
  getScopeOptions: () => call<T.ScopeOptions>('get_scope_options'),
  availableCountries: () => call<string[]>('available_countries'),
  setScope: (id: string, scope: string, countries: string[]) =>
    call<unknown>('set_scope', { id, scope, countries }),
  previewEnclosure: (id: string) => call<[string, string][]>('preview_enclosure', { id }),
  precheck: (id: string, out_dir?: string | null) =>
    call<T.PrecheckView>('precheck', { id, outDir: out_dir ?? null }),
  startExport: (id: string, out_dir: string) => call<void>('start_export', { id, outDir: out_dir }),
  cancelExport: () => call<void>('cancel_export'),
  exportResult: (id: string) => call<T.ExportResult>('export_result', { id }),
  platformResidual: (preset: T.PresetId) => call<boolean | null>('platform_residual', { preset }),
  openOutputFolder: (dir: string) => call<void>('open_output_folder', { dir }),
  // B-285
  listWorks: (shoot?: string | null, from?: string | null, to?: string | null) =>
    call<Record<string, unknown>[]>('list_works', {
      shoot: shoot ?? null,
      from: from ?? null,
      to: to ?? null,
    }),
  workDetail: (id: string) => call<Record<string, unknown> | null>('work_detail', { id }),
  regenerateEnclosure: (id: string, dest: string) => call<unknown>('regenerate_enclosure', { id, dest }),
  correctionsPending: () => call<T.PendingCorrection[]>('corrections_pending'),
  errata: (id: string, dest: string) => call<string[]>('errata', { id, dest }),
  correctWork: (id: string, changed: T.Changed[]) => call<void>('correct_work', { id, changed }),
  recordPublished: (id: string, published: T.Published) => call<void>('record_published', { id, published }),
  linkOriginal: (id: string, path: string) => call<void>('link_original', { id, path }),
  searchUrls: () => call<string[]>('search_urls'),
  inspectImage: (path: string) => call<T.Inspection>('inspect_image', { path }),
  matchImage: (path: string) => call<T.MatchResult>('match_image', { path }),
  verifyEnclosureFolder: (folder: string) => call<T.FolderVerify>('verify_enclosure_folder', { folder }),
  clues: (path: string) => call<T.Clues>('clues', { path }),
  exportClues: (path: string, dest: string) => call<[string, string]>('export_clues', { path, dest }),
  // B-286
  normalizeUrl: (url: string) => call<T.Hint>('normalize_url', { url }),
  importCapture: (path: string) => call<unknown>('import_capture', { path }),
  registerCase: (input: T.CaseInput) => call<T.RegisterResult>('register_case', { input }),
  tsaAccounts: () => call<T.TsaAccount[]>('tsa_accounts'),
  listCases: (include_withdrawn: boolean) =>
    call<T.DomainSummary[]>('list_cases', { includeWithdrawn: include_withdrawn }),
  caseDetail: (id: string) => call<T.CaseDetail>('case_detail', { id }),
  checkNow: (id: string) => call<T.StatusRow>('check_now', { id }),
  recordStatus: (id: string, input: T.StatusInput) => call<T.StatusRow>('record_status', { id, input }),
  exportBundle: (id: string, dest: string, user_fields: Record<string, string>, include_clues: boolean) =>
    call<string>('export_bundle', { id, dest, userFields: user_fields, includeClues: include_clues }),
  withdrawCase: (id: string, reason: 'mistaken' | 'already_licensed' | 'other') =>
    call<unknown>('withdraw_case', { id, reason }),
  caseDeadlines: (id: string) => call<T.DeadlineDue[]>('case_deadlines', { id }),
  exportIcs: (id: string, dest: string) => call<string>('export_ics', { id, dest }),
  // B-287
  guidanceOptions: (case_id?: string | null) =>
    call<T.GuidanceOptions>('guidance_options', { caseId: case_id ?? null }),
  guidanceDraft: (req: T.DraftRequest) => call<T.DraftView>('guidance_draft', { req }),
  recordFiling: (input: T.FilingInput) => call<T.DeadlineDue[]>('record_filing', { input }),
  references: (country?: string | null) => call<T.References>('references', { country: country ?? null }),
  operatorSteps: (case_id: string) => call<string[]>('operator_steps', { caseId: case_id }),
  // B-288
  listGrants: () => call<T.GrantDocument[]>('list_grants'),
  createGrant: (input: T.GrantInput, out_dir?: string | null) =>
    call<T.GrantDocument>('create_grant', { input, outDir: out_dir ?? null }),
  createRevoke: (target_id: string, reason: string, out_dir?: string | null) =>
    call<T.GrantDocument>('create_revoke', { targetId: target_id, reason, outDir: out_dir ?? null }),
  coRightsDraft: (
    other: T.GrantParty,
    scope: T.GrantScope,
    term: T.Term | null,
    text: string,
    out_dir?: string | null,
  ) => call<T.GrantDocument>('co_rights_draft', { other, scope, term, text, outDir: out_dir ?? null }),
  coRightsCountersign: (doc: T.GrantDocument, out_dir?: string | null) =>
    call<T.GrantDocument>('co_rights_countersign', { doc, outDir: out_dir ?? null }),
  importGrant: (path: string) => call<unknown>('import_grant', { path }),
  renewalsDue: () => call<T.GrantDocument[]>('renewals_due'),
  sendDocument: (peer: string, doc: T.GrantDocument) => call<unknown>('send_document', { peer, doc }),
  contactQr: () => call<T.ContactQr>('contact_qr'),
  contactPassphrase: () => call<string>('contact_passphrase'),
  addContact: (source: string) => call<[T.Peer, string]>('add_contact', { source }),
  safetyNumber: (peer: string) => call<string>('safety_number', { peer }),
  confirmContact: (peer: string) => call<void>('confirm_contact', { peer }),
  removeContact: (peer: string) => call<void>('remove_contact', { peer }),
  sendTemplate: (peer: string, template_id: string) =>
    call<unknown>('send_template', { peer, templateId: template_id }),
  peers: () => call<T.Peer[]>('peers'),
  // B-289
  identityStatus: () => call<T.IdentityStatus>('identity_status'),
  updateIdentity: (input: T.IdentityInput) => call<T.IdentityStatus>('update_identity', { input }),
  rotateRoot: (reason: T.RotateReason) => call<T.IdentityStatus>('rotate_root', { reason }),
  identityHistory: () => call<T.Change[]>('identity_history'),
  addPastRootFromImage: (path: string) => call<T.PastRoot>('add_past_root_from_image', { path }),
  // B-290
  getSettings: () => call<T.SettingView[]>('get_settings'),
  setSetting: (key: string, value: unknown) => call<void>('set_setting', { key, value }),
  openLogDir: () => call<void>('open_log_dir'),
  deviceLinkQr: () => call<[T.QrView, string]>('device_link_qr'),
  linkDevice: (source: string) => call<T.Device>('link_device', { source }),
  devices: () => call<T.Device[]>('devices'),
  removeDevice: (id: string) => call<boolean>('remove_device', { id }),
  portableKit: (dest: string) => call<T.KitReport>('portable_kit', { dest }),
  importUpdateFile: (path: string) => call<T.Staged>('import_update_file', { path }),
  importReferenceFile: (path: string) => call<number>('import_reference_file', { path }),
  setTsaAccount: (id: string, name: string, url: string, user: string, passphrase: string) =>
    call<void>('set_tsa_account', { id, name, url, user, passphrase }),
  removeTsaAccount: (id: string) => call<void>('remove_tsa_account', { id }),
  retentionNotice: () => call<T.RetentionNotice>('retention_notice'),
  wipeDevice: (confirm_word: string) => call<T.WipeReport>('wipe_device', { confirmWord: confirm_word }),
  consent: (accept: boolean) => call<T.AppState>('consent', { accept }),
  // B-291
  notices: () => call<T.NoticeItem[]>('notices'),
  markRead: (id: string) => call<void>('mark_read', { id }),
  help: (screen: string) => call<string>('help', { screen }),
  composeFeedback: (kind: string, body: string, attach_info: boolean) =>
    call<T.Feedback>('compose_feedback', { kind, body, attachInfo: attach_info }),
  openMailto: (to: string, subject: string, body: string) => call<void>('open_mailto', { to, subject, body }),
  crashReports: () => call<T.CrashReportView[]>('crash_reports'),
  sendCrashReport: (id: string, send: boolean) => call<T.Feedback | null>('send_crash_report', { id, send }),
  about: () => call<T.About>('about'),
  licenses: () => call<string>('licenses'),
  termsFull: () => call<string | null>('terms_full'),
  // B-292
  templatesList: () => call<T.Template[]>('templates_list'),
  templatesCreate: () => call<T.Template>('templates_create'),
  templatesDuplicate: (id: string) => call<T.Template>('templates_duplicate', { id }),
  templatesRename: (id: string, name: string) => call<void>('templates_rename', { id, name }),
  templatesDelete: (id: string) => call<void>('templates_delete', { id }),
  templatesReorder: (ids: string[]) => call<void>('templates_reorder', { ids }),
  templatesExport: (id: string, out_dir: string) => call<string>('templates_export', { id, outDir: out_dir }),
  templatesImport: (path: string) => call<string>('templates_import', { path }),
  openEdit: (target: T.EditTarget) => call<void>('open_edit', { target }),
  preview: (
    target: T.EditTarget,
    width: number,
    height: number,
    scale: number,
    origin: [number, number],
    sample_kind?: string | null,
  ) =>
    call<T.PreviewOut>('preview', { target, width, height, scale, origin, sampleKind: sample_kind ?? null }),
  applyEdit: (target: T.EditTarget, op: unknown) => call<void>('apply_edit', { target, op }),
  bulkEdit: (id: string, photos: number[], op: unknown) => call<void>('bulk_edit', { id, photos, op }),
  undo: (target: T.EditTarget) => call<T.HistoryStep | null>('undo', { target }),
  redo: (target: T.EditTarget) => call<T.HistoryStep | null>('redo', { target }),
  history: (target: T.EditTarget) => call<[T.HistoryStep, boolean][]>('history', { target }),
  goto: (target: T.EditTarget, seq: number) => call<boolean>('goto', { target, seq }),
  importLayerImage: (path: string) => call<string>('import_layer_image', { path }),
  importFont: (path: string) => call<string>('import_font', { path }),
  missingGlyphs: (text: string, family: string | null, vertical: boolean) =>
    call<string[]>('missing_glyphs', { text, family, vertical }),
  setSamplePhoto: (id: string, kind: string, path: string) =>
    call<void>('set_sample_photo', { id, kind, path }),
  saveTemplate: (id: string) => call<T.Template>('save_template', { id }),
  // B-293
  openUrl: (url: string) => call<void>('open_url', { url }),
  pickFiles: (filter: string[]) => call<string[]>('pick_files', { filter }),
  pickFolder: () => call<string | null>('pick_folder'),
  dropped: (paths: string[], screen?: string | null) =>
    call<void>('dropped', { paths, screen: screen ?? null }),
};
