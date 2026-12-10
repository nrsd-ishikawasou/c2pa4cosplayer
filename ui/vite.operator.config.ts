// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

import { fileURLToPath } from 'node:url';
import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// 運営者ツールの画面（app-operator の段1設計 決め15）。源は ui/operator、出力は ui/operator-dist（app-operator-tauri の frontendDist）。
export default defineConfig({
  root: fileURLToPath(new URL('./operator', import.meta.url)),
  plugins: [svelte({ configFile: fileURLToPath(new URL('./svelte.config.js', import.meta.url)) })],
  clearScreen: false,
  build: {
    outDir: fileURLToPath(new URL('./operator-dist', import.meta.url)),
    emptyOutDir: true,
    target: ['es2022', 'chrome105', 'safari16'],
    sourcemap: false,
  },
});
