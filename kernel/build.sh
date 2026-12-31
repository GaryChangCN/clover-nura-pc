#!/usr/bin/env bash
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
test "$(uname -m)" = aarch64
export ARCH=arm64 LLVM=1 LOCALVERSION= KBUILD_BUILD_USER=clover KBUILD_BUILD_HOST=actions
out="$PWD/dist"
stage="$RUNNER_TEMP/modules"
mkdir -p "$out" "$stage"
cp kernel/config-sdm660 linux/.config
cd linux
git rev-parse HEAD > "$out/source.txt"
# WCN3990 firmware replies can be shorter than the MSFT vendor prefix on
# the second power-up. The pinned kernel leaks hdev->lock on that path.
git apply --unidiff-zero ../kernel/msft-vendor-unlock.patch
git apply --unidiff-zero ../kernel/ipa-header-owner.patch
scripts/config --set-str LOCALVERSION "-clover-ipa2-${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}" \
  -d LOCALVERSION_AUTO -d WERROR -d DEBUG_INFO -d DEBUG_INFO_BTF -d DEBUG_INFO_BTF_MODULES \
  -d DEBUG_INFO_DWARF5 -e DEBUG_INFO_NONE -e QCOM_BAM_DMA -m QCOM_IPA -m RMNET
if [[ ${CLOVER_TEST_CPUFREQ:-false} = true ]]; then
  git apply --unidiff-zero ../kernel/sdm660-cpufreq.patch
  git apply --unidiff-zero ../kernel/clover-mclk-retry.patch
  scripts/config -e QCOM_SPM -m QCOM_CPRH -m ARM_QCOM_CPUFREQ_OSM
