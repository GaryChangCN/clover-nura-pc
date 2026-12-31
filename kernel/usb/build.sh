#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "$(uname -m)" = aarch64
[[ "$USB_ABI_RUN" =~ ^[0-9]+-[0-9]+$ ]]
run=${USB_ABI_RUN%-*}
api="repos/$GITHUB_REPOSITORY/actions"
abi="$RUNNER_TEMP/abi"
out="$RUNNER_TEMP/clover-port"
mkdir "$abi" "$out"
gh api "$api/runs/$run/attempts/${USB_ABI_RUN#*-}" | jq -e --arg repo "$GITHUB_REPOSITORY" '
  .head_repository.full_name == $repo and .path == ".github/workflows/ipa2.yml" and
  .event == "workflow_dispatch" and .head_branch == "main" and .conclusion == "success"'
gh api "$api/runs/$run/artifacts" > "$abi/meta"
read -r id digest < <(jq -er --arg name "clover-usb-abi-$USB_ABI_RUN" '
  [.artifacts[] | select(.name == $name and .expired == false)] |
  select(length == 1) | .[0] | [.id, .digest] | @tsv' "$abi/meta")
[[ "$digest" =~ ^sha256:[a-f0-9]{64}$ ]]
gh api "$api/artifacts/$id/zip" > "$abi/abi.zip"
echo "${digest#sha256:}  $abi/abi.zip" | sha256sum -c -
unzip -q "$abi/abi.zip" config Module.symvers release source.txt -d "$abi"
unset GH_TOKEN
export ARCH=arm64 LLVM=1 LOCALVERSION= KBUILD_BUILD_USER=clover KBUILD_BUILD_HOST=actions
cd linux
test "$(git rev-parse HEAD)" = "$(cat "$abi/source.txt")"
git apply --unidiff-zero ../kernel/msft-vendor-unlock.patch
if grep -qx CONFIG_VIDEO_OV13855=m "$abi/config"; then
  git apply --unidiff-zero ../kernel/camera/Kbuild.patch
  git apply --unidiff-zero ../kernel/camera/camss-660.patch
  cp ../kernel/camera/{ov13855,s5k5e8}.c drivers/media/i2c/
fi
cp "$abi/config" .config
make -s olddefconfig
cmp "$abi/config" .config
make -sj"$(nproc)" modules_prepare
rel=$(cat "$abi/release")
test "$rel" = "$(make -s kernelrelease)"
test "${rel#*-clover-ipa2-}" = "$USB_ABI_RUN"
cp "$abi/Module.symvers" .
make -j"$(nproc)" M="$GITHUB_WORKSPACE/kernel/usb" modules
cp ../kernel/usb/clover-port.ko "$abi"/{release,source.txt} "$out/"
cd "$out"
test "$(modinfo -F vermagic ./clover-port.ko | cut -d' ' -f1)" = "$rel"
sha256sum clover-port.ko release source.txt > SHA256SUMS
