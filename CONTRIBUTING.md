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

## Checks

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features remote -- -D warnings
cargo test --features remote
```

Tests run the real program against a simulated Streamer X (`tests/support`) on
the other side of the report channel and check only what is visible from
outside. The tests of the app are headless and need a GPU or Mesa's lavapipe.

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
