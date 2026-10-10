// SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
//
// SPDX-License-Identifier: Apache-2.0

// 起動（第1章 6.2・7、S-01）：WebView の値を中心へ → 起動の状態 → 最初の画面。
import { mount } from 'svelte';
import App from './App.svelte';
import './lib/theme.css';

mount(App, { target: document.getElementById('app')! });
