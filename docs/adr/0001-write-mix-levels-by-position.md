# Write mix levels by position

The nodes that hold the mix levels carry nothing that names their source, so they can only be told apart by their position among the nodes of the same name. Everywhere else oxicaster refuses to rely on positions, because a write to the wrong node changes the wrong setting. For the mix levels and their link we make an exception, but only when the state tree is laid out exactly like the one the positions were confirmed on, and the device reports the release that was confirmed (`bcdDevice` 0x0121). Otherwise the mix levels stay read-only.

## Considered Options

- **Never write by position**: safest, but then oxicaster cannot change a mix level at all.
- **Check only the layout**: a new firmware could keep the layout and give the positions another meaning.

## Consequences

After a firmware update the mix levels are read-only until their positions are confirmed again.
