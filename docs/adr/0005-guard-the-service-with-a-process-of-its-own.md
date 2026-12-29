# Guard the service with a process of its own

The service that mixes can crash, and PipeWire can go away under it. Somebody has to start it again, also while no window is open. `oxicaster mix` is that somebody: a guard that only starts `oxicaster mix-work`, waits for its end and starts it again, after a pause that grows. It never talks to PipeWire, so what makes the service crash cannot reach it. After five failures with less than a minute of work in between, it gives up, brings back the default output from before System and leaves the reason in a file for the apps.

ADR 0004 says that nothing has to be cleaned up when the service ends. That holds for the devices and the programs, but not for the default output: PipeWire keeps System as the choice of the user, although it no longer exists. So a third command, which runs only then, brings the earlier one back.

Both hold the same lock, because the service inherits it. If only the guard is killed, the sound goes on, no second service can start beside it, and just the next crash is final.

## Considered Options

- **A systemd user unit**: restarts for free, but a Flatpak cannot install one, and AppImage and tar.gz have no place for it.
- **The app starts it again**: nobody does while the window is closed, and that is the normal case.
- **The service in the guard itself, as a thread**: a crash in the C code of PipeWire ends the whole process.

## Consequences

An app loses its connection when the service crashes, and finds the next service by itself. Only when nobody holds the lock any more does it read the reason.

App and service of different versions agree on two messages that must never change: `Hello` with the version, which the service says first, and `End`, which makes the service save everything and go. A service skips every other message it does not understand. An app that was just opened replaces a service of another version. One that has been open for longer does not, or an old window and a new one would replace each other's services forever.
