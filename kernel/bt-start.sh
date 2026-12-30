#!/bin/sh
# OpenRC local.d, only for this tablet's temporary IPA2 BT image.
set -eu
grep -qw 'modprobe.blacklist=hci_uart' /proc/cmdline || exit 0
dt=/sys/firmware/devicetree/base
test "$(tr -d '\000' < "$dt/model")" = 'Xiaomi Mi Pad 4 LTE' || exit 0
test -s "$dt/soc@0/serial@c1af000/bluetooth/local-bd-address" || exit 0
exec > /run/clover-bt.log 2>&1
# The DT already supplies bootmac's address. Avoid another power cycle.
mkdir -p /run/udev/rules.d
ln -sf /dev/null /run/udev/rules.d/90-bootmac-bluetooth.rules
udevadm control --reload
read -r uptime rest < /proc/uptime
delay=$((32 - ${uptime%%.*}))
if [ "$delay" -gt 0 ]; then sleep "$delay"; fi
cat /proc/uptime
# Clear a global soft block before registering hci0 (RFKILL_OP_CHANGE_ALL).
/usr/local/sbin/clover-bt-unblock --unblock
modprobe hci_uart
for i in $(seq 1 12); do
    if bluetoothctl show 2>/dev/null | grep -q 'Powered: yes'; then
        touch /run/clover-bt-ready
        exit 0
    fi
    sleep 1
done
echo 'Controller did not power on' >&2
