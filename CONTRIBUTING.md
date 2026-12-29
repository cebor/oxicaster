# Contributing to oxicaster

The rules for access to the device are in [AGENTS.md](AGENTS.md#device-safety).
They apply to people and AI agents alike.

Contributions are dual licensed as stated in the
[License](README.md#license) section of the README. Never copy code from
GPL-licensed projects such as AccessCaster; reading them for facts is fine.

## Setup

- Linux, Rust 1.100 or newer (`rust-version` in `Cargo.toml`).
- The development packages of GPUI's Linux platform, e.g. on Debian/Ubuntu
  `libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libx11-xcb-dev
  libxcb1-dev`.
- The development package of PipeWire and clang, for its bindings:
  `libpipewire-0.3-dev clang`.

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features remote -- -D warnings
cargo test --features remote
```

Rules that need no window are tested in the crate, next to the module and
through its public functions; `src/samples.rs` has the state trees for them.
Everything else runs the real program against a simulated Streamer X
(`tests/support`) on the other side of the report channel and checks only what is
visible from outside. The tests of the app are headless and need a GPU or Mesa's
lavapipe. Those with sound start a PipeWire of their own with made-up sound cards
(`tests/support/pipewire.rs`) and need PipeWire, its tools, WirePlumber
0.5, `dbus-daemon` and a C compiler for the made-up sound card
(`tests/support/card.c`).

## Commits

One logical change per commit; each commit passes the checks. The history of
`main` is linear.

- **Subject:** imperative, capitalized, no trailing period, at most 72
  characters. No prefix such as `feat:` or `fix(ui):`; the kind of change goes
  into the trailer.
- **Body:** why, not what.

## Changelog trailer

The changelog comes from commit trailers; there is no hand-edited
`CHANGELOG.md`. A commit that users of the app would notice carries exactly one
`Changelog` trailer in the last paragraph of its message. Its subject becomes
the changelog entry, so write it for a reader of release notes:

```
Show the mix levels of all channels

Changelog: added
```

| Value | Use for |
|---|---|
| `added` | new features |
| `changed` | changes in existing behavior |
| `deprecated` | features that will be removed |
| `removed` | features removed |
| `fixed` | bug fixes |
| `security` | vulnerability fixes and hardening |
| `performance` | noticeable speed or resource improvements |

Refactors, tests, docs, tooling and routine dependency updates carry none.

```sh
# Add it
git commit -m "Show the mix levels of all channels" --trailer "Changelog: added"

# Forgotten on the last commit, not pushed yet
git commit --amend --no-edit --trailer "Changelog: added"

# List the entries of a range, grouped by value
git log --reverse --format='%(trailers:key=Changelog,valueonly,separator=%x2C)%x09%h %s' <from>..HEAD \
  | grep -v $'^\t' | sort -s -k1,1
```

## Releases

CI builds and tries the packages on every push to `main`. A pushed tag `vX.Y.Z`
lets it sign them and publish the release at once.

1. Set the version in `Cargo.toml` (and `Cargo.lock`), and add the release to
   `packaging/io.github.cebor.oxicaster.metainfo.xml`. Push, and wait for CI.
2. Tag with a message: a title, an empty line, then the introduction of the
   release notes in Markdown. The changelog entries since the last tag follow it
   on their own (`packaging/release-notes.sh`).

   ```sh
   git tag -a --cleanup=whitespace vX.Y.Z
   git push origin vX.Y.Z
   ```

The files are signed with the key in `packaging/release-key.asc`. Its secret half
is the secret `RELEASE_GPG_KEY` of the environment `release`, which only version
tags can use.

To build the packages without CI, as root in a `debian:12` container with Rust:

```sh
packaging/build-deps.sh
APPIMAGE_RUNTIME=/opt/appimage-runtime packaging/build.sh
packaging/smoke.sh
```

`packaging/flatpak.sh` then makes the Flatpak, outside the container.
`packaging/smoke-flatpak.sh` tries it, but installs it and uses the PipeWire of the
user, so leave that one to CI.