fi
if [[ ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
  CLOVER_TEST_CAMERA_BUS=true
  git apply --unidiff-zero ../kernel/camera/Kbuild.patch
  git apply --unidiff-zero ../kernel/camera/camss-660.patch
  cp ../kernel/camera/{ov13855,s5k5e8}.c drivers/media/i2c/
  scripts/config -m VIDEO_OV13855 -m VIDEO_S5K5E8
fi
if [[ ${CLOVER_TEST_CAMERA_BUS:-false} = true ]]; then
  scripts/config -m I2C_QCOM_CCI
fi
if [[ ${CLOVER_TEST_VOICE:-false} = true ]]; then
  test "${CLOVER_TEST_SPEAKERS:-false}" = true
  bash ../kernel/q6voice.sh
  scripts/config -m SND_SOC_QDSP6_Q6VOICE
fi
make -s olddefconfig
if [[ ${CLOVER_TEST_CPUFREQ:-false} = true ]]; then
  for option in QCOM_SPM=y QCOM_CPRH=m ARM_QCOM_CPUFREQ_OSM=m CPU_FREQ_DEFAULT_GOV_SCHEDUTIL=y QCOM_TSENS=y CPU_FREQ_THERMAL=y; do
    grep -x "CONFIG_$option" .config || { echo "Missing $option"; exit 1; }
  done
fi
for option in MMC_BLOCK=y MMC_SDHCI_MSM=y EXT4_FS=y RD_ZSTD=y QCOM_BAM_DMA=y QCOM_IPA=m RMNET=m QCOM_Q6V5_MSS=m DRM_MSM=m DRM_PANEL_NOVATEK_NT51021=m TOUCHSCREEN_EDT_FT5X06=m; do
  grep -x "CONFIG_$option" .config || { echo "Missing $option"; exit 1; }
done
cp .config "$out/config"
dt=qcom/sdm660-xiaomi-clover.dtb
if [[ ${CLOVER_TREES_ONLY:-false} = true ]]; then
  make -j"$(nproc)" "$dt"
  cp "arch/arm64/boot/dts/$dt" "$out/reference.dtb"
fi
if [[ ${CLOVER_TEST_CAMERA_BUS:-false} = true ]]; then
  grep -qx CONFIG_I2C_QCOM_CCI=m .config
  grep -qx CONFIG_VIDEO_QCOM_CAMSS=m .config
  cat ../kernel/clover-camera-bus.dtsi >> "arch/arm64/boot/dts/${dt%.dtb}.dts"
fi
if [[ ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
  grep -qx CONFIG_VIDEO_OV13855=m .config
  grep -qx CONFIG_VIDEO_S5K5E8=m .config
  cat ../kernel/clover-camera-sensors.dtsi >> "arch/arm64/boot/dts/${dt%.dtb}.dts"
  make -j"$(nproc)" drivers/media/i2c/{ov13855,s5k5e8}.o drivers/i2c/busses/i2c-qcom-cci.o
  make -j"$(nproc)" drivers/media/platform/qcom/camss/{camss,camss-vfe,camss-ispif}.o
fi
if [[ ${CLOVER_TEST_SPEAKERS:-false} = true ]]; then
  grep -qx CONFIG_SND_SOC_TAS2557=m .config
  if [[ ${CLOVER_TREES_ONLY:-false} = true && ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
    make -j"$(nproc)" "$dt"
    cp "arch/arm64/boot/dts/$dt" "$out/cameras.dtb"
  fi
  cat ../kernel/clover-speakers.dtsi >> "arch/arm64/boot/dts/${dt%.dtb}.dts"
  if [[ ${CLOVER_TEST_VOICE:-false} = true ]]; then
    grep -qx CONFIG_SND_SOC_QDSP6_Q6VOICE_DAI=m .config
    cat ../kernel/clover-voice.dtsi >> "arch/arm64/boot/dts/${dt%.dtb}.dts"
  fi
fi
if [[ ${CLOVER_TEST_USB:-false} = true ]]; then
  for option in USB_DWC3_DUAL_ROLE USB_DWC3_QCOM USB_ROLE_SWITCH USB_XHCI_PLATFORM USB_STORAGE USB_HID HID HID_GENERIC INPUT_EVDEV; do
    grep -qx "CONFIG_$option=y" .config
  done
  cat ../kernel/usb/clover-usb.dtsi >> "arch/arm64/boot/dts/${dt%.dtb}.dts"
fi
make -j"$(nproc)" "$dt"
cp "arch/arm64/boot/dts/$dt" "$out/clover.dtb"
tree="$out/clover.dtb"
if [[ ${CLOVER_TEST_CPUFREQ:-false} = true ]]; then
  osm=/soc@0/cpufreq@179c1000
  cpr=/soc@0/power-controller@179c4000
  test "$(fdtget "$tree" "$osm" compatible)" = qcom,sdm660-cpufreq-hw
  test "$(fdtget "$tree" "$cpr" compatible)" = qcom,sdm660-cprh
  # DT unit addresses are MPIDRs, not Linux logical CPU numbers.
  for id in 0 1 2 3 100 101 102 103; do
    if (( id >= 100 )); then
      domain=1 thread=0
    else
      domain=0 thread=1
    fi
    test "$(fdtget "$tree" "/cpus/cpu@$id" qcom,freq-domain)" = "$(fdtget "$tree" "$osm" phandle) $domain"
    test "$(fdtget "$tree" "/cpus/cpu@$id" power-domains)" = "$(fdtget "$tree" "$cpr" phandle) $thread"
  done
  for zone in cpu{0..3} pwr-cluster; do
    fdtget "$tree" "/thermal-zones/$zone-thermal/cooling-maps/map0" cooling-device
  done
fi
if [[ ${CLOVER_TEST_USB:-false} = true ]]; then
  usb=/soc@0/usb@a800000
  test "$(fdtget "$tree" "$usb" dr_mode)" = otg
  test "$(fdtget "$tree" "$usb" role-switch-default-mode)" = peripheral
  fdtget "$tree" "$usb" usb-role-switch
  test "$(fdtget "$tree" "$usb" maximum-speed)" = high-speed
fi
test "$(fdtget "$tree" / model)" = 'Xiaomi Mi Pad 4 LTE'
test "$(fdtget "$tree" / compatible)" = 'xiaomi,clover-lte qcom,sdm660'
if [[ ${CLOVER_TEST_CAMERA_BUS:-false} = true ]]; then
  camss=/soc@0/camss@ca00020
  cci=/soc@0/cci@ca0c000
  test "$(fdtget "$tree" "$camss" status)" = okay
  test "$(fdtget "$tree" "$cci" status)" = okay
  top=$(fdtget "$tree" "$cci" power-domains)
  test "$(fdtget "$tree" "$camss" power-domains)" = "${top% *} 4 ${top% *} 5 $top"
  test "$(fdtget "$tree" "$camss" assigned-clocks)" = "${top% *} 14"
  test "$(fdtget "$tree" "$camss" assigned-clock-rates)" = 200000000
  rpm=/remoteproc/glink-edge/rpm-requests
  test "$(fdtget "$tree" "$camss" vdda-supply)" = "$(fdtget "$tree" "$rpm/regulators-1/l1" phandle)"
  test "$(fdtget "$tree" "$camss" vdd_sec-supply)" = "$(fdtget "$tree" "$rpm/regulators-0/l1" phandle)"
  for port in 0 1; do
    test "$(fdtget "$tree" "$cci/i2c-bus@$port" reg)" = "$port"
    if [[ ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
      if [[ $port = 0 ]]; then
        unit=36 phy=0 chip=ovti,ov13855 lanes="0 1 2 3"
      else
        unit=18 phy=2 chip=samsung,s5k5e8 lanes="0 1"
      fi
      sensor="$cci/i2c-bus@$port/camera@$unit"
      endpoint="$camss/ports/port@$phy/endpoint"
      test "$(fdtget "$tree" "$sensor" compatible)" = "$chip"
      test "$(fdtget "$tree" "$sensor" assigned-clock-rates)" = 24000000
      test "$(fdtget "$tree" "$endpoint" data-lanes)" = "$lanes"
      test "$(fdtget "$tree" "$endpoint" remote-endpoint)" = "$(fdtget "$tree" "$sensor/port/endpoint" phandle)"
      test "$(fdtget "$tree" "$sensor/port/endpoint" remote-endpoint)" = "$(fdtget "$tree" "$endpoint" phandle)"
    else
      test -z "$(fdtget -l "$tree" "$cci/i2c-bus@$port")"
    fi
  done
fi
if [[ ${CLOVER_TEST_SPEAKERS:-false} = true ]]; then
  bus=/soc@0/i2c@c1b6000
  test "$(fdtget "$tree" "$bus" status)" = okay
  for unit in 4c 4e; do
    test "$(fdtget "$tree" "$bus/audio-codec@$unit" firmware-name)" = tas2557s_uCDSP.bin
  done
  test "$(fdtget "$tree" "$bus/audio-codec@4c" ti,channel)" = 0
  test "$(fdtget "$tree" "$bus/audio-codec@4e" ti,channel)" = 1
  test "$(fdtget "$tree" /sound/pri-mi2s-dai-link/codec sound-dai)" = \
    "$(fdtget "$tree" "$bus/audio-codec@4c" phandle) $(fdtget "$tree" "$bus/audio-codec@4e" phandle)"
fi
dtc -q -I dtb -O dts "$tree" > "$out/clover.dts"
if [[ ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
  # CAMSS waits for every referenced sensor. Allow isolated probes without
  # rebuilding or mixing releases if one sensor does not acknowledge its ID.
  variants="$RUNNER_TEMP/camera-trees"
  mkdir "$variants"
  for side in front rear; do
    if [[ $side = rear ]]; then
      other=front port=1 phy=2 unit=18
    else
      other=rear port=0 phy=0 unit=36
    fi
    file="$variants/$side.dtb"
    cp "$tree" "$file"
    fdtput -r "$file" "$cci/i2c-bus@$port/camera@$unit" "$camss/ports/port@$phy" \
      "/regulator-camera-$other-avdd" "/regulator-camera-$other-dvdd"
    test -z "$(fdtget -l "$file" "$cci/i2c-bus@$port")"
    test "$(fdtget -l "$file" "$camss/ports" | wc -l)" = 1
    test "$(fdtget "$file" / model)" = 'Xiaomi Mi Pad 4 LTE'
  done
  (cd "$variants" && sha256sum *.dtb > SHA256SUMS)
fi
for key in 'boe,tv080wum-nx2' 'touchscreen@38' 'qcom,sdm630-ipa'; do grep -F "$key" "$out/clover.dts"; done
for name in ipa@147c0000 dma-controller@14784000; do
  fdtget -l "$tree" / | grep '^soc' | while read -r soc; do
    fdtget "$tree" "/$soc/$name" status 2>/dev/null || true
  done | grep -x okay
done
if [[ ${CLOVER_TREES_ONLY:-false} = true ]]; then
  cd "$out"
  sha256sum *.dtb clover.dts config source.txt > SHA256SUMS
  exit 0
fi
if [[ ${CLOVER_TEST_CPUFREQ:-false} = true ]]; then
  make -j"$(nproc)" drivers/pmdomain/qcom/cprh.o drivers/cpufreq/qcom-cpufreq-osm.o \
    sound/soc/codecs/msm8916-wcd-digital.o
fi
make -j"$(nproc)" Image.gz modules
rel=$(make -s kernelrelease)
echo "$rel" | tee "$out/release"
test "${rel#*-clover-ipa2-}" = "${GITHUB_RUN_ID}-${GITHUB_RUN_ATTEMPT}"
make -s -j"$(nproc)" INSTALL_MOD_PATH="$stage" INSTALL_MOD_STRIP=1 modules_install
dir="$stage/lib/modules/$rel"
unlink "$dir/build" || true
if test -L "$dir/source"; then unlink "$dir/source"; fi
if [[ ${CLOVER_TEST_USB:-false} = true ]]; then
  mkdir "$RUNNER_TEMP/usb-abi"
  cp Module.symvers "$out"/{config,release,source.txt} "$RUNNER_TEMP/usb-abi/"
  grep -w usb_role_switch_set_role Module.symvers
fi
depmod -b "$stage" -F System.map "$rel"
if [[ ${CLOVER_TEST_CPUFREQ:-false} = true ]]; then
  for mod in cpr-common cprh qcom-cpufreq-osm; do
    test "$(modinfo -b "$stage" -k "$rel" -F vermagic "$mod" | cut -d' ' -f1)" = "$rel"
  done
fi
if [[ ${CLOVER_TEST_CAMERA_SENSORS:-false} = true ]]; then
  for mod in ov13855 s5k5e8 i2c-qcom-cci qcom-camss; do
    test "$(modinfo -b "$stage" -k "$rel" -F vermagic "$mod" | cut -d' ' -f1)" = "$rel"
  done
fi
grep 'sdm630-ipa' "$dir/modules.alias"
cp arch/arm64/boot/Image.gz "$out/Image.gz"
tar -C "$stage" -cf "$out/modules.tar" "lib/modules/$rel"
cd "$out"
sha256sum Image.gz clover.dtb clover.dts config release source.txt modules.tar > SHA256SUMS
ls -lh
