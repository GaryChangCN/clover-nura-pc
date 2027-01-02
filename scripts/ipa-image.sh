#!/usr/bin/env bash
# The second boot image uses the same fresh ext4 UUID as the distribution boot.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
[[ "$IPA_RUN" =~ ^[0-9]+-[0-9]+$ ]]
root="$RUNNER_TEMP/root"
mountpoint -q "$root"
# Compile the boot guard separately from the user-space update slots.
mkdir "$RUNNER_TEMP/stability"
docker run --rm -v "$PWD/kernel/stability.rs:/src/stability.rs:ro" \
  -v "$RUNNER_TEMP/stability:/out" -w /out alpine:edge sh -ec '
    apk add --no-cache rust gcc musl-dev
    rustc --edition 2021 --test /src/stability.rs -o tests
    ./tests
    rustc --edition 2021 -C opt-level=s -C strip=symbols /src/stability.rs -o clover-stability
  '
sudo install -Dm755 "$RUNNER_TEMP/stability/clover-stability" "$root/usr/local/sbin/clover-stability"
# Keep customized inhibitor plugins intact on other base images.
if sudo test -f "$root/etc/sleep-inhibitor.conf" &&
   [[ "$(sudo sha256sum "$root/etc/sleep-inhibitor.conf" | cut -d' ' -f1)" == 41836f219f6f48b9e8c63e001f9ea5e793d278c4c9ca7365d61074b95c848443 ]]; then
  sudo install -m644 kernel/sleep-inhibitor.conf "$root/etc/sleep-inhibitor.conf"
fi
sudo install -Dm755 kernel/stability-start.sh "$root/etc/local.d/clover-stability.start"
sudo chroot "$root" sh -n /etc/local.d/clover-stability.start
sudo chroot "$root" /usr/local/sbin/clover-stability --verify
sudo chroot "$root" test -x /etc/runlevels/default/local
uuid=$(sudo blkid -s UUID -o value "$1")
[[ "$uuid" =~ ^[a-f0-9-]{36}$ ]]
sudo install -d -m 700 "$root/tmp/ipa"
sudo install -m 600 kernel/stage.py "$root/tmp/ipa/stage.py"
sudo mv "$RUNNER_TEMP/ipa.zip" "$root/tmp/ipa/artifact.zip"
if [[ -n "${USB_TREE_RUN:-}" ]]; then
  sudo install -m 600 "$RUNNER_TEMP"/usb-tree.{zip,digest} "$root/tmp/ipa/"
fi
# Isolate /proc and provide only the character devices required by mkinitfs.
sudo unshare --mount --propagation private -- bash -seu -- "$root" "$uuid" "$IPA_RUN" "$(cat "$RUNNER_TEMP/ipa.digest")" <<'RUN'
root=$1
mount -t proc proc "$root/proc"
mount -t tmpfs tmpfs "$root/dev"
for node in null zero urandom random; do
  touch "$root/dev/$node"
  mount --bind "/dev/$node" "$root/dev/$node"
done
chroot "$root" /bin/sh -ec '
  cd /tmp/ipa
  export PATH=/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
  python3 -B - "$@"
' sh "$2" "$3" "$4" <<'PY'
import sys
from pathlib import Path
import stage
uuid, tag, sha = sys.argv[1:]
rel = stage.unpack(Path("artifact.zip"), sha, tag)
if Path("usb-tree.zip").is_file():
    stage.usb_trial_tree(Path("usb-tree.zip"), Path("usb-tree.digest").read_text().strip())
try:
    stage.initramfs(rel)
except Exception:
    if Path("mkinitfs.log").exists():
        print(Path("mkinitfs.log").read_text()[-4500:])
    raise
stage.build_boot(uuid)
(Path("lib/modules") / rel).rename(Path("/usr/lib/modules") / rel)
print("IPA2 module ABI", rel)
PY
RUN
if [[ -n "${USB_PORT_RUN:-}" ]]; then
  rel=$(sudo cat "$root/tmp/ipa/release")
  test "$rel" = "$(modinfo -F vermagic "$RUNNER_TEMP/clover-pd.ko" | cut -d' ' -f1)"
  test -z "$(modinfo -F alias "$RUNNER_TEMP/clover-pd.ko")"
  modinfo -F parmtype "$RUNNER_TEMP/clover-pd.ko" | grep -Fx 'source:bool'
  test "$(sudo fdtget "$root/tmp/ipa/clover.dtb" /soc@0/usb@a800000 dr_mode)" = otg
  sudo fdtget "$root/tmp/ipa/clover.dtb" /soc@0/usb@a800000 usb-role-switch
  test "$(sudo fdtget "$root/tmp/ipa/clover.dtb" /soc@0/usb@a800000 role-switch-default-mode)" = peripheral
  sudo fdtget "$root/tmp/ipa/clover.dtb" /soc@0/spmi@800f000/pmic@0/typec@1300 compatible | grep -Fx xiaomi,clover-pm660-usb
  sudo install -Dm644 "$RUNNER_TEMP/clover-pd.ko" "$root/usr/lib/modules/$rel/extra/clover-pd.ko"
  sudo chroot "$root" depmod "$rel"
  sudo chroot "$root" modprobe -S "$rel" -b -n -v clover-pd source=1 | grep -F 'clover-pd.ko source=1'
  sudo install -Dm755 kernel/usb/otg-start.sh "$root/etc/local.d/clover-usb.start"
  sudo chroot "$root" sh -n /etc/local.d/clover-usb.start
  # Public component archive excludes the ramdisk, firmware and device data.
  ota="$root/tmp/ipa/ota"
  sudo install -d -m700 "$ota"
  sudo cp "$root/tmp/ipa/"{release,Image.gz,clover.dtb} "$RUNNER_TEMP/ui/cloverlte-system-v1.bin" \
    "$RUNNER_TEMP/session/clover-session" "$RUNNER_TEMP/stability/clover-stability" \
    desktop/autostart scripts/ui.sh kernel/{stage.py,bt.py,ipa-boot.sh,usb/otg-start.sh,mobile-start.sh,bt-start.sh,stability-start.sh,sleep-inhibitor.conf} "$ota/"
  sudo cp -a "$root/usr/lib/modules/$rel" "$ota/modules"
  sudo chroot "$root" /usr/local/sbin/clover-update pack-ota /tmp/ipa/ota
  sudo install -m644 "$ota/cloverlte-ota-v2.bin" dist/
  sudo chown "$USER" dist/cloverlte-ota-v2.bin
  sudo install -m644 "$ota/release" "$root/usr/local/lib/clover/slot-a/ota-abi"
  sudo chroot "$root" test -x /etc/runlevels/default/local
fi
sudo cp "$root/tmp/ipa/boot.img" dist/boot-ipa2.img
sudo cp "$root/tmp/ipa/config" dist/ipa2.config
sudo cp "$root/tmp/ipa/release" dist/ipa2.release
sudo chown "$USER" dist/boot-ipa2.img dist/ipa2.config dist/ipa2.release
sudo rm -rf -- "$root/tmp/ipa"
