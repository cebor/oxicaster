# oxicaster

A native Linux app for the settings of the RØDE Streamer X, written in Rust
with [GPUI](https://www.gpui.rs).

**Unofficial. Not affiliated with, endorsed by or supported by RØDE.**

Early stage: oxicaster changes the gain and the effects of the microphone, the
headset and the wireless microphone, and the mix levels of all sources. It is
tested on one Streamer X with firmware 1.2.1.

```sh
cargo run              # the app
cargo run -- dump      # print the state tree as JSON
```

oxicaster needs access to the control interface. Put this line into
`/etc/udev/rules.d/70-oxicaster.rules`:

```
KERNEL=="hidraw*", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="19f7", ATTRS{idProduct}=="0038", TAG+="uaccess"
```

Then run `sudo udevadm control --reload`, unplug the device and plug it in
again.

After `dump` or the app has ended, the Streamer X may stop reacting to its
controls, because it waits until its reports are read. If it does, unplug it
and plug it in again. A dump contains the serial number of the device.

The live displays need PipeWire with `pw-cat` and `pw-dump`. For them oxicaster
listens to the stream mix, which contains your microphone, as long as it is
connected. It keeps none of it, and **Live** turns it off. What an effect takes
away is an estimate, because the device does not report it; it is only right
while the microphone is alone in the stream mix.

Changes take effect at once. Each time the app connects, it saves a dump to
`~/.local/state/oxicaster/`, readable only by you, and keeps the last ten.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the setup and the checks.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
