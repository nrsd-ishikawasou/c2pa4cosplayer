# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# Windows のコード署名（第9章 3.1、第11章 8.2）。tauri.windows.conf.json の signCommand が bundler から1ファイルごとに呼ぶ。
# Artifact Signing の SignTool の形（Microsoft「Set up signing integrations」2026-05-14 の版）：
#   signtool.exe sign /v /debug /fd SHA256 /tr http://timestamp.acs.microsoft.com /td SHA256 /dlib <dlib> /dmdf <metadata.json> <file>
# 環境（release.yml が置く）：NRSD_SIGNTOOL（signtool.exe の場所）、NRSD_SIGN_DLIB（x64\Azure.CodeSigning.Dlib.dll）、NRSD_SIGN_METADATA（metadata.json）。
# 認証は DefaultAzureCredential（CI は azure/login の OIDC）。環境が無ければ署名せずに失敗する（署名の無い配布物を黙って作らない）。
param([Parameter(Mandatory = $true)][string]$File)
$ErrorActionPreference = 'Stop'
foreach ($v in 'NRSD_SIGNTOOL', 'NRSD_SIGN_DLIB', 'NRSD_SIGN_METADATA') {
  if (-not [Environment]::GetEnvironmentVariable($v)) { throw "$v is not set (release.yml sets it; see tools/runbooks/02)" }
}
& $env:NRSD_SIGNTOOL sign /v /debug /fd SHA256 /tr "http://timestamp.acs.microsoft.com" /td SHA256 /dlib $env:NRSD_SIGN_DLIB /dmdf $env:NRSD_SIGN_METADATA $File
if ($LASTEXITCODE -ne 0) { throw "signtool failed ($LASTEXITCODE) for $File" }
