#!/usr/bin/env bash
# Install the hooks from this work tree with prek and pre-commit, then make
# real commits. Usage: tests/hooks.sh [prek|pre-commit]...
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

# Do not use or change the user's Git configuration and hook caches.
export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_SYSTEM=/dev/null
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.com
export GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.com
export PREK_HOME="$work/prek" PRE_COMMIT_HOME="$work/pre-commit"

fail() {
  echo "FAILED: $*" >&2
  exit 1
}

# Hook runners install from a commit, so commit a copy of the work tree.
mkdir "$work/hooks"
tar -C "$repo_root" --exclude ./target --exclude ./.git --exclude ./.agent -cf - . | tar -C "$work/hooks" -xf -
git -C "$work/hooks" init -q
git -C "$work/hooks" add -A
git -C "$work/hooks" commit -qm hooks
rev="$(git -C "$work/hooks" rev-parse HEAD)"

[[ $# -gt 0 ]] || set -- prek pre-commit
for name in "$@"; do
  runner=("$name")
  if ! command -v "$name" >/dev/null 2>&1; then
    command -v uvx >/dev/null 2>&1 || fail "$name is not installed. Install $name or uv"
    runner=(uvx "$name")
  fi
  project="$work/project-$name"
  mkdir "$project"
  cd "$project"
  git init -q
  cat >.pre-commit-config.yaml <<YAML
default_install_hook_types: [pre-commit, commit-msg]
repos:
  - repo: $work/hooks
    rev: $rev
    hooks:
      - id: proseguard
      - id: proseguard-commit-msg
YAML
  "${runner[@]}" install

  echo 'The valve is open.' >notes.md
  git add -A
  git commit -qm 'Add the notes' || fail "$name stopped a clean commit"

  echo 'We shipped. Let that sink in.' >notes.md
  git add -A
  if git commit -m 'Change the notes' >out.log 2>&1; then
    fail "$name accepted a file with slop"
  fi
  grep -q 'notes.md:1:13: SLOP002' out.log || fail "$name gave the wrong output: $(cat out.log)"

  echo 'We shipped on Tuesday.' >notes.md
  git add notes.md
  if git commit -m 'Unlock the full potential of the notes' >out.log 2>&1; then
    fail "$name accepted a commit message with slop"
  fi
  grep -q 'COMMIT_EDITMSG:1:1: SLOP001' out.log || fail "$name gave the wrong output: $(cat out.log)"

  git commit -qm 'Change the notes' || fail "$name stopped the corrected commit"
  echo "ok: $name"
done
