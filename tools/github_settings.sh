#!/bin/bash
# SPDX-FileCopyrightText: 2026 株式会社流山ソフトウェア開発 (Nagareyama Software Development Co., Ltd.)
#
# SPDX-License-Identifier: Apache-2.0

# GitHub のリポジトリの守り（第8章 3.5 の表）を gh api で当てる。
# 使い方：tools/github_settings.sh [--dry-run] [owner/repo]
#   --dry-run：API を呼ばず、呼び出しを印字する。
# 要る物：gh（所有者で login 済み）。組織の設定（所有者2人、全員の二段階の認証）は画面で行う（runbooks/01）。
set -euo pipefail
DRY=0
if [ "${1:-}" = "--dry-run" ]; then DRY=1; shift; fi
REPO="${1:-nrsd-ishikawasou/c2pa4cosplayer}"

call() { # method path [json]
  if [ "$DRY" = 1 ]; then
    echo "gh api -X $1 /repos/$REPO$2 ${3:+--input -}"
    [ -n "${3:-}" ] && echo "$3"
    return 0
  fi
  if [ -n "${3:-}" ]; then
    printf '%s' "$3" | gh api -X "$1" "/repos/$REPO$2" --input - >/dev/null
  else
    gh api -X "$1" "/repos/$REPO$2" >/dev/null
  fi
}

# Issues・Discussions を無効にする（指摘は電子メールだけ。第8章 3.5）
call PATCH "" '{"has_issues": false, "has_discussions": false, "has_wiki": false, "has_projects": false, "allow_forking": true}'
# 改変できないリリース（第8章 3.5「リリース」）
call PUT "/immutable-releases"
# private vulnerability reporting（SECURITY.md と対）
call PUT "/private-vulnerability-reporting"
# GITHUB_TOKEN の既定は読むだけ（各 workflow が要る許しを宣言する）。scorecard.yml の publish の job が PR を作るので、
# workflow が PR を作る許しを入れる（個人のアカウントのリポジトリでは既定で切れている。P-12 の段1設計 決め12）
call PUT "/actions/permissions/workflow" '{"default_workflow_permissions": "read", "can_approve_pull_request_reviews": true}'
# 主の枝：強制の書き換え・削除の禁止、引き込みの要求、CI の確かめ（第11章 8.1 の名前は CI の定義に合わせる）
call POST "/rulesets" '{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "conditions": {"ref_name": {"include": ["refs/heads/main"], "exclude": []}},
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "pull_request", "parameters": {"required_approving_review_count": 0, "dismiss_stale_reviews_on_push": true, "require_code_owner_review": false, "require_last_push_approval": false, "required_review_thread_resolution": false}},
    {"type": "required_status_checks", "parameters": {"strict_required_status_checks_policy": true, "required_status_checks": [{"context": "check"}]}}
  ]
}'
# v* のタグ：作成・削除・更新を所有者に限る（bypass_actors は所有者（RepositoryRole 5 = admin）だけ）
call POST "/rulesets" '{
  "name": "release-tags",
  "target": "tag",
  "enforcement": "active",
  "bypass_actors": [{"actor_id": 5, "actor_type": "RepositoryRole", "bypass_mode": "always"}],
  "conditions": {"ref_name": {"include": ["refs/tags/v*"], "exclude": []}},
  "rules": [{"type": "creation"}, {"type": "deletion"}, {"type": "update"}, {"type": "non_fast_forward"}]
}'
echo "done: $REPO"
