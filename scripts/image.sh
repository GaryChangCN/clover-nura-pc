#!/usr/bin/env bash
set -euo pipefail
: "${RUNNER_TEMP:?use GitHub Actions}"
work="$HOME/.local/var/pmbootstrap"
pmb="$RUNNER_TEMP/pmbootstrap/pmbootstrap.py"
ports="$work/cache_git/pmaports"
mkdir -p "$work/cache_git" "$HOME/.config" dist
mkdir "$RUNNER_TEMP/session"
docker run --rm -v "$PWD/desktop/session.rs:/src/session.rs:ro" \
  -v "$RUNNER_TEMP/session:/out" -w /out alpine:edge sh -ec '
    apk add --no-cache rust gcc musl-dev
    rustc --edition 2021 --test /src/session.rs -o tests
    ./tests
    rustc --edition 2021 -C opt-level=s -C strip=symbols /src/session.rs -o clover-session
  '
# Build only the browser's libavcodec. Keep the matching LGPL source,
# patch and configure options with the image for rebuilds.
media="$RUNNER_TEMP/venus"
mkdir -p "$media"
cp scripts/ffmpeg-venus.{flags,patch} "$media/"
curl -fL --retry 3 https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz -o "$media/ffmpeg-9.1.tar.xz"
(cd "$media" && echo '9f1578270ebe924fad8309d254b6adbef9a710d0d5a8a78628b94ef01ae0f8ce9286a780901d9aa37f663d26c685acffaa8f4c2d6ffce956a06b6a0928d2cf96  ffmpeg-9.1.tar.xz' | sha512sum -c -)
docker run --rm -v "$media:/build" -w /build alpine:edge sh -ec '
  apk add --no-cache build-base linux-headers libdrm-dev git xz
  tar -xf ffmpeg-9.1.tar.xz
  cd ffmpeg-9.1
  git apply --unidiff-zero ../ffmpeg-venus.patch
  ./configure --extra-cflags=-I/usr/include/libdrm $(cat ../ffmpeg-venus.flags)
  grep -qx "#define CONFIG_H264_V4L2M2M_DECODER 1" config_components.h
  make -j"$(nproc)" libavcodec/libavcodec.so.63
  cp libavcodec/libavcodec.so.63 COPYING.LGPLv2.1 ..
'
checkout() {
  git init -q -b main "$2"
  git -C "$2" remote add origin "https://gitlab.nura.eco/nura/$1.git"
  git -C "$2" fetch -q --depth 1 origin "$3"
  git -C "$2" checkout -q -B main FETCH_HEAD
  git -C "$2" update-ref refs/remotes/origin/main HEAD
  test "$(git -C "$2" rev-parse HEAD)" = "$3"
}
checkout pmbootstrap "$RUNNER_TEMP/pmbootstrap" 1766d7e3661764f159cc9d9dc01f9ea8747582e0
checkout pmaports "$ports" ab4399185192676919fafa55a2e2a30a4833ddf9
cat > "$HOME/.config/pmbootstrap_v3.cfg" <<'CFG'
[pmbootstrap]
device = xiaomi-clover
kernel = cloverlte
user = user
hostname = cloverlte
ui = console
service_manager = openrc
build_pkgs_on_install = False
ssh_keys = False
timezone = Asia/Shanghai
extra_space = 832
[mirrors]
alpine = https://cdn.alpinelinux.org/
pmaports = https://mirror.nura.eco/postmarketos/
CFG
pm() { python3 "$pmb" -y --details-to-stdout "$@"; }
# Fresh runner, use the work directory format of the pinned pmbootstrap.
(cd "$RUNNER_TEMP/pmbootstrap" && python3 -c "import pmb.config; print(pmb.config.work_version)") > "$work/version"
packages=bootmac,dtc,mkbootimg-osm0sis,kmod,util-linux-misc,qmi-utils,libqmi,libqrtr-glib,networkmanager-cli,iproute2,sudo-rs,labwc,alacritty,foot,lxqt-policykit,pcmanfm-qt,qt6-qtwayland,bluez,bluez-openrc,blueman,network-manager-applet,tinydm,elogind,polkit-elogind,mesa-dri-gallium,mesa-egl,xwayland,dbus,dbus-openrc,postmarketos-base-ui-audio,brightnessctl,upower,font-dejavu,font-noto-cjk,fcitx5,fcitx5-rime,rime-plum-data,fcitx5-gtk3,fcitx5-qt,librime-tools,librime-plugin-lua,libnotify,xprop,wlr-randr,wl-clipboard,firefox,adwaita-icon-theme,qt6-qtsvg,libpulse-mainloop-glib,mako,swaybg,grim,lxqt-config,lxqt-qtplugin,breeze-icons,iio-sensor-proxy,iio-sensor-proxy-udev,iio-sensor-proxy-openrc,python3,libcurl,gdk-pixbuf,gtk4.0,gtk4-layer-shell,libnm,fcitx5-gtk4,reboot-mode
packages+=,ca-certificates,curl,git,htop,openssh-client-default,openssh-server-pam,openssh-nftrules,libstdc++
packages+=,pipewire,pipewire-pulse,wireplumber,pulseaudio-utils,libsecret,gnome-keyring,alsa-ucm-conf-qcom-sdm660
packages+=,gstreamer-tools,gst-plugin-pipewire,gst-plugins-base,pipewire-tools,pipewire-spa-libcamera
packages+=,libcamera-tools,libcamera-gstreamer,libcamera-ipa
packages+=,font-jetbrains-mono,font-nerd-fonts-symbols,font-twemoji
# No reusable password or private SSH key in public builds.
password="$(openssl rand -hex 32)"
echo "::add-mask::$password"
pm install --single-partition --no-sparse --no-local-pkgs --password "$password" --add "$packages"
pm shutdown
img="$work/chroot_native/home/pmos/rootfs/xiaomi-clover.img"
mnt="$RUNNER_TEMP/root"
mkdir -p "$mnt"
sudo mount -o loop "$img" "$mnt"
trap 'sudo umount "$mnt"' EXIT
archive="$RUNNER_TEMP/rime-ice.tar.gz"
curl --fail --location --retry 3 -o "$archive" "$(python3 scripts/rime-ice.py --url)"
sudo bash scripts/configure.sh "$mnt" "$archive" "$RUNNER_TEMP"
if [[ -n "${IPA_RUN:-}" ]]; then bash scripts/ipa-image.sh "$img"; fi
rm -f "$archive"
sudo cp -L "$mnt/boot/boot.img" dist/boot.img
sudo chown "$USER" dist/boot.img
test "$(head -c8 dist/boot.img)" = 'ANDROID!'
test "$(stat -c%s dist/boot.img)" -le 67108864
sudo chroot "$mnt" apk info -v | sort > dist/packages.txt
grep '^device-xiaomi-clover-kernel-cloverlte-' dist/packages.txt
sudo umount "$mnt"
trap - EXIT
# Support older recovery e2fsprogs when resizing a freshly written image.
sudo tune2fs -O ^orphan_file,^metadata_csum_seed "$img"
sudo python3 scripts/verify.py dist/boot.img "$img"
if [[ -n "${IPA_RUN:-}" ]]; then
  sudo python3 scripts/verify.py dist/boot-ipa2.img "$img"
