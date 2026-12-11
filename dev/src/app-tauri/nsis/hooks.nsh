# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

; 第9章 2.3・第10章 3.6：アンインストーラの欄「記録も消す」を選んで進めた時の確かめの窓（P-9 の段1設計 決め21）。
; $DeleteAppDataCheckboxState と $UpdateMode は Tauri の雛形（tauri-bundler 2.9.4 の installer.nsi 74・426行）の変数。
; この macro は Uninstall の節の最初（778行）に入り、データを消す判定（870行）より前に走る。「いいえ」なら欄の選びを
; 外して記録を残す。静かなアンインストール（/S と /DELETEAPPDATA）は指定どおり消す（/SD IDYES）。更新の時はデータを
; 消さないので問わない。
!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$(deleteAppDataConfirm)" /SD IDYES IDNO`
      StrCpy $DeleteAppDataCheckboxState 0
    ${EndIf}
  ${EndIf}
!macroend
