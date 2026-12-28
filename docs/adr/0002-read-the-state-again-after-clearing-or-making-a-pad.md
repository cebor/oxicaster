# Read the state again after clearing or making a pad

Clearing a pad removes its node, and the nodes behind it move up by one. The device does not confirm a change, so if it kept the pad, oxicaster would write later changes to the wrong pad. After clearing, oxicaster therefore sends the handshake again, which makes the device send its whole state tree, and changes nothing until that tree is there. If the pad is still in it, the app says so.

Making a pad adds a node and about 70 properties, in as many messages. oxicaster reads the state again after the last one in the same way, and compares the pad and its voice effects with what it sent. If the pad is missing or different, the app says so and repairs nothing.

A pad gets another type in two steps: it is cleared, the state is read, and only when the old pad is really gone is a new one made, after which the state is read once more. `padType` of an existing pad is never written: the device deletes such a pad (reported: CasterManager).

## Considered Options

- **Trust the removal**: simple, and what the RØDECaster App seems to do, but a refused removal would go unnoticed and later changes would reach other pads.
- **Open a new session**: the same message to the device, but it needs a second reader next to the first, and saves another backup, which pushes out older ones.
- **Clear and make in one go**, as the RØDECaster App does: faster, but a refused removal would leave two pads on one place.

## Consequences

All controls are locked for a moment after a pad was cleared or made. If no state tree comes within 5 seconds, or 10 for both steps of another type, they stay locked until the user connects again. If the second step fails, the old pad is gone and the place is empty.
