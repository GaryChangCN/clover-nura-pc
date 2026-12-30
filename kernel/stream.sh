#!/usr/bin/env bash
# Run on the host. The destination is a non-root SSH host with a pinned host key.
set -euo pipefail
run=${1:?Actions run ID}
attempt=${2:?Actions attempt}
host=${3:?tablet SSH host alias}
[[ $run =~ ^[0-9]+$ && $attempt =~ ^[0-9]+$ && $host != -* ]]
repo=$(gh repo view --json nameWithOwner --jq .nameWithOwner)
tag=$run-$attempt
api="repos/$repo/actions/runs/$run"
test "$(gh api "$api" --jq '.path + " " + .conclusion')" = '.github/workflows/ipa2.yml success'
meta=$(gh api "$api/artifacts" --jq ".artifacts[] | select(.name == \"cloverlte-ipa2-$tag\" and .expired == false) | [.id,.digest] | @tsv")
read -r id digest <<<"$meta"
[[ $id =~ ^[0-9]+$ && $digest =~ ^sha256:[a-f0-9]{64}$ ]]
remote() { ssh -F "${CLOVER_SSH_CONFIG:-$HOME/.ssh/config}" -o StrictHostKeyChecking=yes -o BatchMode=yes "$host" "$@"; }
dest=".clover-ipa2-$tag"
remote "set -eu; umask 077; dev=\$(findmnt -no SOURCE /); disk=\$(lsblk -ndo PKNAME \"\$dev\"); test \"\$(cat /sys/block/\$disk/device/type)\" = SD; test \"\$(stat -c %d .)\" = \"\$(stat -c %d /)\"; mkdir '$dest'"
gh api "repos/$repo/actions/artifacts/$id/zip" | remote "umask 077; cat > '$dest/artifact.zip'"
remote "cd '$dest' && echo '${digest#sha256:}  artifact.zip' | sha256sum -c -"
printf 'Verified on tablet: %s/artifact.zip %s %s\n' "$dest" "$digest" "$tag"
