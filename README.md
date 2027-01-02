<div align="center">

<img src="packaging/io.github.cebor.oxicaster.svg" width="128" alt="">

# oxicaster

**The RØDE Streamer X, at home on Linux.**

Gain, mix levels, effects and a fader for each program, in one native window.

[![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-ff4fa3.svg)](#license)
[![Platform: Linux](https://img.shields.io/badge/platform-Linux-27c93f.svg)](#install)
[![Rust 1.100+](https://img.shields.io/badge/Rust-1.100%2B-ff9326.svg)](https://www.rust-lang.org)
[![UI: GPUI](https://img.shields.io/badge/UI-GPUI-a06bff.svg)](https://www.gpui.rs)

[Install](#install) · [Using it](#using-it) · [Is it safe?](#is-it-safe-for-my-device) · [Troubleshooting](#troubleshooting) · [Contributing](#contributing)

<img src="docs/images/mixer.png" width="960" alt="The mixer of oxicaster: buttons for Microphone, Headset and Wireless, switches for phantom power and instrument, glowing faders for gain and mix levels, faders for Pads, HDMI, USB 1 and USB 2, a level meter, and below them the equalizer with the live spectrum of a voice behind its curve">

</div>

The Streamer X has no faders, and RØDE makes its app only for Windows and
macOS. oxicaster is a native app for the same settings on Linux: no virtual
machine, no browser, no account.

> [!NOTE]
> **Unofficial.** oxicaster is not affiliated with, endorsed by or supported by
> RØDE. It is young and tested on one Streamer X with firmware 1.2.1.

## What it does

- **Mix everything.** Every source has one fader for the stream mix and one for
  your headphones. Close the chain and the two move together.
- **Set all three microphone inputs.** Microphone, Headset and Wireless each
  have their own gain and effects. The one you choose in the app is the one
  selected on the device.
- **Shape your voice.** High-pass filter, de-esser, noise gate, compressor,
  equalizer, exciter and panning. Drag the points of the equalizer right in its
  curve.
- **See what you hear.** The sound runs live through the pictures of the effects:
  what the gate shuts out, what the compressor takes away.
- **Give each program a fader.** Game, Chat, Music and System are sound devices on your
  computer. Drag a program into one of them and it has a level and a mute of its own.
- **Hear the stream mix elsewhere.** The Monitor plays it on another sound card as well,
  such as your speakers or a second pair of headphones.
- **Set your pads.** Drop a WAV or MP3 file on a pad and play it. Set name, color and
  every value of effect, mixer and MIDI pads: drag the repeats of an echo or the end of
  a fade in the picture of what the pad does.
- **Stay in sync.** Turn the dial on the device and the fader in the app moves.
- **Look inside.** The Device page shows the whole state of the Streamer X and
  every change as it happens.

<table>
  <tr>
    <td width="50%"><img src="docs/images/noise-gate.png" alt="The noise gate: the level of the voice over the last seconds as a surface, the threshold as a line, and the level after the gate dropping in the pauses"></td>
    <td width="50%"><img src="docs/images/compressor.png" alt="The compressor of the headset in green: the peaks above the threshold stand out over the line of the level after the compressor"></td>
  </tr>
  <tr>
    <td><b>Noise gate.</b> The surface is your voice, the line is what is left of it. In the pauses, the gate closes.</td>
    <td><b>Compressor.</b> Whatever stands out above the line was taken away.</td>
  </tr>
</table>

Three faders are enough for a start: with **Advanced** off, Depth, Sparkle and
Punch set the effects for you.

<img src="docs/images/simple.png" alt="The effects of the wireless microphone in blue, set by three faders: Depth, Sparkle and Punch">

### Virtual sources

<img src="docs/images/virtual-sources.png" width="960" alt="The mixer with the Virtual sources below it: Game, Chat, Music and System, each with a fader and a level bar in the middle and the program that plays in it below. The button beside the link of USB 1 is lit, and the Monitor is on">

### What works

| | Shown | Changed |
|---|:---:|:---:|
| Gain of Microphone, Headset and Wireless | ✅ | ✅ |
| Mix levels of all seven sources, and their link | ✅ | ✅ |
| Presets for the mix levels (Streaming, Presentation, Video Call, Gaming), and a mix of your own | ✅ | ✅ |
| All effects, Depth, Sparkle and Punch | ✅ | ✅ |
| Selected microphone | ✅ | ✅ |
| Phantom power (P48) and instrument input of Microphone | ✅ | ✅ |
| Mute | ✅ | – |
| Pads: name, color and values | ✅ | ✅ |
| Loading sounds on pads and exporting them | – | ✅ |
| Making and clearing pads, and changing their type | – | ✅ |

The Virtual sources and the Monitor work on your computer, in PipeWire. They change
nothing on the device.

Not supported: firmware updates and the multitrack mode.

## Install

Take a package from the [latest release](https://github.com/cebor/oxicaster/releases/latest).
They are for x86_64 and need glibc 2.35 or newer (Debian 12, Ubuntu 22.04, any
current Arch or Fedora) and a graphics driver with Vulkan or OpenGL.

| Package | Install | Udev rule |
|---|---|---|
| **AppImage** | save it as `oxicaster.AppImage`, `chmod +x oxicaster.AppImage`, then start it | [from the app](#the-udev-rule) |
| **tar.gz** | `sudo tar -xzf oxicaster-*-x86_64.tar.gz -C /usr/local --strip-components=1` | included, plug the device in again |

oxicaster needs the library of PipeWire (`libpipewire-0.3.so.0`) and its modules (on
Debian and Ubuntu `libpipewire-0.3-modules`), which nearly every desktop has. The live
displays also need PipeWire to run, and its tools `pw-cat` and `pw-dump`. The Virtual
sources and the Monitor need PipeWire as the sound system of your desktop, with
WirePlumber.

Loading sounds on pads needs UDisks2, which nearly every desktop has.

### Updates

When there is a new version, a button for it appears in the title bar. The AppImage
replaces itself: press the button, go on with what you do, and press **Restart** when it
suits you. An update keeps the name of the file, which is why `oxicaster.AppImage` is a
better name than one with a version in it. If you installed the tar.gz or built oxicaster
yourself, the button opens the page of the release.

For that, oxicaster asks GitHub when the window opens and once a day, and GitHub sees your
IP address. The switch for it is in the About box, behind the name **oxicaster** in the
title bar. Only files that are signed with [the release key](#verify-a-download) are
installed.

### Coming from the deb or the Flatpak

There are no new versions of them. Turn **Virtual sources** and **Monitor** off in the
old app and close it, remove the package (`sudo apt remove oxicaster` or
`flatpak uninstall io.github.cebor.oxicaster`), and take the AppImage. The udev rule of
the deb goes with it, so [set it up](#the-udev-rule) again.

The Flatpak kept its files, such as the saved sounds, in
`~/.var/app/io.github.cebor.oxicaster/.local/state/oxicaster/`. Copy them to
`~/.local/state/oxicaster/` to go on with them.

### The udev rule

Only root may talk to the device until a rule says otherwise. When it is missing,
**Connect** says so: press **Allow access**, and after you gave your password the app sets
it up and connects.

You can do the same by hand, for example where the button is missing because the system has
no `pkexec`. The first line of the rule gives you the access. The second keeps the desktop
from opening the drive with the sounds while one is loaded:

```sh
sudo tee /etc/udev/rules.d/70-oxicaster.rules <<'EOF'
KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="19f7", ATTRS{idProduct}=="0038", TAG+="uaccess"
SUBSYSTEM=="block", ENV{ID_VENDOR_ID}=="19f7", ENV{ID_MODEL_ID}=="0038", ENV{UDISKS_AUTO}="0"
EOF
sudo udevadm control --reload
```

Then unplug the Streamer X and plug it in again.

### Verify a download

`SHA256SUMS` has the checksums, and every file has a signature (`.asc`) by the
release key `AF0D 7FBA F1B1 58CB 6D1C  6692 C2E5 FDF9 1F12 ABD8`:

```sh
curl -LO https://raw.githubusercontent.com/cebor/oxicaster/main/packaging/release-key.asc
gpg --import release-key.asc
gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --check --ignore-missing SHA256SUMS
```

`gh attestation verify FILE --repo cebor/oxicaster` proves that GitHub built the
file from this repository.

### Build it yourself

You need Rust 1.100 or newer and these libraries:

```sh
# Arch
sudo pacman -S --needed base-devel libxkbcommon-x11 wayland fontconfig libx11 libxcb \
    libpipewire clang

# Debian, Ubuntu
sudo apt install build-essential libxkbcommon-x11-dev libwayland-dev \
    libfontconfig-dev libx11-xcb-dev libxcb1-dev libpipewire-0.3-dev clang

cargo install --git https://github.com/cebor/oxicaster --locked
```

Then add [the udev rule](#the-udev-rule).

## Using it

Start `oxicaster` and press **Connect**. From then on every change takes effect
at once, also on a voice others are hearing right now.

| Key | Does |
|---|---|
| <kbd>1</kbd> <kbd>2</kbd> <kbd>3</kbd> | choose Microphone, Headset or Wireless |
| <kbd>Tab</kbd> | go to the next control |
| Arrow keys | move the fader or the number by one step |
| Digits | type a number of a MIDI pad, <kbd>Enter</kbd> sends it |
| <kbd>Delete</kbd> | set an effect value to the default of the device |
| <kbd>Esc</kbd> | bring back the value while you drag |

Faders move only when you drag them or use the keyboard. A click or the mouse
wheel never changes a value by accident. A double click on a value of an effect
sets it to the default of the device.

### A fader for each program

Press the button with the three faders beside the link of **USB 1** and turn on **Virtual
sources**. Programs then play into Game, Chat, Music or System, and all of them reach the
Streamer X together as USB 1.

- Drag a program to its place, or click it and choose one. oxicaster remembers it, also
  after a restart. In the settings of the program itself, leave the output at "Default".
- **System** becomes the default output of your computer and gets every program without a
  place of its own. Your volume keys move its fader.
- Click a name to change it, its icon, or to remove it. There can be six.
- Recording programs can take each one by itself. They get the sound before the fader and
  the mute, so what you mute here is still in the recording.
- The sound goes on when you close the window, and comes back after a restart of the
  computer. Without the Streamer X it plays on another sound card until that is back.
- Turning it off brings back the default output from before.

Whether others hear your programs depends on the **Stream** fader of USB 1. In a voice
chat, leave it at 0: otherwise the others hear themselves.

### The stream mix on another sound card

Press **Monitor** below the meter of the stream mix, turn the Monitor on and choose a
sound card. You hear what the computer receives from the Streamer X, with your voice,
a little late. Speakers near your microphone can feed back; with headphones that cannot
happen. A program is only in it when the **Stream** fader of USB 1 is up.

### Sounds on pads

Drop a WAV or MP3 file on a pad, or press **Load sound**. The file is copied as it
is. For that moment the Streamer X shows its storage as a drive: do not unplug it
until the app is done. Before a sound is replaced or cleared, oxicaster saves it on
your computer, in `~/.local/state/oxicaster/sounds/`. It never deletes anything there.

### About the live displays

The Streamer X does not report levels. oxicaster therefore listens to the stream
mix that your computer receives as USB audio, as long as it is connected. That
includes your microphone. **Nothing is recorded or sent anywhere**, and the
switch **Live** turns it off.

What an effect takes away is calculated from your settings, so the app calls it
an estimate. It is only right while the microphone is alone in the stream mix.

### On the command line

```sh
oxicaster dump > state.json   # the whole state of the device as JSON
```

> [!CAUTION]
> A dump contains the serial number of your device. Remove it before you share
> the file.

## Is it safe for my device?

RØDE publishes no documentation of the protocol. What oxicaster knows comes from
other open projects, from recordings of RØDE's own app, and from tests on a real
device. No one can promise you anything here, but these rules are built in:

- **No firmware, ever.** oxicaster cannot start a firmware update; there is no code for it.
- **Only known settings.** It changes what is on a fixed list, and each of these
  settings was tested on a real Streamer X.
- **Only what is there.** It writes a value only if your device already has it, in
  the same type. If the device looks different than expected, the control is
  locked.
- **Unknown firmware, fewer controls.** The mix levels can only be changed, and pads
  only be made or get sounds, on the firmware release this was tested on.
- **A backup first.** Each time you connect, it saves the state of the device to
  `~/.local/state/oxicaster/`, readable only by you. The last ten stay. They are
  for looking things up; oxicaster cannot load them back.

## Troubleshooting

<details>
<summary><b>The Streamer X no longer reacts to its own controls after I closed the app</b></summary>

Unplug it and plug it in again. Your settings stay. The device waits until its
messages are fetched, so a small process, `oxicaster hold`, stays behind when you
close the app and keeps the device open until you unplug it. Do not end that
process while the device is plugged in.
</details>

<details>
<summary><b>"The Streamer X has not started completely"</b></summary>

When it loses the power from USB for a moment, it sometimes starts only in part: it
has no sound then and cannot be connected. Pull out all of its cables, also the power
supply, and plug them in again. That can take a few tries.
</details>

<details>
<summary><b>"No access to /dev/hidraw…"</b></summary>

The udev rule is missing or not active yet. Press **Allow access** below the message, or
add [the rule](#the-udev-rule) by hand, and do not forget to unplug the device then.
</details>

<details>
<summary><b>"The Streamer X is in transfer mode"</b></summary>

Something left its storage open: oxicaster that was ended while it loaded a sound,
or RØDE's app. If no other program is using it, press **End transfer mode**.
</details>

<details>
<summary><b>"The Streamer X is in multitrack mode"</b></summary>

oxicaster only supports the stereo mode. Switch the device back to it.
</details>

<details>
<summary><b>The live displays stay empty</b></summary>

Check that PipeWire runs and that `pw-cat` and `pw-dump` are installed. The
displays show the stream mix: a microphone whose Stream fader is all the way down
is not in it.
</details>

<details>
<summary><b>My video stops when I unplug the Streamer X</b></summary>

WirePlumber, a part of the sound system of your desktop, pauses media players when their
sound card goes away. If you do not want that, turn it off (WirePlumber 0.5 with that
setting):

```sh
wpctl settings --save linking.pause-playback false
```
</details>

<details>
<summary><b>The Monitor is on, but silent or very quiet</b></summary>

Look at the line beside its switch: it says when the sound card itself is muted or turned
down in the settings of your system. If you miss a program there, raise the **Stream**
fader of USB 1.
</details>

<details>
<summary><b>The Virtual sources are gone after a restart</b></summary>

The app says why beside the switch, for example because your desktop does not allow
oxicaster to start at login. Opening the app starts them. After you moved or updated an
AppImage, open it once.
</details>

<details>
<summary><b>I only see a close button, or no window buttons at all</b></summary>

oxicaster shows the buttons your desktop is set to show. You can always drag the
window by its header and double-click it to maximize.
</details>

<details>
<summary><b>Does it work with the RØDECaster Pro II or Duo?</b></summary>

No. They speak a similar protocol, but oxicaster only opens a Streamer X, because
nothing else was tested.
</details>

## Contributing

Bug reports, ideas and patches are welcome. The most useful thing you can tell is
how oxicaster does on **your** Streamer X, above all with another firmware.

[CONTRIBUTING.md](CONTRIBUTING.md) has the setup and the checks. You do not need
the device: the tests, and `--simulate`, run against a simulated one.

```sh
git clone https://github.com/cebor/oxicaster
cd oxicaster
cargo run -- --simulate tests/fixtures/streamer-x.reports
```

How the app looks and why is in [DESIGN.md](DESIGN.md), the words it uses are in
[GLOSSARY.md](GLOSSARY.md), and what it does and the protocol it speaks are in
[SPEC.md](SPEC.md).

## Thanks

oxicaster stands on the work of people who took the protocol of the RØDECaster
family apart before:
[OpenStentor](https://github.com/BaptGosse/OpenStentor),
[CasterManager](https://github.com/ernestoacostame/CasterManager),
[rcp2-cli](https://github.com/x1h0/rcp2-cli),
[rodey](https://github.com/seanheiney/rodey) and
[AccessCaster](https://github.com/ShaunPreece/AccessCaster).
It took facts from them, not code.

It is drawn with [GPUI](https://www.gpui.rs), the UI framework of Zed, in the
typeface [Barlow](https://github.com/jpt/barlow)
([OFL](assets/fonts/OFL.txt)) and with icons from [Lucide](https://lucide.dev)
([ISC and MIT](assets/icons/LICENSE)).

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.

RØDE, RØDECaster and Streamer X are names of their owner and are used here only
to say what oxicaster works with.
