#!/usr/bin/env bash
set -euo pipefail
[[ "$VERSION" =~ ^v[0-9]+\.[0-9]+\.[0-9]+-rc\.[0-9]+$ ]]
test "$GITHUB_REF" = refs/heads/main
(
  cd dist
  sha256sum -c SHA256SUMS
  grep -Fx "source=$GITHUB_SHA" build.txt
  for file in *; do
    case "$file" in
      boot.img|boot-ipa2.img|rootfs.ext4.zst|cloverlte-system-v1.bin|cloverlte-ota-v2.bin|packages.txt|ipa2.config|ipa2.release|build.txt|SHA256SUMS) ;;
      *) echo "Unexpected asset"; exit 1 ;;
    esac
    test -s "$file" && test ! -L "$file" || exit 1
    if [[ $file != SHA256SUMS ]]; then grep -Fq "  ./$file" SHA256SUMS; fi
  done
)
awk -v version="$VERSION" '/^## / { show = ($2 == version); next } show { print }' CHANGELOG.md > "$RUNNER_TEMP/notes.md"
grep -q '[^[:space:]]' "$RUNNER_TEMP/notes.md"
if [[ ! -s dist/boot-ipa2.img ]]; then
  echo "This release template requires a paired IPA2 kernel."; exit 1
fi
echo >> "$RUNNER_TEMP/notes.md"
echo "[GitHub Actions]($GITHUB_SERVER_URL/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID) · $GITHUB_SHA" >> "$RUNNER_TEMP/notes.md"
gh release create "$VERSION" --draft --prerelease --target "$GITHUB_SHA" \
  --title "小米平板 4 LTE · $VERSION" --notes-file "$RUNNER_TEMP/notes.md" dist/*
