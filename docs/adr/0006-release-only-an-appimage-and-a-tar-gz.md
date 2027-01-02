# Release only an AppImage and a tar.gz

oxicaster offers a newer version inside the app, and installs it with one press. Each kind of package needs its own way to do that, and its own code in the app and its own tests. So there is one kind that can replace itself: the AppImage, a single file that belongs to the user. Putting a new one in its place needs no root, no package manager and no server besides the releases on GitHub. Beside it there is the tar.gz, for who wants to look after the files alone; the app only opens the page of the release for it. The deb and the Flatpak are gone.

## Considered Options

- **Keep the deb, and update it with `pkexec apt-get install`**: root for each update, and apt may ask questions or wait for another one that runs.
- **A Flatpak repository on GitHub Pages**: a second place to publish, sign and look after. The sandbox was weak anyway: Flatpak has no narrower permission for the control interface than `--device=all`.
- **Flathub**: updates for free, but each release would wait for somebody else, and the same wide permission would have to be argued for.

## Consequences

The AppImage brings no udev rule, no menu entry and no dependencies, as the deb did. The app can set up the udev rule itself, for which the system asks for the password.

Who has the deb or the Flatpak installed is not told by it that there will be no newer one. The README says how to change over.
