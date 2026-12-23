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
export XDG_STATE_HOME
XDG_STATE_HOME=$(mktemp -d)
work=$(mktemp -d)

apt-get install -y ./*.deb
test -f /usr/lib/udev/rules.d/70-oxicaster.rules
try /usr/bin/oxicaster

# These two take the libraries of the system that the deb has pulled in.
tar -xzf ./*.tar.gz -C "$work"
try "$work"/oxicaster-*/bin/oxicaster

chmod +x ./*.AppImage
try ./*.AppImage --appimage-extract-and-run
