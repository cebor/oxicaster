---
version: 1
slug: "src-app-view-rs"
primary_target: "src/app/view.rs"
related_targets: ["src/app/mixer.rs","src/app/effects.rs"]
---

Scope: the whole app window. Mode: Operate. Audience: Felix at his desk, in a dim room, talking while he looks at it. Job: change how a microphone sounds and how loud each source is.

Constraints: code-led, GPUI, desktop; sizes 960x600 to 1920x1080; dark only, pinned by the user.

## Direction contract

**THESIS:** A console whose light means sound. Everything is matte black until a source is there; refuses the grey settings form of RØDE's app and a page of sliders.

**OWN-WORLD:** Neutral black, one color per source taken from the device's own `inputColour`, white for everything that is not sound. Vertical faders everywhere, one vocabulary from the big mix faders to the smallest effect value. Barlow, tabular figures.

**STORY:** Press the pad of a microphone; the faders travel to its values like motor faders; the effects take its color. Pick an effect, see what it does to the live sound, move its faders.

**FIRST VIEWPORT:** Top left three pads (Microphone, Headset, Wireless), the chosen one lit; below them its three large faders. Right of it the strips of Pads, USB 1, HDMI, USB 2 and the meter of the stream mix. Below, across the width, the seven effects as tiles with their curves, then the chosen one large with its faders.

**FORM:** seed: none (pinned). "eher im dunklen style und leuchtenden farben wie die pads vom streamer x"; "haupt element sind dann die fader"; "zw. den 3 mics umschalten ... die fader tauschen sich dann"; "live anzeigen für die effects"; "schlicht, mit coolen farben". Signature: motor faders.

**FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"
