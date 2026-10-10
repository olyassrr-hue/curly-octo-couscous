#!/usr/bin/env bash
# One-shot setup + build for the Link SM64 mod.
# Put these files in the SAME folder as this script (the Codespaces workspace root):
#   sm64-irix2.zip   link_sm64_mod.zip   baserom.us.z64   qemu-irix-...amd64.deb
# Then type:   bash setup_link_mod.sh
set -u
cd "$(dirname "$0")" || exit 1
LOG="$PWD/build_log.txt"
: > "$LOG"

say()  { echo; echo "=== $* ==="; }
fail() { echo; echo "FAILED: $*"; echo "(full log: build_log.txt)"; exit 1; }

say "1/6 Checking your files"
[ -d sm64-irix2 ] || [ -f sm64-irix2.zip ] || fail "sm64-irix2.zip is missing - upload it next to this script"
[ -d link_mod ]   || [ -f link_sm64_mod.zip ] || fail "link_sm64_mod.zip is missing - upload it next to this script"
if [ ! -f sm64-irix2/baserom.us.z64 ] && [ ! -f baserom.us.z64 ]; then
  fail "baserom.us.z64 is missing - upload your US Super Mario 64 ROM (big-endian .z64) next to this script"
fi
DEB=$(ls qemu-irix*.deb 2>/dev/null | head -1)
if [ -z "$DEB" ] && ! command -v qemu-irix >/dev/null 2>&1; then
  echo "No qemu-irix .deb found, trying to download it..."
  wget -q https://github.com/n64decomp/qemu-irix/releases/download/v2.11-deb/qemu-irix-2.11.0-2169-g32ab296eef_amd64.deb \
    && DEB=$(ls qemu-irix*.deb 2>/dev/null | head -1)
  [ -n "$DEB" ] || fail "no qemu-irix .deb - upload the file ending in _amd64.deb next to this script"
fi
echo "OK"

say "2/6 Installing build tools (a minute or two)"
{ sudo apt-get update -y && sudo apt-get install -y binutils-mips-linux-gnu build-essential pkg-config zlib1g-dev libaudiofile-dev python3 unzip; } >>"$LOG" 2>&1 \
  || fail "could not install build tools"
echo "OK"

say "3/6 Installing qemu-irix"
if ! command -v qemu-irix >/dev/null 2>&1; then
  { sudo dpkg -i "$DEB" || sudo apt-get -f install -y; } >>"$LOG" 2>&1
fi
QEMU_IRIX=$(command -v qemu-irix || true)
if [ -z "$QEMU_IRIX" ]; then
  QEMU_IRIX=$(dpkg -L qemu-irix 2>/dev/null | grep -E '/qemu-irix$' | head -1)
fi
[ -n "$QEMU_IRIX" ] && [ -x "$QEMU_IRIX" ] || fail "qemu-irix did not install correctly"
export QEMU_IRIX
echo "OK ($QEMU_IRIX)"

say "4/6 Unpacking"
[ -d sm64-irix2 ] || unzip -q sm64-irix2.zip || fail "could not unzip sm64-irix2.zip"
[ -d link_mod ]   || unzip -q link_sm64_mod.zip -d link_mod || fail "could not unzip link_sm64_mod.zip"
[ -f sm64-irix2/baserom.us.z64 ] || mv baserom.us.z64 sm64-irix2/ || fail "could not move baserom.us.z64"
echo "OK"

say "5/6 Installing the Link mod"
if grep -q link_head sm64-irix2/actors/mario/geo.s 2>/dev/null; then
  echo "Already installed, skipping"
else
  python3 link_mod/install_link_mod.py sm64-irix2 || fail "mod install failed"
fi

say "6/6 Building the ROM (several minutes - please wait)"
cd sm64-irix2 || exit 1
make VERSION=us COMPARE=0 -j4 >>"$LOG" 2>&1
if [ -f build/us/sm64.us.z64 ]; then
  echo
  echo "################################################"
  echo "  DONE!  Your ROM is at:"
  echo "  sm64-irix2/build/us/sm64.us.z64"
  echo "  In the Explorer, long-press it and tap Download."
  echo "################################################"
else
  echo
  echo "Build did not finish. Last lines of the log:"
  echo "-----------------------------------------------"
  tail -n 25 "$LOG"
  echo "-----------------------------------------------"
  echo "Take a screenshot of the lines above and send it to me."
  exit 1
fi
