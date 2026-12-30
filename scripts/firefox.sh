#!/bin/sh
# Mirror Nura's SDM660 profile even when launched from SSH or a minimal session.
# Keep GPU rendering enabled. Avoid the affected Freedreno blit path.
export MOZ_ENABLE_WAYLAND=1 GDK_BACKEND=wayland
case ",${FD_MESA_DEBUG:-}," in
  *,noblit,*) ;;
  *) export FD_MESA_DEBUG="noblit${FD_MESA_DEBUG:+,$FD_MESA_DEBUG}" ;;
esac
# Keep the patched decoder private to this launch. After an Alpine security
# update, use the distro codec until the matching build has been reviewed.
codec=/usr/local/lib/clover/firefox
if [ "${CLOVER_VENUS:-1}" = 1 ] && [ -r "$codec/libavcodec.so.63" ] &&
   grep -qsx qcom-venus-decoder /sys/class/video4linux/video*/name &&
   /sbin/apk info -e ffmpeg-libavcodec=9.1-r1 ffmpeg-libavutil=9.1-r1 ffmpeg-libswresample=9.1-r1 >/dev/null 2>&1; then
    export LD_LIBRARY_PATH="$codec${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
exec /usr/lib/firefox/firefox "$@"
