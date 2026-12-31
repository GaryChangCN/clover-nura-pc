#!/usr/bin/env bash
# Run inside the pinned kernel checkout. Import only the GPL Q6Voice files
# from Stephan Gerhold et al. and check them before applying Clover changes.
set -euo pipefail
rev=6d047e71eeeb1e1d47ac7c55fb4b5e6c7834f6ca
while read -r digest file; do
  curl -fsSL --proto '=https' --retry 4 --max-time 60 \
    "https://raw.githubusercontent.com/msm8916-mainline/linux/$rev/$file" -o "$file"
  echo "$digest  $file" | sha256sum -c -
done < ../kernel/q6voice.sha256
git apply --unidiff-zero ../kernel/q6voice-clover.patch
