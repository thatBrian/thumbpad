#!/usr/bin/env bash
# Redraw the pictures in docs/ from the real UI (no device needed).
# Builds on the same machine as scripts/build.sh; needs python3 with Pillow.
set -euo pipefail
cd "$(dirname "$0")/.."
host="${THUMBPAD_BUILD_HOST:-mbp-m1-gray-big}"
rsync -a --delete --exclude target/ --exclude /.git --exclude /shots/ --exclude /bin/ \
  --exclude /thumby-backup/ --exclude /stock-firmware/ --exclude /builds/ --exclude '*.uf2' \
  ./ "$host:thumbpad-dev/"
ssh "$host" "export PATH=\$HOME/.cargo/bin:\$PATH; set -e; cd ~/thumbpad-dev; rm -rf /tmp/readme-shots
  STUDIO_SHOTS=/tmp/readme-shots cargo test -q -p thumbpad-studio -- --ignored readme_shots
  cargo run -q -p thumbpad-sim --bin thumbpad-sim"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
rsync -a "$host:/tmp/readme-shots/" "$tmp/studio/"
rsync -a "$host:thumbpad-dev/shots/" "$tmp/device/"
python3 scripts/readme-shots.py "$tmp" docs
