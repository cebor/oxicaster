# Product

<!-- impeccable:product-schema 1 -->

## Platform

desktop

## Stack

GPUI (Rust)

## Users

Felix, in daily use at his desk with a RØDE Streamer X on Linux: he talks, plays or streams in another window and opens oxicaster to change how he sounds. Later also other Linux users with a Streamer X.

## Product Purpose

oxicaster sets what the Streamer X has no controls for: gain, mix levels and effects. It is also to take over what UNIFY does on the computer: levels for single programs and a mix on another sound card. RØDE's own apps do that only on Windows and macOS. It succeeds when a setting is found, heard and changed in a few seconds, and the device never comes to harm.

## Positioning

The native Linux app for the Streamer X whose every setting was confirmed on a real device. It writes nothing the device has not shown in its own state tree.

## Operating Context

The window stands next to a game, a call or a streaming program, often in a dim room, and is watched while speaking. Changes take effect at once, on a voice others may be hearing. The device has no physical faders.

## Capabilities and Constraints

- Three microphone inputs (Microphone, Headset, Wireless) with gain, two mix levels and seven effects each; four more sources (Pads, USB 1, HDMI, USB 2) with two mix levels each.
- With Advanced off, Depth, Sparkle and Punch set the effects; with Advanced on, the single values do.
- The device reports no levels over its control interface. Live displays come from the stream mix the computer receives as USB audio. They show all sources together, after the effects; what an effect takes away can only be estimated.
- Mute can be shown, not changed.
- Planned: virtual sources (Game, Chat, Music, System) that programs are assigned to, each with a level before it reaches the Streamer X as USB 1, and the monitor, which plays the stream mix on another sound card. Both are off until the user turns them on, and then run without the window.
- Planned after that, only if a recording of UNIFY and a test on the device look good: the multitrack mode, with single inputs and mixes of our own.
- The words are in `GLOSSARY.md`. Out of scope: firmware updates.

## Brand Commitments

- Name: oxicaster. Unofficial, not affiliated with RØDE.
- Binding wishes of Felix: dark; glowing colors like the pads of the Streamer X; plain; faders are the main element of the mixer; single effects are set in pictures of what they do; it must be better and cooler than RØDE's app.
- The colors of the sources are those the device itself has for them (`inputColour`).

## Evidence on Hand

- `SPEC.md`: what was confirmed on the device, and how.
- `tests/fixtures/streamer-x.reports`: a redacted dump of a real device.

## Product Principles

- Show the truth: a value is what the device reported, and an estimate says that it is one.
- The hand comes first: a held fader stays with the hand.
- Ask before anything that loses the user's own values, and before the Monitor is turned on for the first time, because it can feed back. Nothing else asks.
- Every control is reachable by keyboard and named for assistive technology.
