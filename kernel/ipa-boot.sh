#!/sbin/openrc-run
# One-shot guard for the SDM660 IPA 2.6L startup handshake.
description="Keep Clover IPA awake until the modem data interface is ready"

depend() {
    after udev-settle msm-firmware-loader-unpack tqftpserv diag-router
    before rmtfs
}

mark() {
    local now rest
    read -r now rest < /proc/uptime
    echo "$now $*" >> /run/clover-ipa-boot.log
}

wait_for_modem() {
    local i=0 stable=0
    # No QMI commands here. Opening a data session is a user action.
    while [ "$i" -lt 25 ]; do
        if [ -e "$net/rmnet_ipa0" ] && [ -e "$net/wlan0" ]; then
            stable=$((stable + 1))
            if [ "$stable" -ge 3 ]; then
                mark "rmnet and Wi-Fi ready"
                return
            fi
        else
            stable=0
        fi
        sleep 1
        i=$((i + 1))
    done
    mark "timeout waiting for rmnet and Wi-Fi"
}

release_ipa() {
    if echo auto > "$ipa/power/control"; then
        mark "runtime PM restored"
    else
        mark "runtime PM restore failed"
    fi
}

start() {
    local ipa=/sys/bus/platform/devices/147c0000.ipa net=/sys/class/net
    [ "$(tr -d '\000' < /proc/device-tree/model)" = 'Xiaomi Mi Pad 4 LTE' ] || return 0
    [ -r "$ipa/version" ] && [ "$(cat "$ipa/version")" = 2.6L ] || return 0
    [ ! -e "$net/rmnet_ipa0" ] || return 0
    [ "$(cat "$ipa/power/control")" = auto ] || return 0
    if ! echo on > "$ipa/power/control"; then
        mark "cannot hold IPA power"
        return 0
    fi
    mark "holding IPA before rmtfs"
    # rmtfs must start before the interfaces can appear. Don't block OpenRC.
    (
        trap 'release_ipa' EXIT
        trap 'exit 0' INT TERM HUP
        wait_for_modem
    ) </dev/null >/dev/null 2>&1 &
    return 0
}
