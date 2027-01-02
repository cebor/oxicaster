#!/usr/bin/env bash
# Starts oxicaster from each package that packaging/build.sh made. Installs the
# deb, so run it as root in a container.
set -euo pipefail
cd "$(dirname "$0")/.."
fixture=$PWD/tests/fixtures/small.reports
cd target/packages

try() {
    echo "== $*"
    "$@" dump --simulate "$fixture" | jq -e '.. | objects | select(.name? == "INPUTSOURCE")' > /dev/null
}

# Starts the service of the Virtual sources as a login does, and looks for its devices.
try_service() {
    echo "== $* mix"
    "$@" mix "$socket" < /dev/null &
    local devices
    for _ in $(seq 100); do
        devices=$(pw-dump --remote "$socket" |
            jq '[.[].info?.props?["node.name"]? | select(. == "oxicaster.game" or . == "oxicaster.system")] | unique | length')
        if [[ $devices == 2 ]]; then
            pkill -f "mix(-work)? $socket"
            wait $! || true
            return
        fi
        sleep 0.1
    done
    echo "the service made no devices" >&2
    return 1
}

has_licenses() { # file, then what it must contain besides
    local file=$1 words
    shift
    echo "== $file"
    for words in "The Barlow Project Authors" "Lucide Icons and Contributors" \
        "the respective contributors, as shown by the AUTHORS file" "$@"; do
        grep -qF "$words" "$file"
    done
}

export XDG_STATE_HOME
XDG_STATE_HOME=$(mktemp -d)
work=$(mktemp -d)
trap 'kill $(jobs -p) 2> /dev/null || true' EXIT

apt-get install -y --no-install-recommends ./*.deb
# Without this module, nothing can connect to PipeWire. The packages below bring it too.
test -f /usr/lib/x86_64-linux-gnu/pipewire-0.3/libpipewire-module-protocol-native.so
# procps for pkill.
apt-get install -y procps pipewire pipewire-bin
test -f /usr/lib/udev/rules.d/70-oxicaster.rules
try /usr/bin/oxicaster
has_licenses /usr/share/doc/oxicaster/LICENSES.txt

# A PipeWire of its own. The settings say that the Virtual sources were on.
socket=$work/pipewire-0
XDG_RUNTIME_DIR=$work pipewire 2> /dev/null &
timeout 10 sh -c "until [ -S '$socket' ]; do sleep 0.1; done"
mkdir -p "$XDG_STATE_HOME/oxicaster/simulated"
echo '{ "is_on": true }' > "$XDG_STATE_HOME/oxicaster/simulated/virtual-sources.json"
try_service /usr/bin/oxicaster

# These two take the libraries of the system that the deb has pulled in.
tar -xzf ./*.tar.gz -C "$work"
try "$work"/oxicaster-*/bin/oxicaster
has_licenses "$work"/oxicaster-*/share/doc/oxicaster/LICENSES.txt
try_service "$work"/oxicaster-*/bin/oxicaster

chmod +x ./*.AppImage
try ./*.AppImage --appimage-extract-and-run
appimage=$(realpath ./*.AppImage)
(cd "$work" && "$appimage" --appimage-extract usr/share/doc/oxicaster/LICENSES.txt > /dev/null)
has_licenses "$work/squashfs-root/usr/share/doc/oxicaster/LICENSES.txt" \
    "GNU LESSER GENERAL PUBLIC LICENSE" "libxkbcommon"
try_service ./*.AppImage --appimage-extract-and-run
