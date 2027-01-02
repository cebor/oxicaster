# oxicaster

Native Linux app (Rust, GPUI) for the settings of the RØDE Streamer X: gain,
mix levels, effects, maybe pads. RØDE ships its RØDECaster App only for Windows and macOS.
Out of scope: firmware updates. The multitrack mode is planned (`SPEC.md`, 1), but
nothing switches the device to it before Felix approves that test.

`SPEC.md` holds the requirements, the protocol, the evidence, the open questions
and the sources with their pinned commits. Read it before any work on the
device or the protocol. `CONTRIBUTING.md` is the process: checks, commits,
changelog trailers.

The user writes German. Code, comments, commits and repo docs are English.

## Device safety

The Streamer X is Felix's working device and must not be damaged or bricked.
These rules outrank every task:

- **No output report reaches the real device without Felix's approval** for
  that kind of access. Approved so far: the handshake, and in the app the
  groups of settings in `APPROVED` (`device.rs`), all tested on the device; add
  a setting or a group only when Felix asks to test it.
  Even then Felix makes the changes, in the app: an agent never changes a
  setting of the real device unless he allows that very test.
- **`padMixerMode` 3 is never offered**: it reset a Streamer X. Pads are made, and
  get another type, through `Slot::make` and `Slot::load` only (`settings/pads.rs`),
  with the constants from the USB recording. `padType` of an existing pad is never
  written. After clearing or making a pad, nothing is written until the state was
  read again (`docs/adr/0002-read-the-state-again-after-clearing-or-making-a-pad.md`).
- **Transfer mode only for the sounds of pads**, approved by Felix on 2026-12-28:
  `transferModeType` 2 and 0 and `remountPadStorage` true, through the fixed writes in
  `settings.rs`; no function takes a number. `mirror/transfer.rs` turns it off after
  every task, also after an error, and only once the drive is unmounted. Files are
  touched only in `pads/` of that drive. An old sound is deleted only after it was
  saved on the computer and the state shows that no pad plays it
  (`docs/adr/0003-load-the-new-sound-before-the-old-one-goes.md`).
- **Never touch firmware.** Report 1 sends `N` (0x4E) and nothing else: `U`
  (0x55) starts a firmware flash, `M` (0x4D) update mode. The code has a fixed
  command for it, no function that takes a byte.
- **Property writes go through an allowlist** (`changeable` in `settings.rs`),
  and only to properties the node already has in the current state tree, in
  the same type; the one exception is a node that `Slot::make` or `Slot::load` has
  just added.
  No command writes a setting. Blind writes left permanent
  bogus properties on a Pro II.
- **Find nodes at run time** by name plus `inputId`/`channelInputSource`,
  never by a fixed index. The mix levels have no such id: `settings.rs` finds
  them by their position among the nodes of the same name, after checking the
  layout of the tree, and writes them only on the known release
  (`docs/adr/0001-write-mix-levels-by-position.md`).
- **Read at once and without pause** while the device is open. It may freeze
  when reports stay unread, even after the handle is closed. That is why
  `oxicaster hold` outlives the app: never end it while the device is plugged in.
- **Evidence before writes.** Most protocol knowledge comes from the Pro II
  and Duo. A property counts as known for the Streamer X only when a dump of
  this device shows its path, type, range and conversion. State the source of
  every protocol claim (project and commit, or own dump); mark the rest as
  unconfirmed.
- **Never commit raw dumps.** They contain the serial number and maybe network
  data. They go to `/dumps/` (gitignored); fixtures are redacted first.

Tests and the headless app never open the device: they use `--simulate`, and
headless, connecting without it is refused. The tests also set
`OXICASTER_NO_USB=1`, which keeps the real device closed whatever happens; set
it for your own experiments too. An agent runs only `oxicaster dump` on the real
device, and never while the app is open.

## Module map

