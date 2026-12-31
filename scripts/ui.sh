#!/bin/sh
set -eu
# TinyDM can start labwc with just $HOME/.local/bin and /usr/bin.
export PATH="/usr/local/bin:/usr/local/sbin:${PATH:-/usr/bin}:/usr/sbin:/bin"
role=${0##*/clover-}
if [ "$role" = settings ] && [ -x /usr/bin/gdbus ]; then
  # Page names are fixed ASCII identifiers. Never interpolate arbitrary text
  # into a GVariant. A missing owner or an older app uses the cold path.
  case "${1:-home}" in
    *[!a-z-]*) ;;
    *) if /usr/bin/gdbus call --session --dest org.clover.Settings \
         --object-path /org/clover/Settings --method org.gtk.Actions.Describe \
         show-page >/dev/null 2>&1 && \
         /usr/bin/gdbus call --session --dest org.clover.Settings \
         --object-path /org/clover/Settings --method org.gtk.Actions.Activate \
         show-page "[<'${1:-home}'>]" '{}' >/dev/null 2>&1; then
           exit 0
       fi ;;
  esac
fi
# Send hotkeys to the existing Dock. Keep the normal cold start path when
# the service has no owner or is an older build without these actions.
shortcut=
case "$role:${1-}:${2-}" in
  keyboard::) shortcut=keyboard ;;
  dock:power:|dock:blank:) shortcut=$1 ;;
  dock:volume:up|dock:volume:down|dock:volume:mute|dock:volume:mic) shortcut=volume-$2 ;;
esac
if [ -n "$shortcut" ] && [ -x /usr/bin/gdbus ]; then
  if reply=$(/usr/bin/gdbus call --session --dest org.clover.Dock \
    --object-path /org/clover/Dock --method org.gtk.Actions.Activate \
    "$shortcut" '[]' '{}' 2>&1); then
    exit 0
  fi
  # An ambiguous timeout must not toggle the screen or mute a second time.
  case "$reply" in
    *ServiceUnknown*|*NameHasNoOwner*|*UnknownMethod*|*UnknownObject*|*InvalidArgs*) ;;
    *) printf '%s\n' "$reply" >&2; exit 1 ;;
  esac
fi
if [ "$role" = dock ] && [ "$#" -gt 0 ]; then
  exec /usr/local/lib/clover/clover-ui "$@"
fi
exec /usr/local/lib/clover/clover-ui "$role" "$@"
