# oxicaster

The words for the RØDE Streamer X, its settings and how oxicaster reads them.

## Language

**Gain**:
The preamplification of a microphone input, in dB.
_Avoid_: fader, volume

**Mix level**:
The loudness of one source in the stream mix.
_Avoid_: fader (the Streamer X has none), volume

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
