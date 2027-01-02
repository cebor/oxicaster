# oxicaster specification

What oxicaster does, the protocol it speaks, and the evidence for both. As of
2027-01-02, version 0.3.2, Streamer X with firmware 1.2.1.

|Related|Contents|
|---|---|
|[GLOSSARY.md](GLOSSARY.md)|the terms used here|
|[AGENTS.md](AGENTS.md#device-safety)|rules for anyone who works with the real device|
|[PRODUCT.md](PRODUCT.md), [DESIGN.md](DESIGN.md)|purpose and look|
|[docs/adr/](docs/adr/)|decisions with their alternatives|

**Evidence.** Unless marked, a statement about the device is confirmed on Felix's
Streamer X, by a dump, by the USB recording of the RØDECaster App or by a test
with oxicaster, of 2026-12-23, 24, 27, 28 and 29 and 2027-01-02. Other statements carry a mark:

- **Reported**: from another project, mostly about a RØDECaster Pro II or Duo.
  The project is named; its commit is under [Sources](#sources).
- **Assumed**: a conclusion nobody has tested.

## 1. Scope

A native Linux app for the settings of the RØDE Streamer X. The device has no
physical faders, and RØDE makes the RØDECaster App only for Windows and macOS.

|Setting|Shown|Changed|
|---|---|---|
|Gain of Microphone, Headset, Wireless|yes|yes|
|Mix levels of all seven sources, and their link|yes|yes|
|Presets of the RØDECaster App for the mix levels of Pads, USB 1, HDMI and USB 2, and a mix of the user's own|yes|yes|
|Effects of Microphone, Headset, Wireless, with Advanced, Processing, Depth, Sparkle, Punch|yes|yes|
|Selected microphone|yes|yes|
|Mute|yes|no|
|Phantom power (P48) and instrument input of Microphone, with the gain for instruments|yes|yes|
|Pads that exist: name, color and the values of their type|yes|yes|
|Loading WAV and MP3 files on pads, and exporting sounds|–|yes|
|Clearing and making pads, and changing their type|–|yes|
|Trim, fades and gain of sound pads, the own sound of censor|–|no|

On the computer, with the device in stereo mode: levels for single programs, and the
stream mix on another sound card ([2.5](#25-virtual-sources-and-the-monitor)).

Planned, in this order:

1. A USB recording of UNIFY: what it sends when it starts and ends. Begun on 2026-12-29:
   it writes `OUTPUT.outputMultiMode` = 1. Both times the control interface and the audio of
   USB 1 then stayed away, and came back, in stereo mode, only after the device had been
   plugged in again several times. On hold until the reason is known.
2. One test of the multitrack mode on the device, after Felix's approval.
3. The multitrack mode, with single inputs and mixes of our own, only when 1 and 2
   look good. What is known: [docs/research/multitrack.md](docs/research/multitrack.md).

Out of scope: firmware updates (they can brick the device).

Fixed decisions:

- The protocol code is our own. OpenStentor (MPL-2.0) gives facts, not code; its
  decoder serves as a cross-check outside the repository.
- The toolkit is `gpui`, with `gpui_remote` for headless checks.
- The license is `MIT OR Apache-2.0`.
- The app is unofficial and says so. No RØDE logo, no "Rode" in the name.
- The app ID is `io.github.cebor.oxicaster`.
- Releases are for x86_64 as AppImage and tar.gz, signed with our own GPG key and
  attested by GitHub ([ADR 0006](docs/adr/0006-release-only-an-appimage-and-a-tar-gz.md)).
  A version tag publishes at once ([CONTRIBUTING.md](CONTRIBUTING.md#releases)).

## 2. Requirements

### 2.1 Session

- Find the control interface by vendor, product, interface number and report
  descriptor. The number of the hidraw device changes. Send nothing to an
  interface with another descriptor.
- When the user may not open the device, show the udev rule and offer to set it up: the
  system asks for the password (`pkexec`), and a fixed script writes the rule and has udev
  look at the devices again. It sends nothing to the device.
- Send the two messages of the handshake, then read at once and without pause for
  as long as the session is open. The start of the dump is lost when reading
  begins late.
- Refuse a device in multitrack mode, with the reason, until stage 3 of the plan
  ([1](#1-scope)).
- Keep the device open after oxicaster has ended, until it is unplugged, so that
  it does not freeze ([3.6](#36-freeze)). A process of its own does this; it sends
  and reads nothing.
- `oxicaster dump` prints the state tree as JSON. Two dumps without a change in
  between have the same structure, and properties keep the order of the device.

### 2.2 Writing

- **Report 1 sends `N` (0x4E) and nothing else.** It is a constant; no function
  takes the byte.
- **Only the allowlist** (`changeable` in `src/settings.rs`) can be written. No
  function takes a path, a property name or bytes from outside, and no command
  writes a setting. "Property changed" is the only kind of change that can be
  encoded.
- **Only what is there.** The node must have the property in the current state
  tree, in the expected type and range. The new value has the same type and stays
  within the range. Otherwise the control is locked.
- **Nodes are found at run time** by name plus `inputId` or
  `channelInputSource`, for pads `padIdx` or `effectsIdx`. Several nodes for one pad
  lock it. The mix levels have no such id: they are found by
  position, only when the tree has the known layout, and written only on
  `bcdDevice` 0x0121
  ([ADR 0001](docs/adr/0001-write-mix-levels-by-position.md)).
- **Only approved groups** (`APPROVED` in `src/device.rs`) reach the real device:
  mix levels, gain, effects, selection, input, pads, and transfer mode for their
  sounds.
- **Nodes are removed and added only for pads**: "child removed" clears one, "child
  added" makes one. All other changes are "property changed". What is sent for a new pad
  are the constants of the recording ([4.7](#47-pads)), only when all pads and effect
  blocks in the tree look as expected, and only on `bcdDevice` 0x0121.
- **A backup first.** Each connect saves the dump to `oxicaster/` in the state
  directory of the user, readable only by the user. The last ten stay. Without a
  backup, nothing can be changed.
- A report is sent whole or counts as failed. Nothing is sent again.
- After a failed write, or a message that cannot be read or does not fit the
  tree, all controls are locked until the user connects again.

### 2.3 Controls

- A drag starts from the current value and sends the newest value at most every
  20 ms, the last one always. A click on the track and the mouse wheel change
  nothing. Escape during a drag brings back the exact value from before.
- An arrow key moves by one step: 1 dB for the gain, 0.1 for dB, seconds and
  semitones of a pad, 1 for the numbers of a MIDI pad, one light for the megaphone,
  0.01 of the raw value for everything else. The slope of the high-pass filter is
  chosen from its four values.
- A double click on an effect value, or Delete, sets it to the default of the device
  ([4.5](#45-effects)), exactly and without asking; a point with two values sets
  both. Gain, mix levels, Depth, Sparkle, Punch and pads have no such thing.
- Dragging the pitch shift goes in whole semitones.
- Moving a linked mix level writes both levels to the same value. Linking writes
  only the link, and asks first when the levels differ.
- A preset ([4.3](#43-mix-levels)) sets the mix levels and links of Pads, USB 1, HDMI and
  USB 2 at once, without asking, and never those of a microphone. Beside the four
  presets stands Custom, the user's own mix. While it is chosen, whatever the faders are
  is Custom. It is saved when a preset is chosen, before anything is sent; when that
  fails, nothing is sent and the app says so.
- Moving a fader while a preset is chosen leaves Custom alone. The preset then shows as
  changed (`Gaming*`); pressing it again restores it, and choosing another or Custom
  discards the change.
- Custom and the choice are in `presets.json` beside the backups. When that file cannot be
  read, there are no presets and it is left alone. The levels at the first start are
  Custom.
- Single effect values and effect switches can be changed only while Advanced is
  on, Depth, Sparkle and Punch only while it is off. The RØDECaster App offers
  them the same way.
- Turning Advanced off, "Reset effects" and turning Instrument on or off ask
  first, because the user's own values are lost.
- Turning P48 on asks first, because 48 V can damage what is not made for it.
- P48 and Instrument are only at Microphone, the only input with the combo jack.
  While Instrument is on, the gain fader shows and sets the gain for instruments.
- Choosing a microphone in the app selects it on the device, and the app follows
  when it is selected there.
- The page of the pads shows a bank without changing the one on the device, and
  choosing an effect pad leaves it off. `GUI.selectedBank` is never written,
  `padEffectInput` and `padActive` (only as `false`) only while a pad is made.
- A name of a pad is sent once, when the user leaves the field, with at most 40
  characters. The numbers of a MIDI pad can be typed too: they are sent once, with Enter
  or when the user leaves the field, and are brought into their range; Escape discards
  them. Turning Custom of a MIDI pad off asks first, because the device then sets
  its default message ([4.7](#47-pads)).
- "Clear pad" asks first. It is offered only for a pad that is off, not for a mixer pad
  with a sound of its own, and for a sound pad only when its file is on the pad
  storage; the recording shows no other case. Then oxicaster reads the whole state again
  ([ADR 0002](docs/adr/0002-read-the-state-again-after-clearing-or-making-a-pad.md)).
- An empty place shows four tiles: sound, effect, mixer and MIDI pad. One click makes the
  pad, with the values of the RØDECaster App; a sound pad needs a file first. oxicaster
  then reads the state again and compares the pad with what it sent; it reports a
  difference and repairs nothing.
- A sound is chosen in a dialog or dropped on a pad. Only WAV (not compressed) and MP3
  are taken, by their content, and copied unchanged. The pad is named after the file;
  its color and how it plays stay. Where there is something already, the app asks first
  and names the folder for the old sound.
- Transfer mode is on only while a sound is loaded, exported or cleared
  ([ADR 0003](docs/adr/0003-load-the-new-sound-before-the-old-one-goes.md)). Meanwhile
  the pads are locked and the window closes only after it. When it is on for another
  reason, the pads are locked too, and the app offers to end it but never does so by
  itself.
- Old sounds are saved in `sounds/` beside the backups, named by date and pad, readable
  only by the user. oxicaster never deletes them.
- The type of a pad can be changed where "Clear pad" is offered and pads can be made. It
  asks first, because the name and the values of the old pad are lost. The new one gets
  its color, unlike in the RØDECaster App. The new pad is made only when
  the state shows that the old one is gone.
- Going from Toggle to Hold or One shot also turns Replay on, like in the RØDECaster App.
- When nodes move in the state tree, a held fader is dropped.
- A change made on the device moves the control in the app, except while the user
  holds it.
- Mix levels are shown in percent: the known dB table was measured on a Pro II
  (OpenStentor, `values.md`, 4.1).

### 2.4 Live displays

The device reports no levels ([4.8](#48-no-levels)), so the displays use the
stream mix from USB audio: the PipeWire source of 19f7:0038, stereo, 48 kHz, after
effects and mix levels. What compressor, gate and de-esser take away is computed
and labeled as an estimate. No sound is saved or sent anywhere.

oxicaster asks PipeWire for no `node.latency`. The smallest one of all programs decides in
what steps PipeWire computes their sound: 1024 samples when none asks, 2048 at most. Before
PipeWire 1.2.7, a program can fall silent for good when the steps get smaller while it has
filled a part of one: its converter then neither gives sound nor asks for more, and only
larger steps wake it. PipeWire `726234c82` fixes that. Seen on 0.3.65 and 1.0.5 with
`pw-cat`, and on 0.3.65 not with mpv or a program that plays through PulseAudio. When
another program asks for smaller steps, it can still happen.

### 2.5 Virtual sources and the monitor

Everything here happens on the computer, in PipeWire: nothing new is written to the device.

Felix tried it on 2026-12-29 with the Streamer X at USB 1, PipeWire 1.6.12, WirePlumber
0.5.21 and GNOME 51.2: programs in their places, also after a restart of the computer; the
monitor on a screen, without feedback and with hardly any delay; unplugged and plugged in
while something played; and turned off. In the dumps before and after, only what he had
changed himself was different, and `padRecordClear` and `padRecordStateRequest`, which had
counted on by one around the unplugging. Not tried: USB 2, a game, and a recording with OBS
itself; all else that is not marked was tested with made-up sound cards.

**Virtual sources**

- One switch turns them on; it is off at first. While it is off, its place says what
  it does and that the default output of the computer changes.
- At first there are Game, Chat, Music and System. They can be renamed, removed and
  added, up to six. System always stays and becomes the default output, so it gets
  every program without a place of its own. The volume keys then move the fader of
  System.
- All of them play into the Streamer X and arrive there as USB 1. In stereo mode, each
  has one level for the stream mix and the headphone mix together.
- Each has a fader, mute and a level display, and no effects. The top of the fader is
  the original loudness; nothing is amplified. When all of them together are too loud,
  oxicaster warns and limits nothing. Too loud means that a sample of their sum is beyond
  full scale after the volume that PipeWire itself applies for the Streamer X.
- The service measures the levels from a copy of the sound, and only while an app shows
  the mixer. It keeps the highest sample of each moment and no sound.
- Programs are assigned in oxicaster, which remembers them by program, not by window or
  tab. Assigned programs that play nothing stay in sight. A program for which the user
  chose another sound card is left alone until the user assigns it. Moving a program in
  the settings of the desktop counts as well: into a virtual source like an assignment,
  to a sound card as the end of one.
- Removing a virtual source moves its programs to System. oxicaster asks first when
  there are any.
- PipeWire names a device only when it makes it. A renamed virtual source therefore gets
  new devices with the same `node.name`, and the sound moves over while the old ones are
  still there. A recording of it has a gap of up to 0.2 s then.
- Other programs can record each one by itself, before its fader and mute. The app
  says that mute does not silence that recording.
- Without the Streamer X, their sound goes to another sound card at the same levels; when
  it is back, so is the sound. System stays the default output meanwhile. A sound card
  that the user chose as the default output meanwhile comes first, then the default output
  from before System, then the one with the highest priority in PipeWire. Which others the
  user chose earlier is known only to the session manager, so its choice may be another.
  An output into which nothing is plugged is left out, such as HDMI without a screen, if
  PipeWire says so (tested with made-up sound cards only). Without any sound card, the
  programs play on unheard. The app says on every page where the sound goes.
- Turning the switch off lets the programs play on through the default output from
  before. Names, levels and assignments stay saved.
- The levels that count are those oxicaster saved. WirePlumber remembers the volumes of
  devices as well and would set its own, or 100 %, so it is told to leave these alone
  (`state.restore-props`).
- WirePlumber pauses media players when a sound card or virtual device goes away into
  which they play, also through others (`linking.pause-playback`, on by default, seen with
  0.5.21). So programs move away before a virtual source goes, and play on. When the
  Streamer X is unplugged, they pause; games and calls play on. The same follows from its
  rule when the service crashes (not tested).

**Monitor**

- It plays the stream mix on another sound card, with a volume and mute of its own. It
  has its own switch, which is off at first.
- No sound card is chosen at first. The Streamer X cannot be chosen, because that would
  be a loop. Outputs that are no sound card, such as those of an equalizer, are not
  offered either, because they could play on into the Streamer X. When the chosen sound
  card is missing, the monitor waits; it never takes another one.
- A sound card is known by its name in PipeWire. Two of the same model without serial
  numbers may get each other's name after they were unplugged (assumed, not tested).
- It begins at 50 %, because loud speakers could feed back at once.
- A screen or sound card whose sound reaches an input of the Streamer X makes a loop too.
  oxicaster cannot see that.
- The volume of the sound card itself counts as well. The app says when that is muted or
  below 100 % in the settings of the system, and does not change it.
- When it is turned on for the first time, the app warns of feedback through speakers.
- It adds one cycle of PipeWire to the way from the microphone of the computer to the
  sound card: 21.3 ms with the usual 1024 samples at 48 kHz. Measured were 10.7 ms with
  512, between made-up sound cards. The buffers of real ones come on top and are not
  measured.

**Service**

- A process of its own does this, while the virtual sources or the monitor are on, also
  with the window closed and again after each login. It never opens the control interface
  of the device ([ADR 0004](docs/adr/0004-mix-in-a-service-that-never-opens-the-device.md)).
- After a crash, or when PipeWire goes away, it starts again with everything as before;
  meanwhile the programs play through a normal sound card. After five failures with less
  than a minute of work in between it gives up, which takes at least 7 s. Then the
  default output from before System is back, and the app shows the reason and offers to try
  again. Who starts it again is a small process of its own
  ([ADR 0005](docs/adr/0005-guard-the-service-with-a-process-of-its-own.md)).
- If PipeWire itself is gone when it gives up, the default output cannot be changed. The
  session manager then uses another one, because System does not exist.
- There is never more than one service for a user.
- What is changed in the app while the service starts again is kept and told to the next one.
  What was turned off stays off, also when no next one comes.
- After it has given up, "Try again" brings back all that was on, and a switch only what it
  belongs to.
- An app that is opened after an update ends a service of another version and starts its
  own with the same settings. An app that was open before says that it must be opened again.
- Settings that cannot be read are never overwritten: nothing starts, and the app names the
  file. When they cannot be written, the virtual sources do not turn on, because the
  default output from before could be lost; the monitor goes on. The app says on every page
  that changes may be lost, and the service tries again every 5 s.
- While one of the switches is on, the service starts at each login, by an entry in
  `~/.config/autostart`. When both switches are off, there is none. The app looks after it
  once the service has said what is on: each time it is opened, the entry gets the path of
  that oxicaster or AppImage, so one that was moved or updated under another name has to be
  opened once.
- Where the system refuses the start at login, the app says so in the panels of what is on,
  and starts the service when it is opened. The same holds when the user turned the entry
  off in the settings of the desktop; oxicaster does not turn it on again.
- After a login without PipeWire, the service gives up after some seconds, as after a
  crash. It starts again when the app is opened.
- With `--simulate`, the PipeWire of the user is never touched.

### 2.6 Updates

- When the window opens and then once a day, the app asks GitHub for the newest release,
  without an account and without the API: the signed `SHA256SUMS` names the version and
  the checksum of the AppImage. A switch in the About box turns that off. Without a
  network, or when the signature does not fit, nothing is said.
- Only a version that our key has signed and that is newer than the running one is
  offered, by a button in the title bar. An AppImage in a folder that the user can write
  to replaces itself: the old file stays until the new one is complete and its checksum
  right. Everything else opens the page of the release. A build in the target directory of
  cargo looks for nothing.
- A change of the release key needs one release that is signed with the old key and brings
  the new one.
- Nothing restarts by itself. Restart waits for the end of a transfer, starts the program
  again with the same arguments, and has it connect if it was connected. The Virtual sources
  and the Monitor change over as after any update ([2.5](#25-virtual-sources-and-the-monitor)).
- With `--simulate`, nothing is asked unless `--updates` gives a server that stands in for
  GitHub, and headless, GitHub is never asked.

## 3. Device and protocol

RØDE publishes no specification that we found. Everything here comes from reverse
engineering.

### 3.1 USB

|USB ID|Contents|
|---|---|
|`19f7:0038`|audio, mass storage (interface 5), **control: HID interface 6**, keyboard HID (interface 7)|
|`19f7:0051`|video and HDMI audio, own HID (interface 7, purpose unknown)|
|`19f7:0055`|the device in multitrack mode, instead of `0038` (reported: CasterManager)|

- Interface 6 has the usage page `0xFF00`. Reports 1 (out) and 2 (in) have 63
  bytes, reports 3 (out) and 4 (in) have 255, each without the id.
- `bcdDevice` is `0x0121`, taken to be firmware 1.2.1 (assumed).
- `/dev/hidraw*` belongs to root. `packaging/70-oxicaster.rules` gives access to
  the user at the desk.

### 3.2 Session

The device keeps a JUCE `ValueTree` and syncs it with messages of
`ValueTreeSynchroniser`.

1. Send `N` on report 1. A Pro II answers with its name on report 2 (reported:
   OpenStentor); our Streamer X never sent report 2, in no dump and not to the
   RØDECaster App.
2. Send the message `AD 10 A7 B0` on report 3.
3. The device sends the whole state tree on report 4, then every change.

The RØDECaster App opens its session with the same two messages.

> [!CAUTION]
> Other bytes on report 1 are dangerous: `U` (0x55) starts a firmware flash, `M`
> (0x4D) the update mode (reported: rodey).

### 3.3 Messages

A message is a little-endian `u32` length, then the content, cut into chunks of
255 bytes. It starts with a new report, and the last report is padded.

Seen from the Streamer X: kinds 1 and 2, and values of size above 0 with the types
1 to 6 and 8. The RØDECaster App also sends kinds 3 and 4, for pads. The rest of
this section is reported by OpenStentor and rodey.

The content starts with its kind:

|Kind|Meaning|After the path|
|---|---|---|
|1|property changed|name, value|
|2|whole state tree|(no path) the root node|
|3|child added|index, node|
|4|child removed|index|
|5|child moved|from, to|
|6|property removed|name|

- **Number**: one byte with the count of bytes that follow, then these bytes,
  little-endian.
- **Path**: its length, then the child index at each level from the root, all as
  numbers. `01 01 01 01 1C` is "property changed" (`01`), path of length 1
  (`01 01`), index 28 (`01 1C`). The "object ids" of rodey are such indices.
- **Text**: UTF-8, ended by a zero byte.
- **Node**: name, number of properties, each with name and value, number of
  children, each a node.
- **Value**: size in bytes as a number, a type byte, the content. Size 0 is void.

|Type|Value|Content|
|---|---|---|
|1|int|`i32`|
|2, 3|bool|true, false; no content|
|4|double|`f64`|
|5|string|text|
|6|int64|`i64`|
|7|array|count, then values|
|8|binary|bytes|
|9|undefined|none|

### 3.4 Changes from a client

- Each change is one "property changed" message on report 3.
- **The device does not confirm it.** It reports only other values it changes as a
  consequence. A fresh dump shows whether a write arrived.
- A report from the device does not prove a change: before another input is
  selected, it sends the gain once more with the same value.
- Written values survive a loss of power: after a power cycle, the dump equaled
  the one before, except that `channelAdvancedProcessing` at `CHANNEL` 37, written
  by the RØDECaster App ([4.9](#49-what-the-rødecaster-app-writes-when-it-connects)),
  was `false` again.
- Writing blindly left permanent bogus properties on a Pro II (reported).

### 3.5 State tree

359 nodes, 222 of them directly below the root, with the same structure in every
dump until a pad was added and cleared, which left one more node
([4.7](#47-pads)). The tree contains the serial number and maybe network data.

### 3.6 Freeze

The device may freeze when reports stay unread, even after the handle is closed
(reported: CasterManager). After our first dump the audio went on and the controls
still worked.

Confirmed on Felix's Streamer X on 2026-12-24: after the app was closed, pressing
mute turned the button red, then the controls no longer reacted; the audio went
on. With a second process reading the hidraw device (`cat`), it did not freeze.

Linux stops fetching reports when the last handle of a hidraw device is closed.
While one is open, it goes on and drops what does not fit into the queue of that
handle, so holding the device open is enough (kernel sources: `usbhid_close`,
`hidraw_report_event`). oxicaster starts `oxicaster hold` for this with each
plug of the device; a lock on the hidraw device keeps it at one. Tested on Felix's
Streamer X on 2026-12-24: with it, the controls keep working after the app is
closed. Not tested: after sleep, after logging out, and from the AppImage.

**There is no message that ends a session**, at least none that the RØDECaster App
sends. Recorded on 2026-12-24 with firmware 1.2.1: closing the app, and leaving the
device in the app and then closing it, sent nothing to the control interface. Only
the audio stream of the app ended. With the app closed, the device went on
reporting every press of mute (`mutePressed`, `emergencyMuteActive`), and it did
not freeze, because Windows fetches the reports itself: it begins before the app
starts and goes on after it is closed. `oxicaster hold` does the same on Linux.

Seen once, on 2026-12-24 after the computer woke from sleep, which reset the
device on USB: it did not answer the handshake, and its controls no longer
reacted. After plugging in only USB again, `19f7:0051` came back but `19f7:0038`
did not. Pulling all cables, the power supply too, for 30 seconds helped. Whether
the sleep or the session of the day before was the cause is unknown.

Felix knows the second part from his device: when it loses the power from USB and gets it
back, it sometimes starts only in part. It happened again on 2026-12-29, after only the USB
cable was pulled out for three minutes. Without all cables, the power supply too, it was
back on the second try. When only `19f7:0051` is there, the app says what helps.

A session that ends before its dump is read to the end leaves the rest in the
device. The next one gets that rest first and fails, until everything was read.
Two sessions at the same time caused it; never open two.

Where the holding process is not enough, the alternative is the kernel
quirk `HID_QUIRK_ALWAYS_POLL`. Where `usbhid` is built into the kernel, as on
Felix's computer, it goes to the kernel command line as
`usbhid.quirks=0x19f7:0x0038:0x400`, not to `modprobe.d`.

## 4. Settings in the state tree

Indices are those of the known layout. They are for cross-checks; the code never
starts from them.

### 4.1 Sources

|Source|Input|Gain (dB)|`STREAMERXSTREAMMIX`|`MIX`|`inputColour`|
|---|---|---|---|---|---|
|Microphone|0|0 to 76|179|59|`d43580`|
|Headset|1|0 to 40|180|69|`59dd20`|
|Wireless|2|-24 to 12|181|79|`00c0e0`|
|Pads|11|none|182|169|`dd1919`|
|USB 1|7|none|183|129|`ff7a00`|
|HDMI|8|none|184|139|`00b800`|
|USB 2|9|none|185|149|`7000ff`|

- "Input" is `inputId` of `INPUTSOURCE` and `channelInputSource` of `CHANNEL`. The
  rows are in the order of the `CHANNEL` nodes.
- `inputColour` of `INPUTSOURCE` is ARGB as text; the table has the RGB part.
- CasterManager has HDMI and USB 2 the other way round, and other nodes for the
  mix levels. Both are refuted. Independent of the order of the faders: the
  RØDECaster App showed HDMI linked and USB 2 not, and the dump before had
  `mixLink` `true` at 139 and `false` at 149.

### 4.2 Gain and selection

- **Gain**: `INPUTSOURCE.inputMicrophoneGain`, int, the value in dB. For Wireless,
  dB is assumed. The ranges were found by turning the dial to both ends. The
  RØDECaster App sends steps of 1.
- **Gain for instruments**: `INPUTSOURCE.inputInstrumentGain`, int, the value in
  dB, 0 to 76 at both ends of the dial. The dial changes it instead of
  `inputMicrophoneGain` while Instrument is on.
- **Phantom power (P48)**: `INPUTSOURCE.inputPower`, int, 1 is on, 0 off. The
  device reports nothing back; the P48 light turns red. It changes nothing else
  and works with Instrument on too. RØDE's guide says that the input is silent
  for 3 seconds.
- **Instrument**: `INPUTSOURCE.inputMicrophoneType`, int, on is 1, off is 3. Holding
  the dial of the device writes the same values. About 240 to 480 ms later the
  device loads a preset, so off and on does **not** bring back the old state:

  |Written|The device sets|
  |---|---|
  |1|`inputType` 1, `inputInstrumentGain` 20, `inputPower` 0, `channelBypassProcessing` `true`, Depth 0.75, Sparkle 0.8, Punch 0.7|
  |3|`inputType` 0, `inputMicrophoneGain` **25**, Depth 0.7, Sparkle 0.75|

  - With Advanced off, the effect values that follow from Depth, Sparkle and Punch
    change too. With Advanced on, they stay.
  - It reports the values that change, not those that are the same already.
  - After 3, `channelBypassProcessing` stayed `true`. Punch was 0.7 already, so
    whether 3 sets it is open; oxicaster warns of it. Whether 3 changes P48 is
    not known either.
  - The type was 0 in the first dump, with `inputType` 0. In OpenStentor, 1 is
    instrument, 3 condenser, and 0 line-in with `inputType` 2, which does not fit
    our dump.
- **Selected microphone**: `SYSTEM.systemChannelSelected`, int, 0, 1 or 2. The dial
  on the device sets the gain of this input. Writing it changes nothing else.

### 4.3 Mix levels

- **Stream mix**: `STREAMERXSTREAMMIX.streammixmixLevel`, double from 0 to 1,
  rounded to single precision, in steps of 0.01.
- **Headphone mix**: `MIX.mixLevelWithAnchor`, a text such as `0.71|-1`: the level
  from 0 to 1, then an anchor. Its meaning is open and it was always -1; oxicaster
  keeps it as it is.
- **Link**: `MIX.mixLink`, bool, in the node of the headphone mix. The device does
  not move the other level itself; the client writes both.
- The RØDECaster App marks about 0.71 on its faders. On a Pro II, 0.709 is 0 dB
  (reported: OpenStentor, `values.md`).
- **Layout**: the 120 `MIX` nodes (59 to 178) are 12 blocks of 10, one block per
  input in the order of `inputId`. The first of a block is the headphone mix. The
  12 `STREAMERXSTREAMMIX` nodes are in the order of the `CHANNEL` nodes. Nothing in
  these nodes names the source.
- **Presets** of the RØDECaster App, as stream mix / headphone mix:

  |Preset|Pads|USB 1|HDMI|USB 2|
  |---|---|---|---|---|
  |Streaming|0.71 / 0.71, linked|0.71 / 0.71, linked|0.71 / 0.71, linked|0.71 / 0.71, linked|
  |Presentation|0 / 0, linked|0.71 / 0.71, linked|0.71 / 0.71, linked|0.71 / 0.71, linked|
  |Video Call|0.71 / 0.71, linked|0 / 0.71, not linked|0 / 0, linked|0 / 0, linked|
  |Gaming|0.71 / 0.71, linked|0 / 0.71, not linked|0 / 0.71, not linked|0.71 / 0.71, linked|

  From the USB recording of 2027-01-02, firmware 1.2.1:

  - It writes `AUDIO.activeStreamerXMixPreset` 0 to 3 for the presets and -1 once a fader
    is moved or a custom profile is chosen, and each level and link that differs by
    itself. oxicaster writes only the levels and links.
  - Saving a custom profile sends nothing, and `STREAMERXMIXPRESET` 5 to 10 stay
    `streamerXPresetCreated` `false`: that app keeps custom profiles on the computer.
  - Its presets also set all microphones to 0.71 / 0.71 and linked. oxicaster leaves them
    out, because this is the same in all four and would make the user hear himself. For
    Headset and Wireless this was not seen as a write, because they had these values
    already.

### 4.4 Mute

- The mute button sets `EMERGENCYMUTE.emergencyMuteActive` (bool). Only the
  microphone goes silent.
- The device then reports `mutePressed` false → false at the `SOLOMUTEBUTTON`
  nodes 93, 94 and 95 below `PHYSICALINTERFACE`.
- The button leaves `CHANNEL.channelOutputMute` alone. Its meaning is disputed:
  `true` is "sound on" for rodey, while CasterManager writes `true` to mute.

### 4.5 Effects

All in the `CHANNEL` node of the source: 28 Microphone, 29 Headset, 30 Wireless.
The three have the same effects.

**Switches** (bool): high-pass filter `hpfOn`, de-esser `deesserOn`, noise gate
`noiseGateOn`, compressor `compressorOn`, equalizer `eqOn`, Aural Exciter and Big
Bottom together `aphexOn`, panning `channelPanOn`. Processing is
`channelBypassProcessing`, inverted: `true` is off. It changes no other value.

**Values** are doubles, raw `x` from 0 to 1, sent in single precision. Conversions:

- linear: `min + (max - min)·x`
- square: `min + (max - min)·x²`
- logarithmic: `min·(max/min)^x`

Both ends and a value in between were read in the RØDECaster App, unless noted.

|Property|Range|Conversion|
|---|---|---|
|`hpfFrequency`|20 to 200 Hz|square|
|`hpfSlope`|6 to 24 dB/oct|linear, steps of 6 (1/3 is 12)|
|`noiseGateThreshold`, `compressorThreshold`, `deesserThreshold`|-60 to 0 dB|linear|
|`noiseGateAttack`|0.1 to 1000 ms|logarithmic|
|`noiseGateHold`|50 to 2000 ms|logarithmic (reported: OpenStentor; only the ends read)|
|`noiseGateRelease`, `deesserRelease`|50 to 2000 ms|logarithmic|
|`noiseGateRange`|0 to -100 dB, 0 is 0 dB|`round(100·√(1 - x)) - 100` (formula from OpenStentor, fits all values read)|
|`noiseGateHysteresis`|0 to 100 %|linear|
|`compressorRatio`|1.5 to 4.5|square|
|`deesserRatio`|1 to 10|square|
|`compressorAttack`, `deesserAttack`|0.1 to 10 ms|logarithmic|
|`compressorRelease`|5 to 200 ms|logarithmic|
|`compressorGain`|0 to 9 dB|linear|
|`deesserGain`|0 to 9 dB|linear (assumed; only the ends read)|
|`deesserFrequency`|1000 to 8000 Hz|logarithmic|
|`eqLowShelf`|20 to 200 Hz|square|
|`eqMidBell`|200 to 2000 Hz|square|
|`eqHighBell`|2000 to 12000 Hz|square|
|`eqLowGain`, `eqMidGain`, `eqHighGain`|-12 to 12 dB|linear, 0.5 is 0 dB|
|`aphexBBTune`|60 to 312 Hz|square|
|`aphexAETune`|600 to 5000 Hz|square|
|`aphexBBDrive`, `aphexAEMix`|0 to 100 %|linear|
|`channelPan`|100 % left to 100 % right|linear, 0.5 is the center|

While dragging, the RØDECaster App rounds `x` to 0.01, `hpfSlope` to thirds and
`noiseGateRange` in another way (assumed: to whole dB). Defaults such as 0.527 lie
in between. Never moved, so unknown: the band switches of the equalizer and
`eq*Q`.

**Defaults**, the same for all three microphones. They are in the first dump, of a
device whose effects were never touched, and again in the dump after a reset by the
device itself (own dumps, firmware 1.2.1; other releases are unconfirmed). Rounded
here; `settings.rs` has them in single precision, as the device does.

|Property|Default|Property|Default|
|---|---|---|---|
|`hpfFrequency`|0.52705|`compressorThreshold`|0.66667|
|`hpfSlope`|0.33333|`compressorRatio`|0.40825|
|`deesserThreshold`|0.66667|`compressorAttack`|0.42255|
|`deesserRatio`|0.47140|`compressorRelease`|0.38903|
|`deesserAttack`|0.42255|`compressorGain`|0.22222|
|`deesserRelease`|0.38903|`eqLowShelf`|0.66667|
|`deesserGain`|0|`eqMidBell`|0.33333|
|`deesserFrequency`|0.75593|`eqHighBell`|0.89443|
|`noiseGateThreshold`|0.25|`eqLowGain`, `eqMidGain`, `eqHighGain`|0.5|
|`noiseGateAttack`|0.61928|`aphexBBTune`|0.34503|
|`noiseGateHold`|0|`aphexBBDrive`|0.55|
|`noiseGateRelease`|0.37580|`aphexAETune`|0.81184|
|`noiseGateRange`|0.3|`aphexAEMix`|0.55|
|`noiseGateHysteresis`|0.2|`channelPan`|0.5|

The device tells no dB for the hysteresis. The picture assumes 22 dB at 100 %: in
RØDE's help for the RØDECaster Pro II (help.rode.com, article 17366175928207) the
gate closes 4.4 dB lower at 20 % (unconfirmed for the Streamer X).

### 4.6 Advanced, Depth, Sparkle, Punch

With Advanced (`channelAdvancedProcessing`) off, three doubles from 0 to 1 set the
effects. The client writes only the one value; the device computes the others and
reports them:

|Control|Sets|
|---|---|
|Depth `d` (`channelDepth`)|`eqLowGain` and `eqHighGain` = 0.5 + 0.125·d, `eqMidGain` = 0.5 - 0.0625·d, `aphexBBDrive` = 0.9·d|
|Sparkle `s` (`channelSparkle`)|`aphexAEMix` = 0.9·s|
|Punch `p` (`channelPunch`)|`compressorThreshold` = 0.7667 - 0.2667·p, `compressorGain` = p/3, `deesserThreshold` = 0.5833 - 0.0833·p, `noiseGateThreshold` = 0.25 + p/6, `noiseGateRange` = √(0.13·p)|

- They change no switch.
- New from the factory, all three are 0.6, but the effects then have the defaults
  of the device, **not** what the formulas give for 0.6. Moving one of the three
  replaces its defaults until the effects are reset.

> [!WARNING]
> Turning Advanced off makes the device reset the effects of the channel: all
> effect values to their defaults and all effect switches on. `channelPan`,
> `channelPanOn` and `channelBypassProcessing` stay, and so do Depth, Sparkle and
> Punch. Turning Advanced on changes nothing else.

**Reset effects.** The device has no reset for Depth, Sparkle and Punch that we
found. oxicaster sets all three to 0.6 while Advanced is off, then turns Advanced
on and off, and on again if it was on before, with 300 ms after each step. The
channel of the Microphone then equals the one in the first dump.

Headset and Wireless come with Advanced off, Processing off and the noise gate
off. The first reset turns the gate on, so "Advanced off, gate off" cannot be
reached again with oxicaster.

### 4.7 Pads

oxicaster changes the values of pads, clears them, makes them and loads sounds on them.
The device takes the values of effect, mixer and MIDI pads, and making and clearing these,
with `transferModeType` 0 (own dumps of 2026-12-27 and, for making pads and changing their
type, of 2026-12-28).
Recorded on 2026-12-27: the RØDECaster App made one pad on bank 3 an effect, mixer and
MIDI pad in turn and moved every control. Recorded on 2026-12-28: it made sound pads on
bank 3, loaded, replaced and cleared sounds, and moved every control of them. The custom
sound of censor was left out.

**Place.** `GUI.selectedBank`, int, is the bank, from 0. With pads on banks 1 to 3, the
arrows of the device go on to an empty bank 4 and then to bank 1 (seen by Felix). So
oxicaster shows the banks with pads and one more; whether a pad on bank 4 brings a bank 5
is unconfirmed. Firmware 1.1.5 allows up to 16 banks
([release notes](https://update.rode.com/notes/streamer_x)); CasterManager reports 8.
A bank has 4 pads. `padIdx` is bank × 4 + position, and the positions run down
the first column, then the second: bottom left on bank 3 is 9. A press sets
`PADBUTTON.padButtonPressed` at `PHYSICALINTERFACE` child 29 + position, whatever the
bank, and `padActive` of the pad. An active pad stays active when the bank changes.

**Nodes.** An assigned pad is a `PAD` in `SOUNDPADS`, an empty one has no node. Its
place among the children says nothing; `padIdx` identifies it. The voice effects are
in the `EFFECTS_PARAMETERS` of `PADEFFECTS` with the same `effectsIdx`.

**What the app does:**

- It sets `SYSTEM.transferModeType` to 2 when the page of the pads opens and to 0 when
  it closes. Changes of values and clearing do not need this. Pads and ducking could be heard
  meanwhile.
- **New pad**: "child added" with an empty node, then one "property changed" for each
  property, `padIdx` last. The same for the effect block, if there is none. Then the
  type's own properties, `padType`, `padName` and `padColourIndex`.
- **Other type**: the effect block back to its defaults, `PAD` removed, and a new one
  added. Name, color and all values are lost, so the app asks first.
- **Clear**: `PAD` removed (`04 01 01 01 d9 01 08` for child 8 of node 217). The effect
  block stays, and is used again by the next pad there. It was still in the dump
  afterwards.
- Choosing an effect pad or its Latching sets `padActive` to `true`.

**New pad.** The values the RØDECaster App starts with, which oxicaster sends too. The full
lists are `new_pad` and `new_voices` in `src/settings/pads.rs`. What is not named here is 0,
`false` or empty.

|Where|Values|
|---|---|
|All pads|`padGain` -12, `padTriggerMode` 1, `padTriggerSend` 2, `padTriggerControl` = `padIdx`, `padTriggerChannel` 1, `padTriggerOn` 127|
|Effect block|`reverbMix`, `echoMix`, `echoLowCut`, `echoHighCut`, `echoDecay` 0.5, `reverbLowCut` 0.666, `reverbHighCut` 0.333, `reverbModel` 0.6, `echoDelay` 0.165, `pitchShiftSemitones` 7, `distortionIntensity` 0.7|
|Effect pad|`padEffectInput` 7, `padEffectTriggerMode` 1|
|Name|`Effect`, `Mixer` or `Trigger` and `padIdx` + 1; oxicaster writes `MIDI` instead of `Trigger`|
|Color|`padIdx`, seen for 9 to 11; oxicaster takes it modulo 12 (assumed)|

oxicaster leaves `padActive` of a new effect pad `false`. An effect block that is left from
an earlier pad is set to these values first.

**All pads:**

|Property|Type|Values|
|---|---|---|
|`padType`|int|1 sound, 2 effect, 3 mixer, 4 MIDI; 0 only while it is made|
|`padName`|string|empty up to 40 characters seen, also `ÄÖÜ ß é`|
|`padColourIndex`|int|0 to 11, from red to pink|

**Effect pad.** `padEffectTriggerMode` (int) is 0 momentary, 1 latching. The app always
sets `padEffectInput` to 7 and has no control for it. With 7, pitch shift was heard on
the Microphone; Headset and Wireless were not tried. The switches are bool, the values
double:

|Effect|Switch|Values|
|---|---|---|
|Reverb|`reverbOn`|`reverbMix` 0 to 1 (level 0 to 10), `reverbLowCut` 0 to 1 (20 to 500 Hz), `reverbHighCut` 0 to 1 (1 to 20 kHz), `reverbModel` 0 small room, 0.2 medium room, 0.4 large room, 0.6 small hall, 0.8 large hall|
|Echo|`echoOn`|`echoMix`, `echoDelay`, `echoDecay` 0 to 1, `echoLowCut` and `echoHighCut` as for reverb|
|Megaphone|`distortionOn`|`distortionIntensity` 0 to 1 in ninths (1 to 10)|
|Robot|`robotOn`|`robotMix` 0, 1/3, 2/3, one for each voice; the app never moved `robotLevel`|
|Voice disguise|`voiceDisguiseOn`|none|
|Pitch shift|`pitchShiftOn`|`pitchShiftSemitones` -12 to 12 semitones, in steps of 0.1 or 1|

Robot, voice disguise and pitch shift exclude each other: the app turns the old one off
before it turns the new one on. The others can be combined. The app shows no numbers
between the ends of reverb and echo, so those conversions are unknown.

**Mixer pad.** `padMixerTriggerMode` (int) is 0 momentary, 1 latching.

|`padMixerMode`|Function|Values|
|---|---|---|
|0|Censor|`padGain` ("Trim"), double, -24 to 0 dB, new -12|
|2|Fade in/out|`padMixerFadeInSeconds`, `padMixerFadeOutSeconds`, double, 0 to 3 s; `padMixerFadeExcludeHost`, bool ("Exclude Microphone")|
|4|Ducking|`DUCKER.duckerDepth`, double, -12 to 0 dB, was -9|

- When the mode changes, the device sets values itself: latching and 3 s for both fades,
  momentary for ducking.
- The fades show up to 5 s in the app, but it never sends more than 3, and shows 3 when
  the page is opened again.
- `duckerDepth` belongs to the whole device, not to a pad.
- Ducking lowers the other sources only while there is sound in the microphone.

> [!CAUTION]
> `padMixerMode` 3, the back channel, reset a Streamer X (reported: CasterManager).
> The app does not offer it.

**Sound pad.**

|Property|Type|Values|
|---|---|---|
|`padFilePath`|string|`/Application/emmc-data/pads/<padIdx + 1>/<file>`, empty without a sound|
|`padPlayMode`|int|0 Toggle, 1 Hold, 2 One Shot|
|`padLoop`|bool|does nothing in One Shot|
|`padReplay`|bool|`true` Replay, `false` Continue; counts only in Toggle. Going to Hold also sent `true` when it was `false`|
|`padEnvStop`, `padEnvFadeOut`|double|1 in every sound pad, 0 in others|
|`padProgress`|double|0 to 1 while it plays|

The sound pads the device comes with have no effect block.

**Pad storage.** The files are on a FAT32 file system on the whole drive (interface 5, a
mass storage; no partition table, no label, 1.97 GB), in the folder `pads/<padIdx + 1>/`.
The drive has a medium only in transfer mode. The RØDECaster App always writes
`sound.wav`, unchanged (22 kHz stayed 22 kHz). The factory sounds have other names
(`pads/1/Airhorn.wav`), so any name works.

|Step|What the RØDECaster App does|
|---|---|
|Enter, leave|`SYSTEM.transferModeType` 2, 0. The medium is there 0.3 to 0.8 s later; Linux had it mounted 1.5 s later (own test)|
|New file|written, then `SYSTEM.remountPadStorage` `true`. The device sets it back to `false` after 0.23 to 0.27 s. Then `padFilePath` and `padName`. The drive stays mounted on the computer|
|New sound pad|as for the other types, then `padType` 1, `padEnvStop` 1, `padEnvFadeOut` 1, `padName`, `padColourIndex`|
|Replace|`padFilePath` empty, the old file deleted, the new one written, remount, `padFilePath`, `padName`|
|Other type|`padFilePath` empty, the file and the empty folder deleted, `PAD` removed, a new one added, remount|

The microphone and the pads stay audible in transfer mode, and a pad plays its new sound
in it. The order of oxicaster differs
([ADR 0003](docs/adr/0003-load-the-new-sound-before-the-old-one-goes.md)): it sets
`padFilePath` from the empty text to another file name. On a Pro II, 1 and 3 of
`transferModeType` mean other things (reported: OpenStentor). The device trusts the
extension of a file (reported: AccessCaster 1dd8fe8).

**MIDI pad.** All int, except `padTriggerCustom`:

|Property|Values|New|
|---|---|---|
|`padTriggerMode`|0 momentary, 1 latching|1|
|`padTriggerCustom`|bool; `false` is "Default"|`false`|
|`padTriggerType`|0 control change, 1 note|0|
|`padTriggerControl`|0 to 127, the control or note|`padIdx`|
|`padTriggerChannel`|1 to 16|1|
|`padTriggerOn`, `padTriggerOff`|0 to 127|127, 0|
|`padTriggerSend`|0 press, 1 release, 2 both|2|

When `padTriggerCustom` turns false, the device sets control, channel, on and send back to
the values in the column "New" (own dumps; off was 0 before). They stay when it is turned on
again. `padTriggerMode` went from 0 to 1 in the same session; whether the device did that is
unconfirmed.

The messages in the recording fit these values, for a control change and for a note.
Each change of the bank on the device also sends control 0 on channel 1 with the number
of the bank, from 0. The default of the first pad of bank 1 uses the same control.

### 4.8 No levels

The 18 `METER` nodes are 0 (12, stereo) or 1 (6, mono) in every dump, and 37
minutes of recording had no change of them. On a Pro II, `GUI.broadcastMeters` has
no effect (reported: AccessCaster, `PROPERTY_LIST_PRO2.md`) and there is no value
for the gain reduction (reported: OpenStentor).

### 4.9 What the RØDECaster App writes when it connects

Seen once: the headphone level of the Microphone and the stream levels of USB 1 and
USB 2 from 0 to 0.71, and `channelAdvancedProcessing` at `CHANNEL` 37 to `true`.
Take this into account when comparing dumps around a session of that app.

## 5. Evidence

|What|Result|
|---|---|
|Three dumps around three changes on the device|exactly three properties changed (gain 54 → 46, mute, bank of the pads); after putting them back, the old values|
|USB recording of the RØDECaster App|each fader moved on its own, each effect value to both ends; the dump after it differed from the one before only in the six values the recording predicted|
|Every setting changed with oxicaster (the link only at USB 2)|no dump had another change, and after putting everything back it equaled the first|
|Headset and Wireless: 30 values, 8 switches, Advanced, Depth, Sparkle, Punch|only the own node changed; after putting them back, 0 of 3164 entries differed|
|Reset effects|tested with Advanced on and off|
|P48, Instrument, gain for instruments|a dump after each write, with P48 on its own and in both orders with Instrument; after putting everything back, 0 of 3164 entries differed|
|USB recording of the RØDECaster App with one pad on bank 3|no write to a pad of bank 1 or 2; the dump after it differed from the one before only in the effect block left behind and the value of [4.9](#49-what-the-rødecaster-app-writes-when-it-connects)|
|Values of an effect, mixer and MIDI pad on bank 3, changed with oxicaster in two rounds|the dumps after them differed from the ones before in 25 and 16 values: only of these three pads, the effect block of the first, and `duckerDepth`. The second has a new name, the excluded Microphone, and the MIDI message, channel and values|
|An effect pad and a mixer pad made on bank 3, the second then changed to a MIDI pad|the dump after it differed from the one before only in these two pads, their effect blocks, which had the values sent, and the selected bank|
|An effect pad cleared with oxicaster, then the color of the mixer pad behind it|the dump after it differed from the one before only in the missing `PAD` and that color|
|USB recording of the RØDECaster App with sound pads on bank 3, with the traffic of the drive|the table of [4.7](#47-pads)|
|All sounds read from Linux in transfer mode, the drive mounted read-only|six files, all of them play; 0 of 3296 entries differed afterwards|
|Sounds loaded, replaced, exported and cleared with oxicaster on bank 3, from WAV and MP3 files, every play setting changed, and types changed from and to sound|all of it worked, says Felix; the dump after it differed from the one before only in the three new pads, two values of an effect block that were set to their defaults, and the color of a pad on bank 3 that Felix thinks he changed; `transferModeType` was 0|
|USB recording of the RØDECaster App with its four mix presets and a custom profile|the table of [4.3](#43-mix-levels)|
|Live displays|tested with Felix's voice|

Raw dumps and the HID packets of the recording (`rode-app.pcap`) are only in the
local `/dumps/`. `tests/fixtures/streamer-x.reports` is a redacted dump.

A new setting can be written when a dump of this device shows its path, type, range
and conversion, and is done when a fresh dump has the written value.

## 6. Open questions

- What does `channelOutputMute` mean? To be settled before it is ever written.
- What is the anchor in `mixLevelWithAnchor`?
- What does the RØDECaster App do when it links unequal levels? Seen only with
  equal ones.
- Does turning Instrument off set Punch, or change P48?
- Is the gain of Wireless in dB?
- Do mix levels follow the dB table of the Pro II?
- What is the HID interface of `19f7:0051` for?
- Does the device show another empty bank once bank 4 has a pad?
- What does `padEffectInput` 7 mean, and does an effect pad act on Headset and Wireless?
- How do the cuts, delay and decay of reverb and echo convert between their ends?

## 7. Recording the RØDECaster App

Felix's setup, in `~/vms/windows` on his computer: dockur/windows with Windows 11,
the RØDECaster App, USB passthrough and a recording.

```sh
cd ~/vms/windows
docker compose -f compose.yml up -d                          # no USB, http://127.0.0.1:8006
docker compose -f compose.yml -f compose.capture.yml up -d   # USB and recording, no network
docker compose -f compose.yml -f compose.unify.yml up -d     # the same for UNIFY, also as 0055
docker compose down
```

- `compose.capture.yml` passes only `19f7:0038` through. QEMU writes the USB
  traffic to `storage/streamer-x.pcap`.
- `compose.unify.yml` starts the VM without the device. `usb-handover.py` there hands
  `0038` or `0055` to it while it runs, and writes a recording of its own each time:
  `storage/unify-<id>-<time>.pcap`. The command is in the compose file.
- The recording has the serial number and sound in it, grows by about 100 MB a
  minute and is overwritten at the next start. It never goes into the repository.
- While the VM has the device, Linux has neither the device nor its audio. After
  `docker compose down` it is back without replugging.
- In the VM, decline firmware updates (dockur has no USB hotplug) and formatting
  drives (the device shows a mass storage).

After a failed firmware update, according to
[RØDE](https://help.rode.com/hc/en-us/articles/8280402442255): hold P48 while
plugging into USB 1, delete `usb-update.img` on the drive that appears, plug in
again and repeat the update, on Windows 10 only.

## Sources

|Project|Commit|License|Used for|
|---|---|---|---|
|[OpenStentor](https://github.com/BaptGosse/OpenStentor)|`d3a26ac`|MPL-2.0|`crates/protocol`, `crates/device/src/session.rs`; values in `docs/protocol/values.md` (effects: 5.1 and 5.2)|
|[CasterManager](https://github.com/ernestoacostame/CasterManager)|`c01b150`|MIT|the only source found for the Streamer X: `src/backend/state_manager.py`, `patches/`|
|[rcp2-cli](https://github.com/x1h0/rcp2-cli)|`c2f5591`|MIT|Rust CLI, the base of CasterManager|
|[rodey](https://github.com/seanheiney/rodey)|`bc3e70a`|MIT|`docs/PROTOCOL.md`: handshake and dangers|
|[AccessCaster](https://github.com/ShaunPreece/AccessCaster)|`1dd8fe8`|GPL-3.0|`docs/RODECASTER_PROTOCOL.txt`; read for facts only, never copy code|
