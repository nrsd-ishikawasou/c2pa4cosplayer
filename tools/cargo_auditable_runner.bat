@echo off
REM SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
REM
REM SPDX-License-Identifier: Apache-2.0
REM
REM Windows で tauri-cli の runner に渡す（.sh は直に起こせない）: P-10 の段1設計 決め59
cargo auditable %*
exit /b %ERRORLEVEL%
