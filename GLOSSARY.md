# oxicaster

The words for the RØDE Streamer X, its settings and how oxicaster reads them.

## Language

**Gain**:
The preamplification of a microphone input, in dB.
_Avoid_: fader, volume

**P48**:
The 48 V phantom power on the input of the Microphone, which condenser microphones need.
_Avoid_: 48V, phantom (alone)

**Instrument**:
The mode of the Microphone input for a guitar or bass, with a **Gain** of its own.
_Avoid_: line-in, hi-Z

**Processing**:
All effects of a microphone together, on or off.
_Avoid_: bypass (the property on the device, which is the opposite)

**Advanced**:
The mode of a microphone in which each effect is set by itself. While it is off, **Depth**, **Sparkle** and **Punch** set the effects.
_Avoid_: expert mode; "simple mode" (say: Advanced off)

**Depth**:
How full the lows of a voice are.
_Avoid_: bass

**Sparkle**:
How bright the highs of a voice are.
_Avoid_: treble

**Punch**:
How tight and even the loudness of a voice is.
_Avoid_: compression

**Exciter**:
The effect that adds harmonics to a voice: **Big Bottom** and **Aural Exciter** together, behind one switch.
_Avoid_: Aphex; "Exciter & Big Bottom"

**Big Bottom**:
The part of the **Exciter** that adds harmonics to the lows.
_Avoid_: bass boost

**Aural Exciter**:
The part of the **Exciter** that adds harmonics to the highs.
_Avoid_: exciter (alone; that is both parts)

**Pad**:
One of the places for a function that a press starts. The Streamer X has four buttons for them, which show one **Bank** at a time.
_Avoid_: button, SMART pad (except when quoting RØDE)

**Bank**:
Four **Pads** that the buttons show together. The arrows on the device switch between banks.
_Avoid_: page

**Sound pad**:
A **Pad** that plays a sound stored on the device.
_Avoid_: sample pad

**Effect pad**:
A **Pad** that turns one or more **Voice effects** on.
_Avoid_: FX pad

**Mixer pad**:
A **Pad** that acts on the whole mix: censor, fade in/out or ducking.
_Avoid_: action pad

**MIDI pad**:
A **Pad** that sends a MIDI message to the computer.
_Avoid_: trigger pad

**Pad storage**:
The part of the device that holds the files of the **Sound pads**.
_Avoid_: drive, SD card, memory

**Transfer mode**:
The state in which the device leaves its **Pad storage** to the computer.
_Avoid_: upload mode, storage mode

**Multitrack mode**:
The state in which the device sends each of its inputs to the computer separately.
_Avoid_: multi-channel recording (that is what UNIFY does in software), UNIFY mode

**Load**:
To put a sound file from the computer on a **Sound pad**.
_Avoid_: upload, import

**Voice effect**:
What an **Effect pad** does to a voice: reverb, echo, megaphone, robot, pitch shift or voice disguise. Not part of **Processing**.
_Avoid_: effect (alone; that is part of Processing), FX

**Fader**:
A control in the window of oxicaster. The Streamer X itself has none.
_Avoid_: slider (except as the accessibility role), knob

**Live display**:
A picture of the sound in the **Stream mix** at this moment, such as its level or its spectrum.
_Avoid_: meter (that is a node of the **State tree**), visualizer

**Mix level**:
The loudness of one source in the **Stream mix** or the **Headphone mix**.
_Avoid_: fader (the Streamer X has none), volume

**Stream mix**:
What the computer receives from all sources together.
_Avoid_: main mix, output

**Headphone mix**:
What the headphones play from all sources together.
_Avoid_: monitor mix, cue

**Virtual source**:
A sound device on the computer that programs play into, such as Game or Chat, with a level of its own before it reaches the Streamer X. **System** is the one that gets every program without a place of its own.
_Avoid_: virtual device, app channel, submix

**Monitor**:
The **Stream mix** played on another sound card of the computer as well.
_Avoid_: monitor mix; monitor for the **Headphone mix**

**Linked**:
Said of a source whose two **Mix levels** move together.
_Avoid_: coupled, synced

**Preset**:
One of four fixed sets of **Mix levels** for the sources that are no microphones: Streaming, Presentation, Video Call, Gaming.
_Avoid_: profile, scene, mode

**Custom**:
The user's own **Mix levels** for the same sources, kept while a **Preset** is chosen.
_Avoid_: custom preset, custom mode, set

**Update**:
A newer version of oxicaster that takes the place of the running one. Never the firmware of the Streamer X.
_Avoid_: upgrade; update (alone) for the firmware (say: firmware update)

**State tree**:
Everything the device reports about itself: nested nodes with named, typed properties.
_Avoid_: config, object tree

**Mirror**:
The copy of the **State tree** that oxicaster keeps, with its own changes already in it. While it may differ from the device, nothing can be changed.
_Avoid_: cache, model

**Session**:
The time from the **Handshake** until the device is closed, in which the device sends its **State tree** and then every change to it.
_Avoid_: connection

**Handshake**:
The two fixed messages that open a **Session**. They change no setting.
_Avoid_: ping, probe

**Dump**:
One complete **State tree** as the device sent it at the start of a **Session**.
_Avoid_: snapshot, backup

**Freeze**:
The state in which the device stops answering its controls because nothing reads its reports; it lasts until the device restarts.
_Avoid_: crash, brick
