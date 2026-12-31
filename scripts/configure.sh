#!/usr/bin/env bash
set -euo pipefail
root=${1:?mounted image}
mountpoint -q "$root"
test -e "$root/usr/share/wayland-sessions/labwc.desktop"
# On removable media, package triggers must never deploy Linux to the eMMC.
# The device package sets this to true even when / lives on an SD card.
printf '\n%s\n' 'deviceinfo_flash_kernel_on_update="false"' >> "$root/etc/deviceinfo"
chroot "$root" /bin/sh -ec '
    . /usr/share/boot-deploy/boot-deploy-functions.sh
    source_deviceinfo
    source_boot_deploy_config
    test "$deviceinfo_flash_kernel_on_update" = false
'

chroot "$root" passwd -l user
grep -Eq "^root:[!*]" "$root/etc/shadow"
grep -Eq "^user:[!*]" "$root/etc/shadow"
chroot "$root" id -nG user | grep -qw wheel
install -Dm755 desktop/clover-display "$root/etc/init.d/clover-display"
ln -sfn /etc/init.d/clover-display "$root/etc/runlevels/default/clover-display"
for service in dbus elogind bluetooth networkmanager iio-sensor-proxy tinydm; do
  test -f "$root/etc/init.d/$service"
  ln -sfn "/etc/init.d/$service" "$root/etc/runlevels/default/$service"
done
# OpenRC console installs no desktop session bus. Share one with every GUI app.
sessions="$root/usr/share/wayland-sessions"
test -x "$root/usr/bin/dbus-run-session"
test -x "$root/usr/bin/gdbus"
sed 's/^Exec=labwc$/Exec=dbus-run-session -- labwc/' "$sessions/labwc.desktop" > "$sessions/clover-labwc.desktop"
grep -qx 'Exec=dbus-run-session -- labwc' "$sessions/clover-labwc.desktop"
chroot "$root" tinydm-set-session -f -s /usr/share/wayland-sessions/clover-labwc.desktop
# Keep partial redraws on Adreno 512. Select implicit sync before labwc
# creates the wlroots renderer. See docs/bring-up.md for the device test.
install -d "$root/etc/tinydm.d/env-wayland.d"
printf '%s\n' 'export WLR_RENDER_NO_EXPLICIT_SYNC=1' > "$root/etc/tinydm.d/env-wayland.d/90-clover-render.sh"
if grep -q "^seat:" "$root/etc/group"; then chroot "$root" addgroup user seat; fi
install -Dm755 desktop/autostart "$root/etc/xdg/labwc/autostart"
install -Dm644 desktop/50-clover-audio.conf "$root/etc/pipewire/pipewire.conf.d/50-clover-audio.conf"
install -Dm644 desktop/51-clover-speaker.conf "$root/etc/wireplumber/wireplumber.conf.d/51-clover-speaker.conf"
for bin in pipewire pipewire-pulse wireplumber wpctl pactl pacat secret-tool gnome-keyring-daemon dbus-daemon gdbus timeout pw-dump gst-launch-1.0 pkexec reboot-mode cam; do test -x "$root/usr/bin/$bin"; done
test -f "$root/usr/lib/gstreamer-1.0/libgstlibcamera.so"
# The stock card has no speaker. Marking its only output unavailable
# disables the whole duplex profile, including the internal microphone.
ucm="$root/usr/share/alsa/ucm2/Xiaomi/clover/HiFi.conf"
sed -i '/SectionDevice\."Headphones"/,/^}/{ /JackControl/d; }
        /SectionDevice\."Headset Mic"/,/^}/s/JackControl "Headset Jack"/JackControl "Mic Jack"/
        /SectionDevice\."Headset Mic"/,/^}/s/"Microphone"/"Mic"/' "$ucm"
