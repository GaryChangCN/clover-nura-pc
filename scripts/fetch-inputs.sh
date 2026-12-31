#!/usr/bin/env bash
# Fetch pinned desktop inputs and optionally a verified kernel ZIP on the ARM runner.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
cd "$RUNNER_TEMP"
base='https://raw.githubusercontent.com/google/fonts/a85815a42757630ce188fdad368c2dfc444d4773/ofl/notosanssc'
curl --retry 3 -fsSL "$base/NotoSansSC%5Bwght%5D.ttf" -o NotoSansSC.ttf
curl --retry 3 -fsSL "$base/OFL.txt" -o OFL.txt
sha256sum -c <<'SUM'
a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da  NotoSansSC.ttf
1c05c68c34f9708415aada51f17e1b0092d2cea709bf4a94cd38114f9e73d7d9  OFL.txt
SUM
# Standalone ARM64/musl CLI. Keep the release and its license together.
version=2.7.0
curl --proto '=https' --retry 3 -fsSL -o opencode.tar.gz \
  "https://github.com/anomalyco/opencode/releases/download/v$version/opencode-linux-arm64-musl.tar.gz"
curl --proto '=https' --retry 3 -fsSL -o opencode.LICENSE \
  "https://raw.githubusercontent.com/anomalyco/opencode/v$version/LICENSE"
sha256sum -c <<'SUM'
f20b75477ccf5240b260adece64540e8b597f7999ee1ff7c0eee8fa029814202  opencode.tar.gz
625f0f619133f89bbbb2abe37369613dfa1885eba1e50d02170deb62bb42cb6b  opencode.LICENSE
SUM
tar -xOzf opencode.tar.gz opencode > opencode
echo '7930b026b5b8de631b5967ea15c70edef4e37eee50e31f288538e8f6fc5fab40  opencode' | sha256sum -c -
printf 'opencode_version=%s\n' "$version" > opencode.build
for input in opencode opencode.tar.gz opencode.LICENSE; do
  printf '%s_sha256=%s\n' "${input//./_}" "$(sha256sum "$input" | cut -d' ' -f1)" >> opencode.build
done
rm opencode.tar.gz
# Obtain all kernel inputs from successful first-party main builds.
fetch_ipa_artifact() {
  local tag=$1 prefix=$2 file=$3 api id digest
  [[ "$tag" =~ ^[0-9]+-[0-9]+$ ]]
  api="repos/$GITHUB_REPOSITORY/actions/runs/${tag%-*}"
  gh api "$api/attempts/${tag#*-}" | jq -e --arg repo "$GITHUB_REPOSITORY" '
    .path == ".github/workflows/ipa2.yml" and .head_repository.full_name == $repo
    and .head_branch == "main" and .event == "workflow_dispatch" and .conclusion == "success"
  ' >/dev/null
  read -r id digest < <(gh api "$api/artifacts" | jq -er --arg name "$prefix-$tag" '
    [.artifacts[] | select(.name == $name and .expired == false)] |
    select(length == 1) | .[0] | [.id, .digest] | @tsv')
  [[ "$id" =~ ^[0-9]+$ && "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]
  gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > "$file.zip"
  echo "${digest#sha256:}  $file.zip" | sha256sum -c -
  echo "${digest#sha256:}" > "$file.digest"
}
if [[ -z "${IPA_RUN:-}" ]]; then
  test -z "${USB_PORT_RUN:-}${USB_TREE_RUN:-}"
  exit 0
fi
fetch_ipa_artifact "$IPA_RUN" cloverlte-ipa2 ipa
if [[ "$IPA_RUN" == 52451445706-1 ]]; then
  test "$(cat ipa.digest)" = 14315997b56b5b652f5af551694644962ccfa19675425724d49cafa20fc25421
fi
if [[ -n "${USB_PORT_RUN:-}" ]]; then
  fetch_ipa_artifact "$USB_PORT_RUN" clover-port usb-port
  # The previous combined module has the same ABI and source parameter
  # but can source power into a dual-role dock before sink negotiation.
  commit=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/${USB_PORT_RUN%-*}/attempts/${USB_PORT_RUN#*-}" --jq .head_sha)
  [[ "$commit" =~ ^[0-9a-f]{40}$ ]]
  gh api "repos/$GITHUB_REPOSITORY/git/trees/$commit?recursive=1" > usb-source.json
  for file in kernel/usb/{clover-boost.c,clover-boost.h,clover-sink.c,pdphy-rx.patch,Makefile,build.sh}; do
    blob=$(jq -er --arg file "$file" '.tree[] | select(.path == $file) | .sha' usb-source.json)
    if [[ "$blob" != "$(git -C "$GITHUB_WORKSPACE" rev-parse "HEAD:$file")" ]]; then
      echo "Rebuild usb_port_run for the current $file" >&2
      exit 1
    fi
  done
  for key in release source.txt; do
    unzip -p ipa.zip "$key" > "ipa.$key"
    unzip -p usb-port.zip "$key" | cmp "ipa.$key" -
  done
  # Only install the combined driver. Exclude both test controllers.
  unzip -p usb-port.zip clover-pd.ko > clover-pd.ko
  unzip -p usb-port.zip SHA256SUMS | grep -E '^[a-f0-9]{64}  clover-pd\.ko$' | sha256sum -c -
fi
if [[ -n "${USB_TREE_RUN:-}" ]]; then
  test -n "${USB_PORT_RUN:-}"
  fetch_ipa_artifact "$USB_TREE_RUN" cloverlte-diagnostic-trees usb-tree
fi
