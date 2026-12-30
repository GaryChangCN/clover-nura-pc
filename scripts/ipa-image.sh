#!/usr/bin/env bash
# The second boot image uses the same fresh ext4 UUID as the distribution boot.
set -euo pipefail
test "${GITHUB_ACTIONS:-}" = true
[[ "$IPA_RUN" =~ ^[0-9]+-[0-9]+$ ]]
root="$RUNNER_TEMP/root"
mountpoint -q "$root"
uuid=$(sudo blkid -s UUID -o value "$1")
[[ "$uuid" =~ ^[a-f0-9-]{36}$ ]]
sudo install -d -m 700 "$root/tmp/ipa"
sudo install -m 600 kernel/stage.py "$root/tmp/ipa/stage.py"
sudo mv "$RUNNER_TEMP/ipa.zip" "$root/tmp/ipa/artifact.zip"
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
sudo cp "$root/tmp/ipa/boot.img" dist/boot-ipa2.img
sudo cp "$root/tmp/ipa/config" dist/ipa2.config
sudo cp "$root/tmp/ipa/release" dist/ipa2.release
sudo chown "$USER" dist/boot-ipa2.img dist/ipa2.config dist/ipa2.release
sudo rm -rf -- "$root/tmp/ipa"