grep -q 'JackControl "Mic Jack"' "$ucm"
cat desktop/clover-speaker.conf >> "$ucm"
sed -i "/^BootSequence /a\\    cset \"name='ADC1 Volume' 3\"" "${ucm%/*}/clover.conf"
grep -Fq "name='ADC1 Volume' 3" "${ucm%/*}/clover.conf"
# Enable the controller again after cold boot. BlueZ maintains the pairing database.
sed -i -E 's/^#?AutoEnable[[:space:]]*=.*/AutoEnable=true/' "$root/etc/bluetooth/main.conf"
ls -l "$root/boot/"
cat "$root/etc/fstab"
test "$(fdtget "$root/boot/sdm660-xiaomi-clover.dtb" / model)" = "Xiaomi Mi Pad 4 LTE"
test -x "$root/usr/bin/labwc"
test -x "$root/usr/bin/bluetoothctl"
install -Dm644 desktop/rc.xml "$root/etc/xdg/labwc/rc.xml"
cat > "$root/etc/xdg/labwc/environment" <<'ENV'
QT_QPA_PLATFORM=wayland
QT_QPA_PLATFORMTHEME=lxqt
XDG_CURRENT_DESKTOP=labwc
TERMINAL=/usr/bin/foot
XMODIFIERS=@im=fcitx
GTK_IM_MODULE=wayland
QT_IM_MODULE=wayland
ENV
# Do not share host keys or allow SSH password login in public images.
rm -f "$root"/etc/ssh/ssh_host_*key*
# Listen on USB and LAN even if the address is assigned after sshd starts.
sed -i '1iAddressFamily any\nListenAddress 0.0.0.0:22\nListenAddress [::]:22\nAuthenticationMethods publickey\nPubkeyAuthentication yes\nPasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitRootLogin no' "$root/etc/ssh/sshd_config"
grep -Eq 'tcp dport 22 accept' "$root/etc/nftables.d/50_sshd.nft"
grep -Fq 'include "/etc/nftables.d/*.nft"' "$root/etc/nftables.nft"
for bin in curl git htop ssh scp sftp lxqt-config swaybg python3 alacritty foot firefox wlr-randr fcitx5 fcitx5-remote rime_deployer nm-connection-editor pcmanfm-qt nm-applet lxqt-policykit-agent nmtui; do
    test -x "$root/usr/bin/$bin" || { echo "Missing $bin"; exit 1; }
done
test -L "$root/etc/runlevels/default/sshd" || ln -s /etc/init.d/sshd "$root/etc/runlevels/default/sshd"
test -e "$root/etc/init.d/sshd"
chroot "$root" /usr/bin/htop --version
chroot "$root" /usr/bin/git --version
chroot "$root" /usr/bin/curl --version
chroot "$root" /usr/bin/ssh -V
test -s "$root/etc/ssl/certs/ca-certificates.crt"
install -Dm755 "$3/opencode" "$root/usr/local/bin/opencode"
install -Dm644 "$3/opencode.LICENSE" "$root/usr/share/licenses/opencode/LICENSE"
cmp "$3/opencode" "$root/usr/local/bin/opencode"
cmp "$3/opencode.LICENSE" "$root/usr/share/licenses/opencode/LICENSE"
chroot "$root" /lib/ld-musl-aarch64.so.1 --list /usr/local/bin/opencode
test -s "$root/usr/lib/rime-plugins/librime-lua.so"
install -Dm644 desktop/menu.xml "$root/etc/xdg/labwc/menu.xml"
install -d -o 10000 -g 10000 "$root/home/user/.config"
# One link selects a complete Clover userspace generation. Boot, base
# packages and home directories do not participate in this switch.
clover=/usr/local/lib/clover
install -d "$root$clover/slot-a" "$root/usr/local/bin" "$root/usr/local/sbin"
ln -s slot-a "$root$clover/current"
for app in clover-ui clover-rotate clover-wallpaper clover-lte clover-bt-unblock clover-data clover-update; do
  install -m755 "$3/ui/$app" "$root$clover/slot-a/$app"
  case "$app" in
    clover-ui) dest=$clover ;;
    clover-rotate|clover-wallpaper) dest=/usr/local/bin ;;
    *) dest=/usr/local/sbin ;;
  esac
  ln -sfn "$clover/current/$app" "$root$dest/$app"
  chroot "$root" "$dest/$app" --verify
done
chroot "$root" /usr/local/sbin/clover-update --verify > "$root$clover/slot-a/version"
chmod 644 "$root$clover/slot-a/version"
ln -sfn clover-wallpaper "$root/usr/local/bin/clover-bing"
for role in dock settings keyboard touch-check camera sms phone; do
  install -Dm755 scripts/ui.sh "$root/usr/local/bin/clover-$role"
