#!/bin/sh
# Exercise the OpenRC startup guard against a temporary sysfs tree.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
trap 'rm -r "$tmp"' EXIT
ipa="$tmp/sys/bus/platform/devices/147c0000.ipa"
net="$tmp/sys/class/net"
model="$tmp/proc/device-tree/model"
log="$tmp/run/clover-ipa-boot.log"
mkdir -p "$ipa/power" "$net" "$tmp/proc/device-tree" "$tmp/run"
sed -e 's|/sys/|"$tmp"/sys/|g' -e 's|/proc/device-tree/|"$tmp"/proc/device-tree/|g' \
    -e 's|/run/|"$tmp"/run/|g' -e 's|/proc/uptime|"$tmp"/proc/uptime|g' \
    kernel/ipa-boot.sh > "$tmp/service"
. "$tmp/service"
echo '12.0 0' > "$tmp/proc/uptime"
echo auto > "$ipa/power/control"
echo 2.6L > "$ipa/version"
echo 'Xiaomi Mi Pad 4 Plus' > "$model"
start
wait
test ! -f "$log"
printf 'Xiaomi Mi Pad 4 LTE\000' > "$model"
echo 4.0 > "$ipa/version"
start
wait
test ! -f "$log"
echo 2.6L > "$ipa/version"
touch "$net/rmnet_ipa0"
start
wait
test ! -f "$log"
rm "$net/rmnet_ipa0"
echo on > "$ipa/power/control"
start
wait
test ! -f "$log"
echo auto > "$ipa/power/control"
sleep() {
    test "$(cat "$ipa/power/control")" = on || exit 1
    if [ "$ready" = yes ]; then touch "$net/rmnet_ipa0" "$net/wlan0"; fi
}
ready=no
start
wait
grep -q 'timeout' "$log"
test "$(cat "$ipa/power/control")" = auto
ready=yes
start
wait
grep -q 'rmnet and Wi-Fi ready' "$log"
test "$(cat "$ipa/power/control")" = auto
test "$(grep -c 'runtime PM restored' "$log")" = 2
echo 'IPA boot checks passed'
