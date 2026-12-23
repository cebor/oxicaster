# oxicaster

A native Linux app for the settings of the RØDE Streamer X, written in Rust
with [GPUI](https://www.gpui.rs).

**Unofficial. Not affiliated with, endorsed by or supported by RØDE.**

Early stage: oxicaster shows the state tree of the device with live changes.
With `--write`, it changes the mix levels and links them. Gain and microphone
effects are built, but not yet tested on a real device and blocked there.

```sh
cargo run              # the app, read-only
cargo run -- --write   # the app, can change settings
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

See [CONTRIBUTING.md](CONTRIBUTING.md) for the setup and the checks.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this project by you, as defined in the Apache-2.0 license,
shall be dual licensed as above, without any additional terms or conditions.
