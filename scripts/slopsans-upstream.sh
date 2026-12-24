#!/usr/bin/env bash
# Compare or update the Slop Sans data in crates/proseguard-core/data.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
data="$repo_root/crates/proseguard-core/data"
repository="context-dot-dev/slopsans"
recorded="$(<"$data/UPSTREAM")"

mode="${1:-}"
case "$mode" in
  check | sync) ;;
  *)
    echo "Usage: scripts/slopsans-upstream.sh <check|sync>" >&2
    echo "check compares the data with the newest upstream commit. sync copies it." >&2
    exit 2
    ;;
esac

clone="$(mktemp -d)"
trap 'rm -rf "$clone"' EXIT
git clone --quiet --depth 1 "https://github.com/$repository" "$clone"
latest="$(git -C "$clone" rev-parse HEAD)"
git -C "$clone" fetch --quiet --depth 1 origin "$recorded"

changed=()
for file in source/{phrases,cues,mined,training}.txt source/{rank,model}.json training/v2.json \
  dist/combined.js; do
  cmp -s "$clone/$file" "$data/$(basename "$file")" || changed+=("$file")
done
# The Rust code copies the rules in these files by hand.
rules="$(git -C "$clone" diff --name-only "$recorded" "$latest" -- \
  build.py positioning.py typography.py training/neural-browser.js training/export_neural.py \
  dist/index.html dist/neural.js playground/app/Signal.js)"

if [[ "$mode" == check ]]; then
  if [[ ${#changed[@]} -eq 0 && -z "$rules" ]]; then
    echo "The rules and data are current with $repository at $latest."
    exit 0
  fi
  echo "Upstream changed:"
  printf '%s\n' ${changed[@]+"${changed[@]}"} ${rules:+"$rules"}
  echo "Review: https://github.com/$repository/compare/$recorded...$latest"
  echo "Then run: scripts/slopsans-upstream.sh sync"
  exit 1
fi

for file in ${changed[@]+"${changed[@]}"}; do
  cp "$clone/$file" "$data/"
done
uv run --quiet "$repo_root/scripts/font_oracle.py" "$clone"
echo "$latest" >"$data/UPSTREAM"
echo "Copied the data from $repository at $latest."
if [[ -n "$rules" ]]; then
  echo "Upstream also changed rule code. Compare it with crates/proseguard-core/src:"
  echo "$rules"
fi
PROSEGUARD_MINILM="$clone/dist/neural.js" cargo nextest run --release --manifest-path "$repo_root/Cargo.toml" \
  --workspace --run-ignored all
