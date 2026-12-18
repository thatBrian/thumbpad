#!/usr/bin/env bash
# Build the firmware on gray-big (cargo is refused on the Air), keep a UF2
# per version in builds/, and point thumbpad.uf2 at the newest.
#   scripts/build.sh            # firmware + simulator shots
set -euo pipefail
cd "$(dirname "$0")/.."
host="${THUMBPAD_BUILD_HOST:-mbp-m1-gray-big}"
version="$(git rev-parse --short HEAD)"
git diff --quiet HEAD -- ui firmware format proto || version="$version+"
name="$(date +%Y-%m-%d)-${version}"

rsync -a --delete --exclude target/ --exclude /.git --exclude /shots/ \
  --exclude /thumby-backup/ --exclude /stock-firmware/ --exclude /builds/ --exclude '*.uf2' \
  ./ "$host:thumbpad-dev/"
ssh "$host" "export PATH=\$HOME/.cargo/bin:/opt/homebrew/bin:\$PATH THUMBPAD_VERSION='$version'
  set -e
  cd ~/thumbpad-dev
  cargo test -q -p thumbpad-ui
  cargo run -q -p thumbpad-sim --bin thumbpad-sim
  cd firmware
  cargo build --release
  rm -f ../out.uf2
  picotool uf2 convert target/thumbv8m.main-none-eabihf/release/thumbpad-firmware -t elf ../out.uf2 --family rp2350-arm-s"
mkdir -p builds shots
scp -q "$host:thumbpad-dev/out.uf2" "builds/$name.uf2"
rsync -a "$host:thumbpad-dev/shots/" shots/
cp "builds/$name.uf2" thumbpad.uf2
echo "built builds/$name.uf2 (version $version)"