fi
sudo e2fsck -fn "$img"
sudo zstd -T0 -4 -c "$img" > dist/rootfs.ext4.zst
cp "$RUNNER_TEMP/ui/cloverlte-system-v1.bin" dist/
cd dist
{
  echo "ui_run=$UI_RUN"
  echo "session_sha256=$(sha256sum "$RUNNER_TEMP/session/clover-session" | cut -d' ' -f1)"
  echo "firefox_avcodec_sha256=$(sha256sum "$media/libavcodec.so.63" | cut -d' ' -f1)"
  cat "$RUNNER_TEMP/opencode.build"
  echo "ui_zip_sha256=$(cat "$RUNNER_TEMP/ui/zip.digest")"
  echo "ui_tree=$(cat "$RUNNER_TEMP/ui/source.tree")"
  echo "alacritty_sha256=$(sha256sum "$RUNNER_TEMP/ui/alacritty" | cut -d' ' -f1)"
  echo "ui_sha256=$(sha256sum "$RUNNER_TEMP/ui/clover-ui" | cut -d' ' -f1)"
  for service in rotate wallpaper lte bt-unblock data update; do
    echo "${service}_sha256=$(sha256sum "$RUNNER_TEMP/ui/clover-$service" | cut -d' ' -f1)"
  done
  echo "source=$GITHUB_SHA"
  echo "desktop_run=$GITHUB_RUN_ID-$GITHUB_RUN_ATTEMPT"
  echo "ipa_run=${IPA_RUN:-none}"
  if [[ -n "${IPA_RUN:-}" ]]; then
    echo "ipa_zip_sha256=$(cat "$RUNNER_TEMP/ipa.digest")"
    echo "stability_sha256=$(sha256sum "$RUNNER_TEMP/stability/clover-stability" | cut -d' ' -f1)"
    if [[ -n "${USB_PORT_RUN:-}" ]]; then
      echo "usb_port_run=$USB_PORT_RUN"
      echo "usb_port_zip_sha256=$(cat "$RUNNER_TEMP/usb-port.digest")"
      echo "usb_pd_sha256=$(sha256sum "$RUNNER_TEMP/clover-pd.ko" | cut -d' ' -f1)"
    fi
    if [[ -n "${USB_TREE_RUN:-}" ]]; then
      echo "usb_tree_run=$USB_TREE_RUN"
      echo "usb_tree_zip_sha256=$(cat "$RUNNER_TEMP/usb-tree.digest")"
    fi
    echo "ipa_kernel_commit=36d4d5d5474c8c87fae54d06e3bfd12f0841d032"
  fi
} > build.txt
sha256sum ./* > SHA256SUMS
sha256sum -c SHA256SUMS
