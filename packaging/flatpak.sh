#!/usr/bin/env bash
# Packs target/packages/tree, which packaging/build.sh leaves, as a Flatpak
# bundle. Needs flatpak-builder, and the remote flathub of the user.
set -euo pipefail
cd "$(dirname "$0")/.."

id=io.github.cebor.oxicaster
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n1)
work=target/flatpak

flatpak-builder --user --install-deps-from=flathub --force-clean \
    --default-branch=stable --state-dir="$work/state" --repo="$work/repo" \
    "$work/build" "packaging/$id.yml"
flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$work/repo" "target/packages/oxicaster-$version-x86_64.flatpak" "$id" stable
