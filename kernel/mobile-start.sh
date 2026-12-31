#!/bin/sh
# OpenRC local.d. The Rust helper checks saved intent, IPA and non-roaming registration.
umask 077
/usr/local/sbin/clover-lte restore </dev/null >/run/clover-mobile-restore.log 2>&1 &
