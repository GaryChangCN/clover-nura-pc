#!/bin/sh
# Use labwc's native input-method-v2 popup. Keep XWayland on demand.
set -eu
unset DISPLAY GTK_IM_MODULE QT_IM_MODULE
case "${1:-start}" in
start)
    exec fcitx5 -d --disable=xcb,xim
    ;;
toggle)
    if ! fcitx5-remote --check; then
        notify-send -a "输入法" "输入法尚未就绪"
        exit 1
    fi
    fcitx5-remote -t
    if [ "$(fcitx5-remote -n)" = rime ]; then
        notify-send -t 1100 -a "输入法" "中文 · 雾凇拼音"
    else
        notify-send -t 1100 -a "输入法" "English"
    fi
    ;;
*) exit 2 ;;
esac
