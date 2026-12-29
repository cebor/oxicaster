# Mix in a service that never opens the device

Virtual sources and the monitor must go on when the window is closed, and come back after a login. A process of its own does that. It only works with PipeWire: it never opens the control interface of the Streamer X, so a fault in it cannot write to the device or take reports away from the session. What belongs to the device, later also the switch to the multitrack mode, stays with the app.

The virtual sources exist only as long as the service does. When it ends, however it ends, PipeWire moves the programs to a normal sound card, and nothing has to be cleaned up.

## Considered Options

- **In the app**: no second process, but closing the window would move the sound of every program.
- **In `oxicaster hold`**: it already outlives the app, but it has the device open and must run until the device is unplugged. It stays so small that nothing in it can fail.
- **Configuration files for PipeWire**: no process of ours, but changes need a restart of PipeWire, which interrupts all sound, and the files stay behind when oxicaster is removed.

## Consequences

The app and the service need a way to talk to each other, and after an update an old service may still run beside a new app. Autostart differs between the packages: Flatpak needs the permission of the desktop. The app sets it up and not the service, because only an app that was just opened knows where oxicaster is after it was moved or updated.
