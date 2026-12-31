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
git apply --unidiff-zero ../kernel/ipa-header-owner.patch
if grep -qx CONFIG_ARM_QCOM_CPUFREQ_OSM=m "$abi/config"; then
  git apply --unidiff-zero ../kernel/sdm660-cpufreq.patch
  git apply --unidiff-zero ../kernel/clover-mclk-retry.patch
fi
if grep -qx CONFIG_VIDEO_OV13855=m "$abi/config"; then
  git apply --unidiff-zero ../kernel/camera/Kbuild.patch
  git apply --unidiff-zero ../kernel/camera/camss-660.patch
  cp ../kernel/camera/{ov13855,s5k5e8}.c drivers/media/i2c/
fi
if grep -qx CONFIG_SND_SOC_QDSP6_Q6VOICE=m "$abi/config"; then
  bash ../kernel/q6voice.sh
fi
cp "$abi/config" .config
make -s olddefconfig
cmp "$abi/config" .config
make -sj"$(nproc)" modules_prepare
rel=$(cat "$abi/release")
test "$rel" = "$(make -s kernelrelease)"
test "${rel#*-clover-ipa2-}" = "$USB_ABI_RUN"
cp "$abi/Module.symvers" .
# Link the PHY implementation from precisely this kernel into the test
# module. All PD messaging and state transitions stay in the kernel stack.
work="$RUNNER_TEMP/clover-mod"
mkdir "$work"
cp ../kernel/usb/{Makefile,clover-boost.[ch],clover-passive.c,clover-sink.c} "$work/"
# Test-only virtual USB host/device pair. Never installed in the image.
cp drivers/usb/gadget/udc/dummy_hcd.c "$work/"
cp drivers/usb/typec/tcpm/qcom/{qcom_pmic_typec.h,qcom_pmic_typec_pdphy.[ch]} "$work/"
# Drop invalid receive lengths before handing anything to TCPM.
patch -d "$work" -p1 < ../kernel/usb/pdphy-rx.patch
make -j"$(nproc)" M="$work" modules
cp "$work"/{clover-port,clover-pd,dummy_hcd}.ko "$abi"/{release,source.txt} "$out/"
cd "$out"
for module in clover-port clover-pd dummy_hcd; do
  test "$(modinfo -F vermagic "./$module.ko" | cut -d' ' -f1)" = "$rel"
done
sha256sum clover-port.ko clover-pd.ko dummy_hcd.ko release source.txt > SHA256SUMS
