---
name: oxicaster
description: A console whose light means sound
colors:
  background: "#0c0c0c"
  surface: "#171717"
  raised: "#242424"
  raised-hover: "#303030"
  raised-pressed: "#3d3d3d"
  groove: "#090909"
  line: "#2e2e2e"
  edge: "#6c6c6c"
  unlit: "#7b7b7b"
  text: "#f3f3f3"
  text-muted: "#a8a8a8"
  on-light: "#0c0c0c"
  warning: "#ffc24d"
  alarm: "#ff5a4f"
  source-microphone: "#ff4fa0"
  source-headset: "#7bf03e"
  source-wireless: "#1fd6f7"
  source-pads: "#ff4b45"
  source-usb-1: "#ff9124"
  source-hdmi: "#1fd65c"
  source-usb-2: "#a473ff"
typography:
  title:
    fontFamily: "Barlow"
    fontSize: "20px"
    fontWeight: 600
    fontFeature: "tnum"
  value-large:
    fontFamily: "Barlow"
    fontSize: "17px"
    fontWeight: 600
    fontFeature: "tnum"
  body:
    fontFamily: "Barlow"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.4
    fontFeature: "tnum"
  label:
    fontFamily: "Barlow"
    fontSize: "12px"
    fontWeight: 400
    fontFeature: "tnum"
rounded:
  md: "6px"
  lg: "8px"
  full: "9999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
components:
  pad:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.lg}"
    height: "56px"
  pad-chosen:
    backgroundColor: "{colors.source-microphone}"
    textColor: "{colors.on-light}"
    rounded: "{rounded.lg}"
    height: "56px"
  effect-tile:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.lg}"
    padding: "8px"
  effect-tile-chosen:
    backgroundColor: "{colors.raised-hover}"
    textColor: "{colors.text}"
    rounded: "{rounded.lg}"
    padding: "8px"
  button:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    height: "32px"
  button-primary:
    backgroundColor: "{colors.text}"
    textColor: "{colors.on-light}"
    rounded: "{rounded.md}"
    height: "32px"
---

# Design

## Overview

**A console whose light means sound.** The window is matte black and stays that way until a source is there. The Streamer X has no faders of its own; this window is where they are, so they are the largest thing in it and the only form a value takes.

The scene: a desk in a dim room, a game or a call in front, the window beside it. That forces dark, and it forces large values that read at a glance. There is no light theme.

The signature is the **motor fader**: choosing another microphone moves the same three faders to its values, and the color goes with them. Whatever the hand does not move travels; whatever the hand moves is there at once.

## Colors

Black, white and neutral greys without a tint, and one color for each source.

- **The colors of the sources** are the ones the device has for them (`inputColour`), as bright as its lit pads. They appear only on what belongs to that source: its pad, its faders, its link, its effects, its sound.
- **`unlit`** replaces the color of whatever does nothing: an effect that is off, all effects while Processing is off, the mix faders of a muted microphone.
- **White** is for what belongs to no source: text, focus, primary buttons, the meter of the stream mix.
- **`warning` and `alarm`** are for too loud, silenced and failed. They always stand with words or a place that says the same.
- `edge` marks what can be pressed, `line` only divides.

**The light rule:** nothing gets a source's color for decoration. If it is lit, it sounds or could.

## Typography

One family, Barlow, bundled, always with figures of equal width, because values change in place. Weights carry hierarchy: 600 for values of the large faders and headings, 500 for other values and controls, 400 for the rest. Nothing is smaller than 12 px.

## Layout

The window draws its own frame: 12 px of shadow around it, where the pointer resizes it, corners of 12 px, and none of both where it touches an edge of the screen. The header is the title bar. Its buttons stand where the desktop has them, and only those it has.

The chosen microphone is the one selected on the device: choosing it in the app selects it there, and the app follows the device. A held fader stays until the hand lets go.

The sources stand in the order of the RØDECaster App: Pads, HDMI, USB 1, USB 2. A closed chain in the color of the source means that its two levels move together, an open gray one that they do not.

Two pages. **Mixer**: on the left the microphones with the faders of the chosen one, then the other sources, then the stream mix; below, across the width, the effects of the chosen microphone. **Device**: the state tree and what changed in it.

- The tracks of the faders take the height the window has left (`Sizes` in `src/app/mixer.rs`), and the columns take its width. The whole mixer fits into 960x600, where the tiles leave out their pictures; it scrolls only when notices take more room.
- All faders of the upper row have the same track, so equal levels stand at equal heights across all sources.
- 12 px between panels, 8 px between things of a kind, 16 px between groups.

## Elevation & Depth

Tonal: `background`, `surface`, `raised`, and `groove` for what lies below the surface. Shadows belong to two things. The caps of the faders have a soft one below them, because they stand above their track. The chosen pad throws its own color downward, because it is a light.

## Shapes

6 px for controls and pictures, 8 px for panels, pads and tiles, round for tracks and switches. No panel inside a panel.

## Components

- **Fader:** value above, track, label below. White cap with one dark line. The fill grows from where the setting does nothing: 0 dB, the center, or the lower end. A mark on mix levels shows where a source is as loud as it comes in. A click changes nothing; dragging starts from where the cap is. A fader that cannot be moved loses its white cap and its color.
- **Pad:** chooses a microphone. Shows its gain, or that it is muted, also while another is chosen. Keys 1, 2 and 3 do the same.
- **Input switch:** P48 and Instrument, left of the gain, because they belong to the input and not to the effects. Filled with the color of the source while on. Headset and Wireless keep the place empty, so the faders do not move.
- **Effect tile:** name, switch, and the picture of what the effect does with its settings. Pressing it shows that effect large; its switch works without that.
- **Picture:** curves are computed from the settings. The live sound is behind them, in the color of the microphone, grey when nothing of it is in the stream mix. The part an effect acts on is lit fully. Gate and compressor show the last 5 seconds: the level before the effect as a surface, the level after it as a bright line, and the threshold; what is between surface and line was taken away. Without sound they show their curve instead. Few marks give the scale.
- **Advanced off:** no tiles and no single effects, but two pictures, each beside its faders: Tone, for Depth and Sparkle, over the pitch, and Dynamics, for Punch, over the last 5 seconds. A caption below each fader says what it does. The exciter is a light in the lows and in the highs and not part of the curve, because it adds harmonics and no gain. The panel keeps its height when Advanced is flipped.
- **Point:** each band of the equalizer is one, to be dragged to the side for its frequency and up and down for its gain. The same settings have faders, which the keyboard uses. Only what can be dragged looks like a point.
- **Estimates** begin with the word "Estimate". The device does not say what its effects do.
- **Motion:** 320 ms, ease-out-quint, for faders, curves and the color together, around the color wheel. Steps of up to 3 % are not animated. Nothing moves at rest.

## Icon

The signature in one picture: the wave of a voice whose middle is a motor fader, in the color of the Microphone on matte black. The source is `packaging/io.github.cebor.oxicaster.svg`; the packages make the bitmaps from it. No blur in it, because not every desktop draws that.

## Do's and Don'ts

- Do show a value as a fader, and the same fader everywhere.
- Do keep a value readable where its control is locked.
- Do say in words what a color says.
- Don't use the color of a source for a button, a heading or a frame that has nothing to do with it.
- Don't show a level the device or the sound did not give; say what is missing instead.
- Don't add glow to anything but the chosen pad.
