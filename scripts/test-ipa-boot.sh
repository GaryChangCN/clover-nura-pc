#!/bin/sh
# Exercise the OpenRC startup guard against a temporary sysfs tree.
set -eu
cd "$(dirname "$0")/.."
tmp=$(mktemp -d)
tmp=$(cd "$tmp" && pwd -P)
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

# Isolate the USB startup hook from real hardware, including on Linux CI.
port="$tmp/sys/bus/platform/devices/800f000.spmi:pmic@0:typec@1300"
usb="$tmp/sys/firmware/devicetree/base/soc@0/usb@a800000"
extra="$tmp/lib/modules/$(uname -r)/extra"
driver="$tmp/sys/bus/platform/drivers/clover-pd"
mkdir -p "$port/of_node" "$usb" "$extra" "$driver" "$tmp/sys/module"
sed -e "s|/sys/|$tmp/sys/|g" -e "s|/proc/device-tree/|$tmp/proc/device-tree/|g" \
    -e "s|/lib/modules/|$tmp/lib/modules/|g" -e "s|/sbin/mod|$tmp/mod|g" \
    -e 's/logger -t clover-usb/echo/' kernel/usb/otg-start.sh > "$tmp/usb"
printf '#!/bin/sh\necho source:bool\n' > "$tmp/modinfo"
cat > "$tmp/modprobe" <<'MOCK'
#!/bin/sh
set -eu
test "$*" = '-b clover-pd source=1'
echo load >> "$tmp/calls"
if [ -e "$tmp/no-bind" ]; then exit 0; fi
ln -s "$driver" "$port/driver"
mkdir -p "$tmp/sys/module/clover_pd/parameters"
echo Y > "$tmp/sys/module/clover_pd/parameters/source"
MOCK
chmod +x "$tmp/modprobe" "$tmp/modinfo"
export tmp port driver
printf 'xiaomi,clover-pm660-usb\000' > "$port/of_node/compatible"
printf 'otg\000' > "$usb/dr_mode"
printf 'peripheral\000' > "$usb/role-switch-default-mode"
touch "$usb/usb-role-switch"
sh "$tmp/usb" # No matching module
touch "$extra/clover-pd.ko"
echo 'Xiaomi Mi Pad 4 Plus' > "$model"
sh "$tmp/usb"
printf 'Xiaomi Mi Pad 4 LTE\000' > "$model"
echo host > "$usb/role-switch-default-mode"
sh "$tmp/usb"
echo peripheral > "$usb/role-switch-default-mode"
mkdir "$tmp/sys/module/clover_port"
sh "$tmp/usb"
rmdir "$tmp/sys/module/clover_port"
test ! -e "$tmp/calls"
touch "$tmp/no-bind"
if sh "$tmp/usb" >/dev/null; then exit 1; fi
rm "$tmp/no-bind"
sh "$tmp/usb"
sh "$tmp/usb" # No reload on repeated starts
test "$(grep -c load "$tmp/calls")" = 2
echo 'USB startup checks passed'