| File | Contents |
|---|---|
| `src/device.rs` | finds and opens the control interface, sends the handshake and changes, receives reports; the only code that writes to the device |
|`src/access.rs`|the udev rule, set up from the app after the system has asked for the password; never run it on Felix's computer|
|`src/session.rs`| reading thread, messages from reports, the dump at the start |
| `src/state.rs` | state tree, decoder, changes |
| `src/mirror.rs` | the state tree with the app's own changes in it, and what may be changed now; without GPUI |
| `src/mirror/link.rs` | the threads that read a session and send the changes |
|`src/mirror/transfer.rs`|loading, exporting and taking away sounds: the sequence and its ways out|
| `src/samples.rs` | state trees for the tests in the crate |
| `src/settings.rs` | settings of the channels, their source and confirmation; the allowlist and the encoder for changes |
|`src/settings/pads.rs`|settings of the pads, which pads can be changed, clearing and making them, and giving them sounds|
|`src/sounds.rs`|sound files on the computer: which can be loaded, and where old ones are kept|
|`src/storage.rs`|the drive with the sounds in transfer mode: mounting it through UDisks2, and its files|
|`src/mix.rs`|the Virtual sources and the Monitor: what the app and their service say to each other, and starting it|
|`src/mix/guard.rs`|the process that starts the service again after a crash, and gives up (`docs/adr/0005-guard-the-service-with-a-process-of-its-own.md`)|
|`src/mix/service.rs`|the service, a process of its own that works only with PipeWire (`docs/adr/0004-mix-in-a-service-that-never-opens-the-device.md`)|
|`src/mix/graph.rs`|its connection to PipeWire: the virtual devices, the wires to the Streamer X (or the sound card that stands in for it) and from there to the sound card of the Monitor, the default output, the streams of the programs|
|`src/mix/levels.rs`|how loud the Virtual sources and the Monitor are, measured from a copy of their sound while somebody watches|
|`src/mix/programs.rs`|which program a stream belongs to, and keeping programs in their places|
|`src/mix/login.rs`|the start of the service at each login, by an entry for the desktop|
|`src/mix/saved.rs`|what the Virtual sources and the Monitor remember; only the service writes it|
|`src/updates.rs`|newer versions of oxicaster: finding, checking and installing them; the only code that uses the network|
|`src/program.rs`|what was started: this program, or the AppImage it is in|
|`src/presets.rs`|the presets of the mix levels, and Custom, which is kept on the computer while one is chosen|
|`src/backup.rs`|the dump saved before anything can be changed, and where oxicaster keeps its files|
| `src/cli.rs` | arguments, `dump` |
| `src/sound.rs` | the stream mix from PipeWire, its levels and spectrum |
| `src/curves.rs` | what the effects do to a sound, computed |
| `src/app/` | the app: `mod.rs` state of the view, `controls.rs` hands on controls, `view.rs` the window, `mixer.rs` and `effects.rs` the mixer page, `pads.rs` the page of the pads, `pads/functions.rs` what a pad does as pictures, points and numbers, `frame.rs` shadow, edges and title bar of the window, `graph.rs` pictures of effects, `values.rs` values as points and numbers, `motion.rs` motor faders, `sources.rs` the Virtual sources, `sources/programs.rs` the programs in them, `sources/editor.rs` renaming, adding and removing them, `sources/monitor.rs` the Monitor, `inspector.rs` the device page, `about.rs` the About box with the licenses, `updates.rs` the button for a newer version and the restart, `parts.rs` shared parts, `theme.rs` colors |
| `packaging/` | icon, desktop files, udev rule and the scripts that build the packages, run by `.github/workflows/` |
| `docs/images/take.sh` | takes the pictures of the README again, headless; run it when the mixer page looks different |
|`tests/support/`|simulated Streamer X and message encoder, a private PipeWire with made-up sound cards, a D-Bus with a media player, and a server with a made-up release|

`tests/fixtures/streamer-x.reports` is a redacted dump of Felix's Streamer X
(all texts replaced), `small.reports` a small tree built by hand. `--simulate`
takes both. `--storage DIR` stands in for the drive with the sounds; without it, a
simulated device has none. `--updates URL` stands in for the releases on GitHub, with
the key `release-key.asc` there; `tests/fixtures/updates` has a made-up release whose
secret key is gone. Set `XDG_STATE_HOME` to a scratch directory: each
connect saves a backup there.

`settings.rs` shows a property only when a dump of Felix's Streamer X shows it
and it changed with the matching control, on the device or in the RØDECaster
App.

The live displays listen to the user's microphone. Tests and experiments give
them a file with `--sound` instead (stereo, 48 kHz, f32, no header); with
`--simulate` and without `--sound` there is no sound. `--pipewire SOCKET` names
another PipeWire than the user's, such as that of `tests/support/pipewire.rs`, which
has made-up sound cards; an agent never uses that of the user. The service of the
Virtual sources and the Monitor belongs to one PipeWire and outlives the app: it ends
when both switches are off, or some seconds after that PipeWire has ended. Ask Felix before listening to the real
microphone, and never save its sound.

## Stack

- `gpui` and `gpui_platform` from crates.io, one minor version with
  `gpui_remote`; `cargo tree -i gpui` shows one copy.
- `gpui_remote` (cebor/gpui_remote, Felix's own) runs the app headless for
  agents, behind the feature `remote`; release builds never enable it. Its
  checkout is `../gpui_remote` and may be changed when oxicaster needs it: its
  own `AGENTS.md` applies there, and the change is committed there. Build
  against the checkout with
  `cargo --config 'patch.crates-io.gpui_remote.path="../gpui_remote"' build --features remote`
  and do not commit the `Cargo.lock` this leaves; a commit here depends on a
  published version.

## UI

`PRODUCT.md` says what the app is for, `DESIGN.md` how it looks and why; both
bind every change of the UI.

Design work: skill `impeccable`, with `gpui-design` for everything specific to
GPUI. Both are vendored in `.omp/skills/`; update them with their installers,
never by hand:

```sh
npx impeccable update --project --providers=omp
(cd ../gpui_remote && cargo run --bin gpui-remote -- install --agent omp --yes ../oxicaster)
```

Check the UI headless, never on the user's desktop:

```sh
cargo build --features remote
setsid target/debug/oxicaster --headless --control /tmp/oxicaster-agent-1.sock \
    --simulate tests/fixtures/small.reports 2>/tmp/oxicaster-agent-1.log &
target/debug/oxicaster ctl /tmp/oxicaster-agent-1.sock - <<'EOF'
tap #connect
wait-for Connected
tree
screenshot /tmp/oxicaster.png
quit
EOF
```

Every visible string is `text!(..)` or `said(..)`, clickables have an id and a
role; otherwise the accessibility tree does not show them. The headless window has
its frame too: add 24 px to the size the content shall have. Controls in the title
bar need `occlude()`, or pressing them also moves the window.

## Agent skills

### Issue tracker

Issues live in GitHub Issues of `cebor/oxicaster` (`gh` CLI). See `docs/agents/issue-tracker.md`.

### Triage labels

The five default labels: needs-triage, needs-info, ready-for-agent, ready-for-human, wontfix. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
