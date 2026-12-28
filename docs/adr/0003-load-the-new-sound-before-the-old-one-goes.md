# Load the new sound before the old one goes

The sound of a pad is a file on the pad storage, which the computer sees only in transfer mode. When a sound is replaced, oxicaster puts the new file beside the old one, lets the pad play it, reads the state again to see that it does, and only then deletes the old file. On an empty place the file comes first and the pad after it. Whatever fails on the way, the pad still has a sound that plays, or the place is as empty as before.

Before a sound is deleted, it is saved on the computer, in a folder that oxicaster never clears. A file that any pad plays is never deleted, and after trouble with the session none is.

Transfer mode is on only for the time of one such task. It ends with the task, also after an error, and only once the drive is unmounted.

## Considered Options

- **The order of the RØDECaster App**: it empties the path of the pad, deletes the old file, writes the new one under the same name and sets the path again. If that is interrupted, the pad has no sound and the old one is lost.
- **Transfer mode while the page of the pads is open**, as in the RØDECaster App: fewer switches, but the drive would stay mounted for hours, and a crash or an unplugged cable could damage its file system.

## Consequences

The new file gets another name than the old one (`sound-2.wav`), and for a moment the pad storage needs room for both. If the drive cannot be unmounted, transfer mode stays on and the pads stay locked until the user ends it. After trouble with the session, a file that no pad plays may be left on the pad storage.
