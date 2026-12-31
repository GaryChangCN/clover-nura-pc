#!/bin/sh
# OpenRC local.d, after the normal USB gadget and charger have started.
# Arm detection once. Only the PM660 driver may decide to source VBUS.
set -eu
port=/sys/bus/platform/devices/800f000.spmi:pmic@0:typec@1300
usb=/sys/firmware/devicetree/base/soc@0/usb@a800000
module=/lib/modules/$(uname -r)/extra/clover-pd.ko
test -f "$module" || exit 0
test "$(tr -d '\000' </proc/device-tree/model)" = 'Xiaomi Mi Pad 4 LTE' || exit 0
test -f "$port/of_node/compatible" || exit 0
test "$(tr -d '\000' <"$port/of_node/compatible")" = xiaomi,clover-pm660-usb || exit 0
test -e "$usb/usb-role-switch" || exit 0
test "$(tr -d '\000' <"$usb/dr_mode")" = otg || exit 0
test "$(tr -d '\000' <"$usb/role-switch-default-mode")" = peripheral || exit 0
test ! -L "$port/driver" && test ! -d /sys/module/clover_port || exit 0
test ! -d /sys/module/clover_pd || exit 0

# Respect module blacklists and leave an existing manual configuration alone.
if ! /sbin/modinfo -F parmtype "$module" | grep -qx 'source:bool' ||
   ! /sbin/modprobe -b clover-pd source=1 ||
   ! test -L "$port/driver" ||
   ! test "$(readlink -f "$port/driver")" = /sys/bus/platform/drivers/clover-pd ||
   ! test "$(cat /sys/module/clover_pd/parameters/source)" = Y; then
    logger -t clover-usb 'Automatic OTG detection unavailable. Check the Clover PD module and port binding.'
    exit 1
fi
