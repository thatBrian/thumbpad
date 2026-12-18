#!/usr/bin/env bash
# Put the Thumby in BOOTSEL (by command when it runs protocol v2, else ask
# for L+R+Menu), flash a UF2, and make sure it comes back up as the app.
#   scripts/flash.sh                  # newest build (thumbpad.uf2)
#   scripts/flash.sh builds/X.uf2     # a specific version
set -euo pipefail
cd "$(dirname "$0")/.."
uf2="${1:-thumbpad.uf2}"
wait_s="${THUMBPAD_FLASH_WAIT:-900}"
[ -f "$uf2" ] || { echo "no such UF2: $uf2" >&2; exit 2; }
# A running Thumbpad with protocol v2 can be sent there directly.
if [ -x bin/thumbpad ] && bin/thumbpad bootloader 2>/dev/null; then
  echo "asked the running Thumbpad to enter the bootloader"
else
  echo "hold L+R+Menu on the Thumby (or power on holding D-pad Down)"
fi
echo "waiting up to ${wait_s}s for bootloader to flash $uf2 ..."
for _ in $(seq 1 "$wait_s"); do
  if picotool info -d >/dev/null 2>&1; then
    sleep 1
    picotool load -v -x "$uf2" | grep -E 'OK|ERROR'
    for _ in $(seq 1 10); do
      sleep 2
      if ioreg -p IOUSB -l -w0 | grep -q '"USB Product Name" = "Thumbpad"'; then
        echo "flashed $uf2; Thumbpad is up"; exit 0
      fi
      picotool reboot >/dev/null 2>&1 || true   # D-pad Down still held
    done
    echo "flashed, but the app did not come up" >&2; exit 1
  fi
  sleep 1
done
echo "timed out waiting for bootloader" >&2; exit 1
