# Multitrack mode and UNIFY on Linux

Research of 2026-12-26, with one recording of UNIFY of 2026-12-29
([below](#recording-of-2026-12-29)). oxicaster itself never switched the mode. Since
2026-12-28, `SPEC.md` (section 1) plans option A first and B and C after a recording
of UNIFY and a test on the device.

Marks: **own dump** is confirmed on Felix's Streamer X, **reported** comes from
another project, **assumed** is a conclusion nobody has tested.

## Recording of 2026-12-29

UNIFY 1.3.49 in the Windows VM, firmware 1.2.1, `19f7:0038` passed through, no network.
All of it is from the USB recording, the log of the kernel and dumps, unless marked.

|Time|What happened|
|---|---|
|22:26:52.035|UNIFY sends `N`, and 2 s later `AD 10 A7 B0`: the handshake we know|
|22:26:56.334|UNIFY writes `OUTPUT.outputMultiMode` = **1**, int, its only change|
|22:26:56.380|the transfers end, `0038` leaves the bus|
|until 22:33|neither `0038` nor `0055` comes back, and the kernel sees no attempt. `0051` stays; mute and the knobs work, says Felix|
|22:34:55, 22:38:54, 22:41:49|plugged in again, the first two times after all cables were off: only `0051`|
|22:45:31|plugged in again after two minutes, the power supply first, says Felix: `0051` and `0038` are there|
|22:52:11.483|second try, the device handed to the VM while it runs: UNIFY writes the same 1, and `0038` leaves the bus again. The lights stay on; Felix hears two quiet clicks|
|22:59:29|USB 1 plugged in again, the power supply left on: only `0051`|
|23:01:05, 23:03:13|plugged in again, each time for 40 to 45 s: only `0051`. Whether the power supply was off in between is not known|
|23:02:18|the cable in USB 2: `19f7:0039` is there at once, at the same port of the computer|
|23:06:22|plugged in again, after two and a half minutes without USB: `0051` and `0038` are there|

- **1, not 2.** CasterManager writes 2 and says that UNIFY does too. That is refuted for
  this release of UNIFY. What 2 does on this device is unknown.
- **The device does not come back by itself, both times.** `0055` was never seen, and the
  kernel saw no attempt to connect. Plugging USB 1 in again is not enough. Why is unknown.
  The port of the computer is fine, because `0039` worked there.
- **Do not write 1 to a Streamer X** before it is known why it stays away. Both times it
  came back in stereo mode, but only after several tries at plugging it in.
- In the dumps after both tries `outputMultiMode` was 0 and `unifyMode` `false`, and
  between these two dumps no value differed. Whether the device ever saved the 1 is open.
- `19f7:0039`, "Streamer X Secondary", `bcdDevice` 0x0303, is the socket USB 2: full
  speed, only audio, one stream in each direction, no control interface.
- Three values differed from the dump before: the gain of the Microphone, and the
  headphone levels of Headset and USB 1. UNIFY did not write them in the recording.
- **The VM did not pick the device up again** after the first try, although QEMU was still
  set to take it. Its `libusb` waits for messages of `udev`, which probably do not reach
  the container (assumed). For the second try `usb-handover.py` looked into `/sys` itself
  and gave the device to the running QEMU, which worked. It was not tried with `0055`.
- UNIFY starts without an account or payment. It needs the Visual C++ runtime.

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

- `outputMultiMode` in the allowlist, only 0 and the value that is shown to work (UNIFY
  writes 1), as an approved group of its own.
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
   `compose.unify.yml` with `usb-handover.py` hands over `0038` and `0055`, each time with
   a recording of its own. Both tries are [above](#recording-of-2026-12-29): the write is
   known, the mode itself was never reached. No third try before it is known why the device
   stays away, and only with Felix's approval. Decline firmware updates.
2. While it is `0055`, note the descriptors and channel counts.
3. Only then, with Felix's approval, one test from Linux: dump, 0 → 1, dump, 1 → 0,
   dump, and compare. Not before a switch by UNIFY itself has worked.
4. Find the channels by feeding one input at a time.

Open: whether the mode survives a power cycle, whether the channels are before or
after effects and stream levels, and what the stereo stream mix becomes.
