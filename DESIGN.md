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
  source-button:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.lg}"
    height: "56px"
  source-button-chosen:
    backgroundColor: "{colors.source-microphone}"
    textColor: "{colors.on-light}"
    rounded: "{rounded.lg}"
    height: "56px"
  pad:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text}"
    rounded: "{rounded.lg}"
    size: "126px"
  segment:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.text-muted}"
    rounded: "{rounded.md}"
    height: "32px"
  segment-chosen:
    backgroundColor: "{colors.raised-pressed}"
    textColor: "{colors.text}"
    rounded: "{rounded.md}"
    height: "32px"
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

**A console whose light means sound.** The window is matte black and stays that way until a source is there. The Streamer X has no faders of its own; this window is where they are, so they are the largest thing in it and the form of every value of the mixer, and of Depth, Sparkle and Punch. A single effect value and a pad are not mixed but set up: they take the form of what they do.

The scene: a desk in a dim room, a game or a call in front, the window beside it. That forces dark, and it forces large values that read at a glance. There is no light theme.

The signature is the **motor fader**: choosing another microphone moves the same three faders to its values, and the color goes with them. Whatever the hand does not move travels; whatever the hand moves is there at once.

## Colors

Black, white and neutral greys without a tint, one color for each source, and the twelve colors a pad can have.

- **The colors of the sources** are the ones the device has for them (`inputColour`), as bright as its lit pads. They appear only on what belongs to that source: its source button, its faders, its link, its effects, its sound.
- **The colors of the pads** (`pad` in `src/app/theme.rs`) are the twelve of the RØDECaster App, as bright as the lit pads. They appear only on the pad and on what sets it, and in the choice of its color.
- **`unlit`** replaces the color of whatever does nothing: an effect that is off, a voice effect that is off, all effects while Processing is off, the mix faders of a muted microphone.
- **White** is for what belongs to no source: text, focus, primary buttons, the meter of the stream mix.
- **`warning` and `alarm`** are for too loud, silenced, diverted and failed. They always stand with words or a place that says the same.
- `edge` marks what can be pressed, `line` only divides.

**The light rule:** nothing gets a source's color for decoration. If it is lit, it sounds or could. A pad is lit while it is active on the device, not while it is chosen.

## Typography

One family, Barlow, bundled, always with figures of equal width, because values change in place. Weights carry hierarchy: 600 for values of the large faders, numbers and headings, 500 for other values and controls, 400 for the rest. Nothing is smaller than 12 px.

## Layout

The window draws its own frame: 12 px of shadow around it, where the pointer resizes it, corners of 12 px, and none of both where it touches an edge of the screen. The header is the title bar. Its buttons stand where the desktop has them, and only those it has. On the mixer page, the presets and Custom stand in its middle; in a window narrower than 1140 px they are smaller, and the name of the device gives way to them.

The chosen microphone is the one selected on the device: choosing it in the app selects it there, and the app follows the device. A held fader stays until the hand lets go.

The sources stand in the order of the RØDECaster App: Pads, HDMI, USB 1, USB 2. A closed chain in the color of the source means that its two levels move together, an open gray one that they do not.

Three pages. **Mixer**: on the left the microphones with the faders of the chosen one, then the other sources, then the stream mix; below, across the width, the effects of the chosen microphone. The button beside the link of USB 1 puts the Virtual sources there, the button below the stream mix the Monitor, and choosing a microphone brings the effects back. The upper row stays in sight all the time. **Pads**: on the left the banks and the four pads of one, placed as on the device; on the right what the chosen pad does: name, color and trigger on top, its function in the middle, and at the bottom, always in sight, whether a press on it is heard now, and "Clear pad". Looking at a bank leaves the device at its own; a white dot marks that one. **Device**: the state tree and what changed in it.

- The tracks of the faders take the height the window has left (`Sizes` in `src/app/mixer.rs`), and the columns take its width. The whole mixer fits into 960x600, where the tiles leave out their pictures; it scrolls only when notices take more room. The same holds for each function of a pad, whose picture takes the height that is left.
- All faders of the upper row have the same track, so equal levels stand at equal heights across all sources.
- Unless the window is low, the faders of the Virtual sources and of the Monitor are as large as those of the chosen microphone. The programs are drawn larger where the lower panel is high enough for three rows of them.
- 12 px between panels, 8 px between things of a kind, 16 px between groups.

## Elevation & Depth

Tonal: `background`, `surface`, `raised`, and `groove` for what lies below the surface. Shadows belong to two things. The caps of the faders have a soft one below them, because they stand above their track. The chosen source button and an active pad throw their own color downward, because they are lights.

## Shapes

6 px for controls and pictures, 8 px for panels, source buttons, pads and tiles, round for tracks and switches. No panel inside a panel.

## Components

