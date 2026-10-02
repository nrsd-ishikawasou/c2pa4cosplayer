// 画面のフォント（第10章 2.2）を assets/fonts から ui/public/fonts へ写す（ビルドの前）。
import { cpSync, mkdirSync, existsSync } from 'node:fs';
import { resolve, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const src = resolve(here, '../../assets/fonts');
const dst = resolve(here, '../public/fonts');
mkdirSync(dst, { recursive: true });
for (const d of ['zen-maru-gothic', 'resource-han-rounded-cn']) {
  const from = resolve(src, d);
  if (existsSync(from)) cpSync(from, resolve(dst, d), { recursive: true });
  else console.warn(`font dir missing: ${from}`);
}
