#!/usr/bin/env bash
# Starts oxicaster from the Flatpak that packaging/flatpak.sh made, after installing it.
# Uses the PipeWire of this user and leaves settings behind, so run it only on a computer
# that nobody uses, inside of dbus-run-session.
set -euo pipefail
cd "$(dirname "$0")/.."
id=io.github.cebor.oxicaster

flatpak install --user -y --noninteractive target/packages/*.flatpak
flatpak run $id --help
flatpak run --command=sh $id -c 'command -v pw-cat pw-dump'

trap 'kill $(jobs -p) 2> /dev/null || true' EXIT
if [[ ! -S $XDG_RUNTIME_DIR/pipewire-0 ]]; then
    pipewire 2> /dev/null &
    timeout 10 sh -c "until [ -S '$XDG_RUNTIME_DIR/pipewire-0' ]; do sleep 0.1; done"
    # Gives a Flatpak its permissions.
    wireplumber 2> /dev/null &
fi

# The settings say that the Virtual sources were on. This is what a login starts then.
settings=$HOME/.var/app/$id/.local/state/oxicaster
mkdir -p "$settings"
echo '{ "is_on": true }' > "$settings/virtual-sources.json"
flatpak run --command=oxicaster $id mix < /dev/null &
for _ in $(seq 150); do
    if pw-dump | jq -e 'any(.[]; .info?.props?["node.name"]? == "oxicaster.system")' > /dev/null; then
        echo "the service has made its devices"
        flatpak kill $id
        exit
    fi
    sleep 0.1
done
echo "the service made no devices" >&2
exit 1