- **Fader:** value above, track, label below. White cap with one dark line. The fill grows from where the setting does nothing: 0 dB, the center, or the lower end. A mark on mix levels shows where a source is as loud as it comes in. A click changes nothing; dragging starts from where the cap is. A fader that cannot be moved loses its white cap and its color.
- **Source button:** chooses a microphone. Shows its gain, or that it is muted, also while another is chosen. Keys 1, 2 and 3 do the same.
- **Button for the Virtual sources:** USB 1 has a name like the other sources. Beside its link stands a second button of the same size, three faders without a word, which a tooltip names. It is filled with the color of USB 1 while the lower panel shows the Virtual sources, has an edge and an icon in that color while they are on, and is grey while they are off. It does not shine. The shown microphone then keeps an edge in its color. A warning triangle takes the place of the icon when the Virtual sources are too loud together and another panel is open.
- **Virtual source:** a panel with icon, name and mute on top, below them in the middle a fader with the level bar beside it, and the programs at the bottom. The room for those is the same in all of them, so equal levels stand at equal heights and no fader moves when a program comes or goes; what does not fit is scrolled. All are in the color of USB 1, because they are one source of the device; name and icon tell them apart. Pressing the name opens a small editor to rename it, choose another icon or remove it. System can only be renamed. A name that cannot be used is said to be so below the field while it is typed. Removing one with programs asks first and names them. "Add" at the end of the line above opens the same editor for a new one; with six, "Six at most" stands there instead. The top of the fader is the original loudness.
- **Level bar:** the sound after fader and mute as segments in a dark groove, like the lights of a console, from -60 to 0 dB, in the color of the source, above -12 dB and -3 dB in the colors of the warning. One segment stays lit for a second where the sound was loudest and then falls onto the level like something that was let go: slowly at first, then faster and faster, gliding and not from segment to segment. Silence is an empty groove; a level that is not known is only an outline. The two bars of the stream mix are the same in white.
- **Program:** its name on a raised strip, bright while it plays, dimmed while it is silent. One alone takes the whole width, two share it where there is room. A place without a program is dashed and says so. It is dragged to another Virtual source, whose panel gets an edge in the color of USB 1 meanwhile. A click, a right click and Enter open the same menu with all places, above the program. A name that does not fit is shown in full in the line above while the pointer or the keyboard is on it. Programs for which the user chose another sound card stand at the right of that line and can be dragged from there.
- **Without the Streamer X:** the line above the Virtual sources names the sound card they play on meanwhile, in the color of warnings, before every other warning. Where the Virtual sources are not shown, a line below the header says the same.
- **Service gone:** while it starts again, everything stays as it was and the line above says so. When it has given up, the switches are off, the line says why in the color of warnings, and "Try again" beside it turns on again what was on, unless only a new window helps. Where that line is not shown, one below the header says why it is off, but nothing about a restart, which is over in a moment.
- **No start at login:** the line above the panel says why, and what follows from it, in the color of warnings. It takes the place of the tips only: every other hint comes first. An entry that cannot be removed is said in the same place.
- **Virtual sources off:** what they do and what turning them on changes, in words, beside the four places as dashed outlines.
- **Too loud together:** a sentence in the warning color in place of the hint, saying what to do. The sound itself is not touched.
- **Monitor:** the button below the level bars of the stream mix has the form of a source button: its name, and below it its state: off, on, muted, or waiting for its sound card. It is white, because the stream mix belongs to no source. Its panel has the volume with a level bar, the sound cards as a list, and what one hears there in words. The Streamer X is not in the list. The line above says when the sound card itself is turned down in the settings of the system, and in the color of warnings when nothing is heard because of that. Turning it on for the first time asks, because speakers can feed back into the microphone.
- **Pad:** a square with a small picture of what it does, its name, and the same in words ("Pitch +7"), edged in its color. Where there is nothing to draw, an icon stands in the picture. Several voice effects show the picture of the first. Lit while it is active, and the words end with "on". The chosen one has a white ring 3 px around it, so that choice and light stay apart. An empty place is dashed; chosen, it offers four tiles, one for each type a new pad can have, with an icon, the name and what it does. They have no pad color, because nothing is lit, and one click makes the pad, or for a sound pad opens the choice of a file. A file can also be dropped on any place that can take it; that place gets the hover color while the file is over it.
- **Sound pad:** loading and exporting on top, then what a press does, then one sentence that says the same in words. No waveform: the device does not give the sound out while it is at rest. While a sound is loaded, its place says so and that the device must stay plugged in; the other pads are locked.
- **Segments:** a few choices side by side, all in sight, the chosen one lighter and semibold. The colors of a pad are the same with swatches. Where the setting is locked, only the chosen word stays. The type of a pad is chosen the same way at its top; another one asks first, because the name and the values of the old pad are lost. Its color stays.
- **Presets:** segments in the title bar, the four presets and then Custom. They have no color, because they belong to several sources. An asterisk behind the name says that a fader was moved since the preset was chosen; it stands in the space beside the name, so no button moves. A tooltip says what each one does, or that pressing a changed one brings it back. Choosing one asks nothing, because Custom is kept; the faders travel to their places. Where the mix levels are locked, only the chosen word stays.
- **Bank:** a raster of its four pads in their colors, placed as on the device, above its number. A color is at full strength while its pad is active, an empty place only an outline. The white dot beside the number marks the bank of the device.
- **Voice effect tile:** like an effect tile, with its main value beside the switch. The three that can be combined stand apart; the three that exclude each other are one block with lines between them. A caption above each group says which is which.
- **Choices:** a few forms of one thing over the whole width, each with a small picture above its name: rooms, functions of a mixer pad. The chosen one is edged in the color of the pad.
- **Number:** a value of an effect or a pad in figures, its label above, or beside it in a low window. It stands below the picture that shows the same, and is what the keyboard uses. Dragging it up and down works as on a fader, and a click changes nothing. Those of a MIDI pad have no picture; they are typed instead.
- **Input switch:** P48 and Instrument, left of the gain, because they belong to the input and not to the effects. Filled with the color of the source while on. Headset and Wireless keep the place empty, so the faders do not move.
- **Effect tile:** name, switch, and the picture of what the effect does with its settings. Pressing it shows that effect large; its switch works without that.
- **Picture:** curves are computed from the settings. The live sound is behind them, in the color of the microphone, grey when nothing of it is in the stream mix. The part an effect acts on is lit fully. Gate and compressor show the last 5 seconds: the level before the effect as a surface, the level after it as a bright line, and the threshold; what is between surface and line was taken away. Without sound they show only the threshold and say in words why: a level is never made up. Few marks give the scale.
- **When, How much, How fast:** noise gate, compressor and de-esser are three pictures side by side, each with the values that are set in it below. When: the live sound and the threshold. How much: the level behind the effect for each level before it, or how far the gate turns a pause down. How fast: the times, not to scale. The other effects need one picture. The same panel height as with Advanced off.
- **The line above the effects** says in one sentence what the chosen effect does with its values, and changes while one is dragged. While the pointer or the keyboard is on a value, it says what that value is for. Under the pointer, the point and the number of the value are both lit. Every value has such a sentence, of at most about 50 characters.
- **Slope:** the four slopes of the high-pass filter are buttons with a small picture, because there are no others.
- **Default:** a double click on a number or a point of an effect, or Delete, brings back the default of the device, without a question: it is one value, seen at once. Gain, mix levels, Depth, Sparkle, Punch and pads have no such thing; they never jump.
- **Advanced off:** no tiles and no single effects, but two pictures, each beside its faders: Tone, for Depth and Sparkle, over the pitch, and Dynamics, for Punch, over the last 5 seconds. A caption below each fader says what it does. The exciter is a light in the lows and in the highs and not part of the curve, because it adds harmonics and no gain. The panel keeps its height when Advanced is flipped.
- **Point:** stands where its value can be seen, such as the end of a fade or a band of the equalizer, and follows the pointer; the keyboard has the numbers. One with two values goes in both directions. In the pictures of an effect it has its name beside it, except for the times in a low window. Only the ratio moves slower than the hand: its whole range is a few dB in the picture, too little to aim at. Only what can be dragged looks like a point.
- **Lights:** the ten steps of the megaphone, rising. The only values a click sets, because each step is a button.
- **Estimates** begin with the word "Estimate". The device does not say what its effects do. The curves of echo, reverb, fades and ducking are drawn and not measured.
- **About:** opens from the name of the app in the title bar, which looks like a button only under the pointer or the keyboard. The logo is drawn and not a picture: as the box opens, its fader rises once and the voice grows with it. The licenses of everything in the program are text in the same box, and their button is missing where no package has installed them.
- **Update:** a button in the title bar, only while there is something to do: a new version to get, or an installed one to change to. It has no color of a source, and no dialog ever asks. In a narrow window it is a picture without its word, and "Connected" gives way to it.
- **Motion:** 320 ms, ease-out-quint, for faders, curves and the color together, around the color wheel. Steps of up to 3 % are not animated. The mark of a level bar falls on its own terms. Nothing moves at rest.

## Icon

The signature in one picture: the wave of a voice whose middle is a motor fader, in the color of the Microphone on matte black. The source is `packaging/io.github.cebor.oxicaster.svg`; the packages make the bitmaps from it. No blur in it, because not every desktop draws that. The About box shows it too, the one place in the window where the pink belongs to no microphone.

## Do's and Don'ts

- Do show a level of the mixer as a fader, and a value of an effect or a pad in the picture of what it does.
- Do keep a value readable where its control is locked.
- Do say in words what a color says.
- Don't use the color of a source for a button, a heading or a frame that has nothing to do with it.
- Don't show a level the device or the sound did not give; say what is missing instead.
- Don't add glow to anything but the chosen source button and active pads.
