#!/bin/sh
set -eu
# TinyDM can start labwc with just $HOME/.local/bin and /usr/bin.
export PATH="/usr/local/bin:/usr/local/sbin:${PATH:-/usr/bin}:/usr/sbin:/bin"
role=${0##*/clover-}
if [ "$role" = dock ] && [ "$#" -gt 0 ]; then
  exec /usr/local/lib/clover/clover-ui "$@"
fi
exec /usr/local/lib/clover/clover-ui "$role" "$@"
