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

**Linked**:
Said of a source whose two **Mix levels** move together.
_Avoid_: coupled, synced

**State tree**:
Everything the device reports about itself: nested nodes with named, typed properties.
_Avoid_: config, object tree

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
