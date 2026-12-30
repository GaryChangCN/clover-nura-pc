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
if [[ -z "${IPA_RUN:-}" ]]; then exit 0; fi
[[ "$IPA_RUN" =~ ^[0-9]+-[0-9]+$ ]]
run="${IPA_RUN%-*}"
api="repos/$GITHUB_REPOSITORY/actions/runs/$run"
gh api "$api" > run.json
jq -e --arg repo "$GITHUB_REPOSITORY" '
  .path == ".github/workflows/ipa2.yml" and .head_repository.full_name == $repo
  and .head_branch == "main" and .event == "workflow_dispatch" and .conclusion == "success"
' run.json >/dev/null
gh api "$api/artifacts" > artifacts.json
read -r id digest < <(jq -er --arg name "cloverlte-ipa2-$IPA_RUN" '
  .artifacts[] | select(.name == $name and .expired == false) | [.id, .digest] | @tsv
' artifacts.json)
[[ "$id" =~ ^[0-9]+$ && "$digest" =~ ^sha256:[0-9a-f]{64}$ ]]
if [[ "$IPA_RUN" == 52451445706-1 ]]; then
  test "$digest" = 'sha256:14315997b56b5b652f5af551694644962ccfa19675425724d49cafa20fc25421'
fi
gh api "repos/$GITHUB_REPOSITORY/actions/artifacts/$id/zip" > ipa.zip
echo "${digest#sha256:}  ipa.zip" | sha256sum -c -
echo "${digest#sha256:}" > ipa.digest
