#!/usr/bin/env bash
# Only accept binaries from our own manual workflow and this exact Rust tree.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
[[ "$UI_RUN" =~ ^[0-9]+-[0-9]+$ ]]
api="repos/$GITHUB_REPOSITORY/actions/runs/${UI_RUN%-*}"
gh api "$api" | jq -e --arg repo "$GITHUB_REPOSITORY" --arg attempt "${UI_RUN##*-}" '
  .path == ".github/workflows/ui.yml" and .head_repository.full_name == $repo
  and .head_branch == "main" and .event == "workflow_dispatch" and .conclusion == "success"
  and (.run_attempt | tostring) == $attempt' >/dev/null
read -r id digest < <(gh api "$api/artifacts" | jq -er --arg name "clover-ui-$UI_RUN" '
  .artifacts[] | select(.name == $name and .expired == false) | [.id, .digest] | @tsv')
[[ "$id" =~ ^[0-9]+$ && "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]
dest="$RUNNER_TEMP/ui"
mkdir "$dest"
gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$dest/pkg.zip"
echo "${digest#sha256:}  $dest/pkg.zip" | sha256sum -c -
unzip -q "$dest/pkg.zip" -d "$dest"
(cd "$dest" && sha256sum -c SHA256SUMS)
test "$(cat "$dest/source.tree")" = "$(git rev-parse HEAD:ui)"
cmp "$dest/Cargo.lock" ui/Cargo.lock
for app in alacritty LICENSE-APACHE LICENSE-MIT clover-ui clover-rotate clover-wallpaper clover-lte clover-bt-unblock clover-data clover-update cloverlte-system-v1.bin; do
  test -s "$dest/$app" && test ! -L "$dest/$app" || exit 1
  grep -Eq "^[a-f0-9]{64}  $app$" "$dest/SHA256SUMS"
done
echo "${digest#sha256:}" > "$dest/zip.digest"
