// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 中心の代わり（第17稿 5.7）：L1 の試験が書いた `dev/generated/fixtures/<命令>.json` を命令の名前で返す。
// 無ければ例外（fixture の網羅は app-client の `all_commands_have_fixture`）。`{"error": {number, args}}` なら AppError を投げる。
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { AppError, setInvoke } from '../src/lib/runtime';

const DIR = join(__dirname, '..', '..', 'dev', 'generated', 'fixtures');

export function fixtureOf(cmd: string): unknown {
  const p = join(DIR, `${cmd}.json`);
  if (!existsSync(p)) throw new Error(`fixture が無い: ${cmd}`);
  const v = JSON.parse(readFileSync(p, 'utf8')) as unknown;
  if (v && typeof v === 'object' && 'error' in (v as Record<string, unknown>)) {
    const e = (v as { error: { number: string; args: unknown[] } }).error;
    throw new AppError(e.number, e.args);
  }
  return v;
}

/** 全命令を fixtures で返す中心の代わりを差し込む。`override` で命令ごとに差し替える。 */
export function useFixtures(
  override: Record<string, (args?: Record<string, unknown>) => unknown> = {},
): void {
  setInvoke(async (cmd, args) => (cmd in override ? override[cmd]!(args) : fixtureOf(cmd)) as never);
}
