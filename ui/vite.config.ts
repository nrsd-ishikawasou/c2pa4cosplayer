// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// 画面（P-3）。出力は ui/dist（app-tauri の frontendDist）。
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: { port: 1420, strictPort: true, fs: { allow: ['..'] } },
  build: { target: ['es2022', 'chrome105', 'safari16'], sourcemap: false },
  resolve: {
    // vitest（jsdom）で Svelte の browser の組み立てを使う（server の組み立てでは mount が無い）
    conditions: process.env.VITEST ? ['browser'] : undefined,
    alias: {
      $lib: '/src/lib',
      $components: '/src/components',
      $screens: '/src/screens',
      $editor: '/src/editor',
    },
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['tests/setup.ts'],
    // 運営者ツールの画面の試験も同じ道具で（app-operator の段2設計 項8）
    include: ['tests/**/*.test.ts', 'operator/tests/**/*.test.ts'],
  },
});
