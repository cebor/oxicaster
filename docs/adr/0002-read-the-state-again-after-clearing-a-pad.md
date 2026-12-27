# Read the state again after clearing a pad

Clearing a pad removes its node, and the nodes behind it move up by one. The device does not confirm a change, so if it kept the pad, oxicaster would write later changes to the wrong pad. After clearing, oxicaster therefore sends the handshake again, which makes the device send its whole state tree, and changes nothing until that tree is there. If the pad is still in it, the app says so.

## Considered Options

- **Trust the removal**: simple, and what the RØDECaster App seems to do, but a refused removal would go unnoticed and later changes would reach other pads.
- **Open a new session**: the same message to the device, but it needs a second reader next to the first, and saves another backup, which pushes out older ones.

## Consequences

All controls are locked for a moment after a pad was cleared. If no state tree comes within 5 seconds, they stay locked until the user connects again.