done
chroot "$root" /usr/local/lib/clover/clover-ui --verify
install -Dm755 scripts/ime.sh "$root/usr/local/bin/clover-ime"
# Seed an empty image only. User dictionaries on an existing SD are private.
data=/home/user/.local/share/fcitx5
install -Dm644 desktop/profile "$root/home/user/.config/fcitx5/profile"
install -Dm644 desktop/rime.conf "$root/home/user/.config/fcitx5/conf/rime.conf"
install -Dm644 desktop/classicui.conf "$root/home/user/.config/fcitx5/conf/classicui.conf"
install -d "$root$data/themes/Clover"
install -m644 desktop/Clover/* "$root$data/themes/Clover/"
python3 scripts/rime-ice.py "${2:?Rime Ice archive}" "$root$data/rime"
for dict in base 8105; do test -s "$root$data/rime/cn_dicts/$dict.dict.yaml"; done
install -m644 desktop/default.custom.yaml "$root$data/rime/"
chroot "$root" rime_deployer --build "$data/rime" /usr/share/rime-data "$data/rime/build"
for f in rime_ice.table.bin rime_ice.prism.bin melt_eng.prism.bin; do
    test -s "$root$data/rime/build/$f"
done
chown -R 10000:10000 "$root/home/user/.config/fcitx5" "$root$data"
chown 10000:10000 "$root/home/user/.local" "$root/home/user/.local/share"
test -x "$root/usr/bin/notify-send"
install -Dm755 scripts/firefox.sh "$root/usr/local/bin/clover-firefox"
codec=/usr/local/lib/clover/firefox/libavcodec.so.63
chroot "$root" /sbin/apk info -e ffmpeg-libavcodec=9.1-r1 ffmpeg-libavutil=9.1-r1 ffmpeg-libswresample=9.1-r1
install -Dm755 "$3/venus/libavcodec.so.63" "$root$codec"
cmp "$3/venus/libavcodec.so.63" "$root$codec"
chroot "$root" /usr/bin/ldd "$codec"
for file in COPYING.LGPLv2.1 ffmpeg-9.1.tar.xz ffmpeg-venus.flags ffmpeg-venus.patch; do
  install -Dm644 "$3/venus/$file" "$root/usr/local/share/clover/ffmpeg/$file"
done
install -d "$root/usr/local/share/applications"
# Keep Alpine's package and terminfo intact. Use the Clover build from every
# desktop entry, including the New Terminal action in Alacritty.desktop.
install -Dm755 "$3/ui/alacritty" "$root/usr/local/bin/alacritty"
# Nura's interactive shell searches ~/.local/bin and /usr/bin only.
install -d -o 10000 -g 10000 "$root/home/user/.local" "$root/home/user/.local/bin"
for name in alacritty opencode; do
  ln -sfn "/usr/local/bin/$name" "$root/home/user/.local/bin/$name"
done
for license in LICENSE-APACHE LICENSE-MIT; do
  install -Dm644 "$3/ui/$license" "$root/usr/local/share/licenses/alacritty-clover/$license"
done
install -Dm644 ui/alacritty.patch "$root/usr/local/share/licenses/alacritty-clover/alacritty.patch"
sed 's|^Exec=alacritty|Exec=/usr/local/bin/alacritty|;s|^TryExec=alacritty|TryExec=/usr/local/bin/alacritty|' \
  "$root/usr/share/applications/Alacritty.desktop" > "$root/usr/local/share/applications/Alacritty.desktop"
grep -qx 'Exec=/usr/local/bin/alacritty' "$root/usr/local/share/applications/Alacritty.desktop"
chroot "$root" /usr/local/bin/alacritty --version | grep -F 'alacritty 0.17.0'
install -d -o 10000 -g 10000 "$root/home/user/Projects" "$root/home/user/.config/alacritty" \
  "$root/home/user/.config/pcmanfm-qt" "$root/home/user/.config/pcmanfm-qt/default"
install -m644 -o 10000 -g 10000 desktop/alacritty.toml "$root/home/user/.config/alacritty/alacritty.toml"
fm="$root/home/user/.config/pcmanfm-qt/default/settings.conf"
printf '[System]\nTerminal=foot\n' > "$fm"
chown 10000:10000 "$fm"
printf 'foot.desktop\nAlacritty.desktop\n' > "$root/etc/xdg/xdg-terminals.list"
for entry in Alacritty foot; do test -s "$root/usr/share/applications/$entry.desktop"; done
chroot "$root" /usr/bin/alacritty --version
for entry in 'lxqt-config' 'blueman-manager'; do
  args=
  title='设置'
  if [ "$entry" = blueman-manager ]; then
    args=' bluetooth'
    title='蓝牙设备'
  fi
  cat > "$root/usr/local/share/applications/$entry.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=$title
Exec=/usr/local/bin/clover-settings$args
Icon=$entry
Categories=Settings;HardwareSettings;
EOF
done
sed 's,^Exec=/usr/lib/firefox/firefox,Exec=/usr/local/bin/clover-firefox,' \
  "$root/usr/share/applications/firefox.desktop" > "$root/usr/local/share/applications/firefox.desktop"
grep -q '^Exec=/usr/local/bin/clover-firefox' "$root/usr/local/share/applications/firefox.desktop"
test -x "$root/usr/bin/gdbus"
fontdir=${3:?font source directory}
install -Dm644 "$fontdir/NotoSansSC.ttf" "$root/usr/share/fonts/clover/NotoSansSC.ttf"
install -Dm644 "$fontdir/OFL.txt" "$root/usr/share/licenses/noto-sans-sc/OFL.txt"
install -Dm644 desktop/35-clover-ui.conf "$root/etc/fonts/conf.d/35-clover-ui.conf"
install -Dm644 desktop/foot.ini "$root/etc/xdg/foot/foot.ini"
chroot "$root" /usr/bin/foot --check-config -c /etc/xdg/foot/foot.ini
chroot "$root" fc-cache -f /usr/share/fonts/clover
test "$(chroot "$root" fc-match -f '%{file}' 'sans-serif:lang=zh-cn')" = '/usr/share/fonts/clover/NotoSansSC.ttf'
check_terminal_font() {
  local family
  family=$(chroot "$root" fc-match -f '%{family[0]}' "$1")
  test "$family" = "$2" || { echo "Unexpected font for $1: $family" >&2; exit 1; }
}
check_terminal_font 'monospace' 'JetBrains Mono'
check_terminal_font 'monospace:charset=4e2d' 'Noto Sans Mono CJK SC'
check_terminal_font 'monospace:charset=f115' 'Symbols Nerd Font Mono'
check_terminal_font 'Twemoji' 'Twemoji'
install -Dm755 kernel/ipa-boot.sh "$root/etc/init.d/clover-ipa-boot"
ln -sfn /etc/init.d/clover-ipa-boot "$root/etc/runlevels/boot/clover-ipa-boot"
install -Dm644 desktop/org.clover.Messages.desktop "$root/usr/local/share/applications/org.clover.Messages.desktop"
test -x "$root/usr/local/bin/clover-sms"
install -Dm644 desktop/org.clover.Phone.desktop "$root/usr/local/share/applications/org.clover.Phone.desktop"
test -x "$root/usr/local/bin/clover-phone"
install -Dm644 kernel/clover-lte.desktop "$root/usr/local/share/applications/clover-lte.desktop"
install -Dm755 kernel/mobile-start.sh "$root/etc/local.d/clover-mobile.start"
install -Dm755 kernel/bt-start.sh "$root/etc/local.d/clover-bt.start"
ln -sfn /etc/init.d/local "$root/etc/runlevels/default/local"
install -Dm644 desktop/lxqt.conf "$root/etc/xdg/lxqt/lxqt.conf"
install -Dm644 desktop/lxqt.conf "$root/home/user/.config/lxqt/lxqt.conf"
chown 10000:10000 "$root/home/user/.config/lxqt" "$root/home/user/.config/lxqt/lxqt.conf"

# A keep-data install may only target the untouched, offline image.
chroot "$root" /usr/local/sbin/clover-data --seal-image
