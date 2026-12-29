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

clean_up() {
    # All of these may be gone already.
    flatpak kill $id 2> /dev/null || true
    pkill pw-cat || true
    kill $(jobs -p) 2> /dev/null || true
}
trap clean_up EXIT
if [[ ! -S $XDG_RUNTIME_DIR/pipewire-0 ]]; then
    pipewire 2> /dev/null &
    timeout 10 sh -c "until [ -S '$XDG_RUNTIME_DIR/pipewire-0' ]; do sleep 0.1; done"
    # Gives a Flatpak its permissions.
    wireplumber 2> /dev/null &
fi

# The settings say that the Virtual sources were on. This is what a login starts then.
settings=$HOME/.var/app/$id/.local/state/oxicaster
mkdir -p "$settings"
cat > "$settings/virtual-sources.json" <<'EOF'
{
  "is_on": true,
  "programs": { "a-game": { "name": "A game", "place": "game" } }
}
EOF
flatpak run --command=oxicaster $id mix < /dev/null &

# Waits until jq finds this to be so.
wait_for() {
    for _ in $(seq 150); do
        if pw-dump | jq -e "$1" > /dev/null; then
            return
        fi
        sleep 0.1
    done
    echo "this does not become so: $1" >&2
    pw-dump | jq -c ".[] | [.id, .type, .info?.props?[\"node.name\"]?, .info?[\"output-node-id\"]?, .info?[\"input-node-id\"]?]" | grep "Node\|Link" >&2
    return 1
}
wait_for 'any(.[]; .info?.props?["node.name"]? == "oxicaster.game")'
echo "the service has made its devices"

# A made-up Streamer X, because without any sound card the service leaves the programs alone.
work=$(mktemp -d)
# shellcheck disable=SC2046 # These are several arguments.
cc -o "$work/card" tests/support/card.c $(pkg-config --cflags --libs libpipewire-0.3)
mkfifo "$work/changes"
"$work/card" streamer 0x19f7 0x0038 < "$work/changes" &
exec 3> "$work/changes"
wait_for 'any(.[]; .info?.props?["device.name"]? == "streamer")'
card=$(pw-dump | jq '.[] | select(.info?.props?["device.name"]? == "streamer") | .id')
node() {
    echo "{ media.class = $1, node.name = $2, device.id = $card, card.profile.device = 0 }"
}
pw-loopback --capture-props "$(node Audio/Sink streamer-playback)" \
    --playback-props "$(node Audio/Source streamer-capture)" &

# A program that the service has to put into its place. It ends while the session manager
# does not know the new devices yet.
play() {
    PIPEWIRE_PROPS='{ application.id = a-game, application.process.binary = a-game }' \
        pw-cat --playback --raw --format s16 --rate 48000 --channels 2 - < /dev/zero
}
until play 2> /dev/null; do sleep 0.2; done &
wait_for '
    def id(name): map(select(.info?.props?["node.name"]? == name)) | first | .id;
    def plays(from; to): any(.[];
        .info?["output-node-id"]? == from and .info?["input-node-id"]? == to);
    id("pw-cat") as $program | id("oxicaster.game") as $game
    | id("oxicaster.game.fader") as $fader | id("streamer-playback") as $streamer
    | all($program, $game, $fader, $streamer; . != null)
        and plays($program; $game) and plays($game; $fader) and plays($fader; $streamer)'
echo "the program plays through its place into the Streamer X"
