# SMART pads: how other projects configure them

Research of 2026-12-26: how rcp2-cli and CasterManager configure the pads, whether
effects work too, and where the configuration lives. Only source code, RØDE's
guide and existing dumps were read; nothing was sent to the device.

> [!NOTE]
> On 2026-12-27 the RØDECaster App was recorded with a pad of Felix's Streamer X.
> [SPEC.md 4.7](../../SPEC.md#47-pads) has the results and takes precedence.
> It settles the ranges, what is written for an effect pad, and that clearing a pad
> leaves its effect block, unlike on the Pro II.

Marks as in [SPEC.md](../../SPEC.md): **own dump** is Felix's Streamer X, **reported**
is from another project, mostly about a Pro II or Duo, **assumed** is untested.

## Result

- Effect pads can be configured over the control interface. CasterManager creates
  and edits them; rcp2-cli only shows them.
- The assignment and the effect parameters are in the state tree of the device,
  not in the app.
- RØDE names only the RØDECaster App and UNIFY for configuring pads of the
  Streamer X [R]. On the device, pads are pressed and banks switched.
- The effects are probably computed by the DSP of the device (assumed).

## State tree

- `SOUNDPADS` has one `PAD` child per assigned pad. Its place among the children says
  nothing about its slot: in our dump the last child has `padIdx` 1 (own dump).
- `padIdx` = bank × 4 + position (reported: CasterManager, 8 banks of 4 pads).
  Positions run down the first column, then the second: RØDE's guide numbers the
  default MIDI controllers that way [R], and CasterManager uses the order
  `[0, 2, 1, 3]` for the grid.
- `PADEFFECTS` has one `EFFECTS_PARAMETERS` child per effect pad, with
  `effectsIdx` equal to the `padIdx` (own dump: 2 and 3).
- The `EFFECTS_PARAMETERS` nodes directly below the root have `effectsIdx` 0 to 10
  (own dump). They are the effects of the channels (reported: OpenStentor).
- `PHYSICALINTERFACE` has 64 `PADBUTTON` children from index 29 on, with
  `padButtonPressed` (own dump).

### Pads in our dump

|`padIdx`|Name|`padType`|Notes|
|---|---|---|---|
|0|Airhorn|1|`padPlayMode` 2|
|1|Censor|3|`padMixerMode` 0, `padMixerTriggerMode` 0|
|2|Pitch Up|2|`pitchShiftOn`, 7 semitones, `padEffectTriggerMode` 1|
|3|Voice Disguise|2|`voiceDisguiseOn`, `padEffectTriggerMode` 1|
|4 to 7|Music_Bed, Applause, Crickets, Trombone|1|`padPlayMode` 0|

### Properties of `PAD`

Names are from our dump, meanings reported by OpenStentor (`values.md`, section 6).

|Property|Meaning|
|---|---|
|`padType`|0 empty, 1 sound, 2 effect, 3 mixer, 4 MIDI|
|`padName`, `padColourIndex`|name; color 0 to 11|
|`padPlayMode`|0 toggle, 1 hold, 2 one shot|
|`padLoop`, `padReplay`|loop; start again instead of resuming|
|`padGain`|dB, -12 on every pad in our dump; limits unknown|
|`padFilePath`|`/Application/emmc-data/pads/<padIdx + 1>/<file>`|
|`padEnvStart`, `padEnvFadeIn`, `padEnvFadeOut`, `padEnvStop`|positions in the sound, 0 to 1|
|`padEffectTriggerMode`, `padMixerTriggerMode`|0 momentary, 1 latching|
|`padEffectInput`|source of the effect, see [Open questions](#open-questions)|
|`padMixerMode`|0 censor, 1 trash talk, 2 fade in/out, 3 back channel, 4 ducking|
|`padTrigger*`|MIDI message; `padTriggerControl` defaults to `padIdx`|

### Properties of `EFFECTS_PARAMETERS`

Several effects can be on at once [R]. Defaults are from our dump, ranges
reported by OpenStentor (`values.md`, 5.5); `-` means not found.

|Effect|Switch|Parameters (default)|Range|
|---|---|---|---|
|Reverb|`reverbOn`|`reverbMix` (0.5), `reverbLowCut` (0.666), `reverbHighCut` (0.333), `reverbModel` (0.6)|model: 0, 0.2, 0.4, 0.6, 0.8; others -|
|Echo|`echoOn`|`echoMix` (0.5), `echoDelay` (0.165), `echoDecay` (0.5), `echoLowCut` (0.5), `echoHighCut` (0.5)|delay up to 1 s [R]; others -|
|Megaphone|`distortionOn`|`distortionIntensity` (0.7)|multiples of 1/9|
|Robot|`robotOn`|`robotMix` (0), `robotLevel` (0)|mix: 0, 1/3, 2/3, one per robot; level unknown|
|Pitch shift|`pitchShiftOn`|`pitchShiftSemitones` (7)|-12 to 12 semitones, not normalized|
|Voice disguise|`voiceDisguiseOn`|none||

## What the projects do

||rcp2-cli|CasterManager|
|---|---|---|
|Streamer X|no|yes, with a patched rcp2-cli|
|Name, color, gain, play mode|yes|yes|
|Load sounds|yes|yes|
|Effect pads|type shown only|create, and set all six effects|
|Mixer pads|type shown only|censor, fade in/out, ducking|
|MIDI pads|no|tab without effect on the device|

### Creating an effect pad (CasterManager)

`_hw_make_fx_pad` in `src/backend/state_manager.py`:

1. Add an `EFFECTS_PARAMETERS` child to `PADEFFECTS` when the pad has none, and set
   `effectsIdx` and the defaults. Its comment says that the device does not do
   this by itself.
2. Remove a `PAD` of another type. Its comment says that changing the type in
   place deletes the pad.
3. Add a `PAD` child to `SOUNDPADS` and set all its properties, with `padType` 2.
4. Read a fresh dump and check that the effect block is there.

After that, each control is one "property changed" on the effect block. Nodes are
added with message kind 3 and removed with kind 4 ([SPEC.md 3.3](../../SPEC.md#33-messages)).
When an effect pad is removed, a Pro II removes its effect block by itself, a
moment later (reported: OpenStentor).

The README of CasterManager says that reverb and echo are not written. The code at
this commit writes them. Its older `assignPadEffect` puts an effect number into
`padTriggerControl`, which is the MIDI controller; the UI no longer calls it.

### Loading a sound (rcp2-cli)

`crates/rcp2-core/src/ops/upload.rs` and `pad.rs`; WAV or MP3, at most 100 MB (its
own limit):

1. Set `SYSTEM.transferModeType` to 2; the pad memory appears as a USB drive.
2. Copy the file to `pads/<padIdx + 1>/sound.<ext>`.
3. Unmount, set `transferModeType` to 0, wait 500 ms.
4. Set `SYSTEM.remountPadStorage` to `true`, wait 1 s.
5. For a new pad, add the `PAD` node and set its properties.

The Streamer X has no audio functions in transfer mode [R].

## Risks

- **Wrong pad.** Child indices shift when nodes are added or removed. CasterManager
  wrote effects to other pads through stale paths, fixed in `ec37c21`. Always find
  nodes by `padIdx` and `effectsIdx` in the current tree.
- **Duplicate nodes.** Bursts of writes created several `PAD` nodes for one slot
  (CasterManager, `7315e3e`).
- **Back channel.** `padMixerMode` 3 fired the censor tone and reset a Streamer X
  (CasterManager, `99747e4`). Never offer it. RØDE lists only censor, fade in/out
  and ducking for the Streamer X [R].
- **`PADRECORDER`.** Recording to a pad restarted a Pro II three times out of three
  (AccessCaster, quoted by OpenStentor). Leave it alone.

## Open questions

- What does `padEffectInput` 7 mean? Both effect pads in our dump have it, and
  CasterManager always writes it on the Streamer X. As an `inputId`, 7 would be
  USB 1, not a microphone. Do not write it until this is settled.
- Which ranges and conversions do the reverb and echo parameters have?
- What does the Streamer X report when an effect pad is pressed?
- Does it remove the effect block of a removed pad like the Pro II?

## Suggested steps for oxicaster

1. **Edit existing effect pads**: switches, parameters, latching or momentary. This
   needs only "property changed".
2. **Create, clear and change the type of pads**: needs "child added" and "child
   removed", which [SPEC.md 2.2](../../SPEC.md#22-writing) excludes. A decision of its
   own, with an ADR.
3. **Load sounds**: last, as planned.

Before step 1, the evidence is missing: the recording of the RØDECaster App has no
change of a pad. A new one ([SPEC.md 7](../../SPEC.md#7-recording-the-rødecaster-app))
should move every effect control to both ends and press an effect pad. Creating and
clearing an effect pad in the same recording also covers step 2.

## Sources

|Source|Version|Used for|
|---|---|---|
|[rcp2-cli](https://github.com/x1h0/rcp2-cli)|`c2f5591`|`crates/rcp2-core/src/pad.rs`, `form.rs`, `ops/pad.rs`, `ops/upload.rs`|
|[CasterManager](https://github.com/ernestoacostame/CasterManager)|`c01b150`|`src/backend/state_manager.py`, `src/qml/SmartPadsView.qml`, `patches/`|
|[OpenStentor](https://github.com/BaptGosse/OpenStentor)|`d3a26ac`|`docs/protocol/values.md`, `crates/device/src/pads.rs`, `pads/ops.rs`|
|[R] [RØDE, Using the SMART Pads](https://rode.com/en-gb/user-guides/streamer-x/using-the-smart-pads)|read 2026-12-26|functions of the pads|
|Own dump|2026-12-24, firmware 1.2.1|`dumps/bye-after.json`, local only|
