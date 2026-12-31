#!/bin/sh
# OpenRC local.d runs once, after local filesystems and sysctl.
case "$(uname -r)" in
    *-clover-ipa2-*) ;;
    *) exit 0 ;;
esac
umask 077
exec /usr/local/sbin/clover-stability apply >/run/clover-stability.log 2>&1
