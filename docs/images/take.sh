#!/usr/bin/env bash
# Takes the pictures of the README again, headless and from the simulated
# device. Needs curl, ffmpeg and perl, and what the tests with sound need
# (CONTRIBUTING.md).
#
# The voice is Mark Nelson reading "The Time Machine" for LibriVox, which is in
# the public domain. A made-up sound does not look like a voice.
set -euo pipefail
cd "$(dirname "$0")/../.."

work=$(mktemp -d)
trap 'kill $(jobs -p) 2> /dev/null || true; wait; rm -rf "$work"' EXIT
export OXICASTER_NO_USB=1 XDG_STATE_HOME=$work

curl -sLf --retry 3 -o "$work/voice.mp3" \
    https://archive.org/download/timemachine_sjm_librivox/timemachine_01_wells.mp3
sha1sum --quiet -c <<< "0f80fd7266856dd4ff07d71af218e084933f374f  $work/voice.mp3"
ffmpeg -v error -ss 55 -t 60 -i "$work/voice.mp3" -ac 2 -ar 48000 -f f32le "$work/voice.f32"

# The headphone mix is a text, and those are redacted in the fixture. A level of
# the same length takes its place; 0x04 begins a report and may be anywhere.
perl -0777 -pe '
    BEGIN {
        $name = join "\x04?", split //, "mixLevelWithAnchor";
        $text = join "\x04?", split //, "redacted";
    }
    s{($name.{3,5}?)($text)}{
        my ($before, $old, @new) = ($1, $2, split //, "0.710|-1");
        $before . $old =~ s/[a-z]/shift @new/ger
    }gse' tests/fixtures/streamer-x.reports > "$work/streamer-x.reports"

cargo build --release --features remote --target-dir target/agent
app=target/agent/release/oxicaster
"$app" --headless --control "$work/socket" --size 1304x824 --scale 2 \
    --simulate "$work/streamer-x.reports" --sound "$work/voice.f32" \
    > /dev/null 2> "$work/log" &

ctl() {
    local options=()
    # Those of ctl itself come before the socket.
    [[ $1 != --wait ]] || { options=("$1" "$2"); shift 2; }
    "$app" ctl "${options[@]}" "$work/socket" "$@" > /dev/null
}
# Presses a key on a control: press ID KEY TIMES
press() {
    ctl tap "#$1"
    for _ in $(seq "$3"); do echo "key $2"; done | ctl -
}
# Lets the voice play from its beginning for some seconds, then takes a picture:
# picture NAME SECONDS X Y WIDTH HEIGHT
picture() {
    ctl tap '#live'
    ctl tap '#live'
    # Takes the focus off the last control.
    ctl tap '#page-mixer'
    sleep "$2"
    ctl screenshot --no-pointer --crop "${@:3}" "docs/images/$1.png"
}
set_mixer() {
    press microphone-mixLevelWithAnchor down 71
    press usb-1-streammixmixLevel up 58
    press usb-2-mixLevelWithAnchor down 12
    press pads-mixLevelWithAnchor down 14
}
window=(12 12 1280 800)
effects=(28 407 1248 389)

ctl tap '#connect'
ctl wait-for Connected
ctl tap '#microphone-inputPower'
ctl tap '#confirm'
set_mixer
press microphone-eqLowGain down 16
press microphone-eqMidGain up 12
press microphone-eqHighGain up 22
picture mixer 15 "${window[@]}"

ctl tap '#effect-noise-gate'
picture noise-gate 12.4 "${effects[@]}"

ctl tap '#choose-headset'
ctl tap '#headset-channelBypassProcessing'
ctl tap '#headset-channelAdvancedProcessing'
ctl tap '#headset-noiseGateOn'
ctl tap '#effect-compressor'
press headset-compressorThreshold down 14
picture compressor 13.2 "${effects[@]}"

ctl tap '#choose-wireless'
ctl tap '#wireless-channelBypassProcessing'
press wireless-channelDepth up 12
picture simple 17 "${effects[@]}"
ctl quit

# The Virtual sources, with the Monitor on, in a PipeWire of their own with made-up
# sound cards and programs. The tones of those last a minute.
mkfifo "$work/end"
OXICASTER_PICTURES=$work/pipewire cargo test --features remote --target-dir target/agent \
    --test sound -- --ignored --exact a_studio_for_pictures \
    < "$work/end" > "$work/studio.log" 2>&1 &
exec 3> "$work/end"
timeout 300 sh -c "until [ -s '$work/pipewire' ]; do sleep 0.1; done"
mkdir -p "$work/oxicaster/simulated"
cat > "$work/oxicaster/simulated/virtual-sources.json" <<'EOF'
{
  "is_on": true,
  "sources": [
    { "key": "game", "name": "Game", "icon": "Gamepad", "level": { "position": 0.7, "is_muted": false } },
    { "key": "chat", "name": "Chat", "icon": "Speech", "level": { "position": 0.9, "is_muted": false } },
    { "key": "music", "name": "Music", "icon": "Note", "level": { "position": 0.5, "is_muted": false } },
    { "key": "system", "name": "System", "icon": "Computer", "level": { "position": 0.6, "is_muted": false } }
  ],
  "programs": {
    "supertuxkart": { "name": "SuperTuxKart", "place": "game" },
    "mumble": { "name": "Mumble", "place": "chat" },
    "strawberry": { "name": "Strawberry", "place": "music" }
  },
  "monitor": {
    "is_on": true,
    "is_warned": true,
    "card": { "key": "Headphones-playback", "name": "Headphones" },
    "level": { "position": 0.8, "is_muted": false }
  }
}
EOF
# Its service outlives it and would keep the studio waiting for the end of its input.
"$app" --headless --control "$work/socket" --size 1304x824 --scale 2 \
    --simulate "$work/streamer-x.reports" --pipewire "$(< "$work/pipewire")" \
    > /dev/null 2>> "$work/log" 3>&- &
ctl --wait 60000 info
ctl tap '#connect'
ctl wait-for Connected
ctl tap '#microphone-inputPower'
ctl tap '#confirm'
set_mixer
ctl tap '#choose-usb-1'
ctl wait-for --timeout 15000 '#program-firefox'
picture virtual-sources 3 "${window[@]}"
ctl quit
exec 3>&-
