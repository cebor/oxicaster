# Multitrack mode and UNIFY on Linux

Research of 2026-12-26. Nothing here was tested on the real device. Since
2026-12-28, `SPEC.md` (section 1) plans option A first and B and C after a recording
of UNIFY and a test on the device.

Marks: **own dump** is confirmed on Felix's Streamer X, **reported** comes from
another project, **assumed** is a conclusion nobody has tested.

## Two separate things

1. **The multitrack mode of the device.** The Streamer X sends its own inputs as
   separate USB channels.
2. **The virtual devices of UNIFY.** Game, Chat, Music and so on are sound devices
   on the computer. UNIFY mixes them in software: up to four audio devices and six
   virtual ones, with submixes for stream, chat, headphones, recording and monitor
   ([RØDE, getting started](https://rode.com/en-us/user-guides/unify/getting-started),
   [audio routing](https://rode.com/en-us/user-guides/unify/audio-routing)).

Sound of the computer is not in the multitrack channels (reported: CasterManager).

With UNIFY, "all five audio inputs" of the Streamer X are available at once, and
"Headphone 1" and "USB 2" are separate outputs
([RØDE](https://rode.com/en-us/user-guides/streamer-x/using-with-unify)).

## What the projects do

**rcp2-cli** (`c2f5591`) has no multitrack function. It only knows the USB ids that a
Pro II or Duo has in its modes (`udev/50-rodecaster.rules`). It has no support for the
Streamer X; CasterManager patches that in
(`patches/rcp2-cli-streamerx-addchild.patch`).

**CasterManager** (`c01b150`, multitrack since `867c148`) does this:

1. It writes `OUTPUT.outputMultiMode` = 2, or 0 to go back (`setStreamerXMultitrack`
   in `src/backend/state_manager.py`).
2. The device leaves the bus and comes back as `19f7:0055`, "Streamer X Main
   Multitrack", with 9 capture and 4 playback channels. The control interface stays
   HID interface 6.
3. `pactl load-module module-remap-source` makes one named source per input
   (`src/backend/streamerx_audio.py`).
4. Null sinks "UNIFY-Game", "-Chat", "-Music", "-System" get a loopback each to the
   first two playback channels, and a source for recording.

|Capture channel|Contents|Evidence|
|---|---|---|
|1|Microphone|reported|
|2|Headset|reported|
|3|Wireless|reported|
|4, 5|Pads, stereo|reported|
|6, 7 and 8, 9|HDMI and USB 2, order unknown|assumed: the inputs that are left; CasterManager only calls them "Aux"|

The 4 playback channels are assumed to be Headphone 1 and USB 2, the two outputs RØDE
names. CasterManager uses only the first two.

Its limits, all from the code:

- "UNIFY-StreamMix" gets the microphone and the pads, not Game, Chat or Music.
- There is no chat mix for Discord, and no submixes.
- The modules are gone after a restart of PipeWire.
- That UNIFY itself writes the value 2 is claimed, but no recording is published.

## Side effects of the mode (reported: CasterManager)

- The switch resets state: the microphone drops out of the headphone mix. The code
  writes the level again afterwards.
- The microphone channel is taken before Censor, so the voice is not censored. A
  service mutes it on the computer instead.
- The device may freeze as in stereo mode; the kernel quirk is set for `0055` too.

## What our dumps show

- `OUTPUT.outputMultiMode`, int, 0 in all 69 dumps. `OUTPUT.outputMultiBypass`, bool,
  `false`.
- `SYSTEM.unifyMode`, bool, `false` in all 69 dumps. No project knows what it does.
  UNIFY may set it (assumed).
- In stereo mode, `19f7:0038` has 2 playback and 2 capture channels, 32 bit, 48 kHz.

On a Pro II, 0, 1, 2 are off, pre-fader and post-fader, and 3, 4, 5 the same with the
expanded input for virtual devices (reported: OpenStentor `d3a26ac`,
`docs/protocol/values.md`). Whether 1 and 3 to 5 do anything on a Streamer X is
unknown; never try them blindly.

## Options

### A. Virtual devices only

oxicaster creates sinks such as Game, Chat and Music in PipeWire, each with a
loopback to the Streamer X. OBS records them one by one. The device stays in stereo
mode and nothing new is written to it.

For a clean microphone track, set the stream level of all other sources to 0; the
stereo capture then has only the microphone, after its effects. oxicaster can change
these levels already. Not possible: separate tracks for several inputs of the device
at the same time.

### B. Multitrack mode

One new switch, and named sources for the channels. Work needed:

- `outputMultiMode` in the allowlist, only 0 and 2, as an approved group of its own.
- Accept `19f7:0055` in `device.rs`, after comparing its report descriptor,
  `bcdDevice` and tree with the known ones. The positions of the mix levels must be
  confirmed again (ADR 0001).
- Treat the disconnect after the switch as expected, connect again, compare the tree
  with the backup and report what changed.
- `oxicaster hold` and the udev rule for `0055`.
- `sound.rs` looks for `0038` with two channels; the live displays need another
  source. In return they could show single inputs.
- Named sources: either a UCM profile in `alsa-ucm-conf`, where the Pro II has one
  (`ucm2/USB-Audio/RODE`), or PipeWire loopbacks made by oxicaster.

### C. A replacement for UNIFY

B plus a mixer in software: stream, chat and headphone mix from all inputs and
virtual devices. By far the most work. It adds latency, and a mixer has to run all
the time, also with the window closed.

## Before the first write

1. Record UNIFY in the Windows VM (SPEC.md, section 7): does it write
   `outputMultiMode`, `unifyMode` or both, in which order, and what when it closes?
   `compose.capture.yml` passes only `0038` through, so it needs a second entry for
   `0055` with its own recording file. Whether the VM picks up the device after the
   switch is open. Decline firmware updates.
2. While it is `0055`, note the descriptors and channel counts.
3. Only then, with Felix's approval, one test from Linux: dump, 0 → 2, dump, 2 → 0,
   dump, and compare.
4. Find the channels by feeding one input at a time.

Open: whether the mode survives a power cycle, whether the channels are before or
after effects and stream levels, and what the stereo stream mix becomes.
