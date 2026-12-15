// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 知らせから直す画面へ（第10章 2.6・3.7 の表の後。ui の段1設計 決め115、段2設計 決め115 の1）。G-21 の行と知らせの帯の
// 「開く」が同じ表を引く。帯だけで出す知らせ（中心の `notice()`）も、G-21 の一覧に出る知らせも、名（鍵の `notice.` の後ろ）で引く。
import type { Lang } from './lang';
import type { ScreenId } from './router.svelte';
import { siteTop } from './site';

/** 知らせの名 → 直す画面。文に別の画面の操作が無い知らせは置かない（「開く」を出さない）。 */
export const NOTICE_DEST: Readonly<Record<string, ScreenId>> = {
  terms_changed: 'G02',
  reference_corrections: 'G12',
  backup_stale: 'G05',
  backup_verify_failed: 'G05',
  root_19y: 'G19',
  root_20y: 'G19',
  deadline_3days: 'G16',
  deadline_today: 'G16',
  grant_renewals: 'G18',
  // 空きの知らせは事件の一覧へ（古い事件は証拠一式を取り出してから G-16 の取り下げで証拠を消す。第8章 6.1。ui の決め113）
  free_space: 'G15',
  update_ready: 'G21',
  // 文が控えからの戻しを案内する知らせ（第8章 4、第6章 7、第1章 8.3）
  evidence_missing: 'G06',
  chain_broken: 'G06',
  records_set_aside: 'G06',
  // 同期すると解ける行（第8章 5.4）は G-20 の端末をつなぐ所、身元の揃えは G-03・G-19、相手の鍵は G-18
  chain_untrusted: 'G20',
  identity_diverged: 'G03',
  identity_rotated: 'G19',
  contact_rotated: 'G18',
};

/**
 * 知らせの名 → 閲覧器で開く URL（移る画面が無い知らせ）。更新の取得の失敗は公開ページの画面の言語の入口
 * （台帳 UPD-002「手動の入れ直しを案内」。ui の決め116）。検証に通らない更新（UPD-003）は置かない。
 */
export const NOTICE_LINK: Readonly<Record<string, (lang: Lang) => string>> = {
  update_failed: siteTop,
};

/** 知らせの名（鍵の `notice.` の後ろ）。 */
export function noticeName(key: string): string {
  return key.replace(/^notice\./, '');
}

/**
 * 知らせの帯を切っても帯に出す知らせ（作業や記録を失う恐れがあり、今すぐの行いが要る物。WCAG 2.2.4 の緊急。
 * 保存の失敗と空きの不足。第10章 2.6・10。ui の段1設計 決め219）。
 */
export const URGENT_NOTICES: ReadonlySet<string> = new Set(['save_failed', 'free_space']);

/** 知らせを帯に出すか。設定 `device.display.notice_banners` が偽でなければ出し、偽でも緊急の知らせは出す。 */
export function showsBanner(key: string, setting: boolean | undefined): boolean {
  return setting !== false || URGENT_NOTICES.has(noticeName(key));
}

const text = (v: unknown) => (typeof v === 'string' ? v : '');

/**
 * 知らせの移る先と引数。無ければ null（「開く」を出さない）。`detail` は G-21 の行の中身か帯の差し込み（名 → 値）。
 * 期限の事件の番号は G-21 の行では `case_id`、帯では `case` で渡る。
 */
export function noticeTarget(
  name: string,
  detail: Record<string, unknown>,
): [ScreenId, Record<string, unknown>] | null {
  // 届いた拡張の記録は G-14 を記録と URL を入れて開く。受け取れなかった時はファイルを選ばせる（P-14 の段1設計 決め16、ui の決め73）
  if (name === 'capture_arrived') return ['G14', { wacz: text(detail.path), url: text(detail.url) }];
  if (name === 'capture_failed') return ['G14', { pick: true }];
  // 確認済みの相手から届いたテンプレートは G-25 が取り込む（押した時だけ。第13章 H-50。ui の決め146）
  if (name === 'template_arrived') return ['G25', { importTpl: text(detail.path) }];
  // 原本の問題は G-12 を原本に問題がある作品だけに絞って開く（第2章 4.2）
  if (name === 'originals') return ['G12', { originals: true }];
  const dest = NOTICE_DEST[name];
  if (!dest) return null;
  return [dest, { case: detail.case_id ?? detail.case, work: detail.work_id }];
}
