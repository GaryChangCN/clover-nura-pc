#!/bin/sh
# The mapped touchscreen follows the output. A second matrix rotates taps twice.
set -eu
output=$(wlr-randr | awk '/^DSI-/ {print $1; exit}')
[ -n "$output" ] || exit 1
next=${1:-cycle}
if [ "$next" = cycle ]; then
    current=$(wlr-randr | awk -v out="$output" '/^[^ ]/{active=($1==out)} active && /Transform:/ {print $2; exit}')
    case "$current" in
        normal) next=90 ;;
        90) next=180 ;;
        180) next=270 ;;
        *) next=normal ;;
    esac
fi
case "$next" in
    normal|90|180|270) ;;
    *) exit 2 ;;
esac
exec wlr-randr --output "$output" --transform "$next" --scale 1.5
