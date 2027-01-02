#!/usr/bin/env bash
# Builds oxicaster and packs it as tar.gz and AppImage into target/packages/.
#
# Run it on the oldest distribution to support, because the program needs at
# least the glibc it was built with; CI takes Debian 12. Needs what
# packaging/build-deps.sh installs.
set -euo pipefail
cd "$(dirname "$0")/.."

id=io.github.cebor.oxicaster
version=$(cargo metadata --no-deps --locked --format-version 1 | jq -r '.packages[0].version')
out=$PWD/target/packages
tree=$out/tree
# Everything in the packages is as old as the commit.
SOURCE_DATE_EPOCH=$(git -c safe.directory="$PWD" log -1 --format=%ct)
export SOURCE_DATE_EPOCH

cargo build --release --locked

rm -rf "$out"
doc=$tree/share/doc/oxicaster
install -Dm755 target/release/oxicaster "$tree/bin/oxicaster"
install -Dm644 "packaging/$id.desktop" -t "$tree/share/applications"
install -Dm644 "packaging/$id.metainfo.xml" -t "$tree/share/metainfo"
install -Dm644 "packaging/$id.svg" -t "$tree/share/icons/hicolor/scalable/apps"
for size in 16 24 32 48 64 128 256 512; do
    icons=$tree/share/icons/hicolor/${size}x$size/apps
    mkdir -p "$icons"
    rsvg-convert -w $size -h $size "packaging/$id.svg" -o "$icons/$id.png"
done
install -Dm644 packaging/70-oxicaster.rules -t "$tree/lib/udev/rules.d"
install -Dm644 LICENSE-MIT LICENSE-APACHE packaging/copyright -t "$doc"

# Everything that is in the program, as one text, which the app shows too. Its lines
# have to fit into the About box.
licenses=$doc/LICENSES.txt
readable() { tr -d '\f\r' | expand | fold -s -w 90; }
section() { # title; the text comes from stdin
    printf '\n%s\n%s\n%s\n\n' "${bar:=$(printf '=%.0s' {1..80})}" "$1" "$bar"
    readable
}
{
    echo "What oxicaster contains, and the licenses of it."
    section "The typeface Barlow" < assets/fonts/OFL.txt
    section "Icons from Lucide" < assets/icons/LICENSE
    section "The standard library of Rust" <<'EOF'
Copyright The Rust Project Developers (https://thanks.rust-lang.org), licensed under
the Apache License, Version 2.0, or the MIT license, at your option. The file
LICENSES-rust.html beside this one has the notices of everything in it.
EOF
} > "$licenses"
is_complete=true
cargo about generate --locked --fail packaging/licenses.hbs 2> "$out/about.log" |
    readable >> "$licenses" || is_complete=false
cat "$out/about.log" >&2
# It only warns, and takes a text without a name instead.
if grep -q "failed to validate" "$out/about.log"; then
    echo "about.toml does not fit the crates any more" >&2
    is_complete=false
fi
rm "$out/about.log"
$is_complete || exit 1
install -Dm644 "$(rustc --print sysroot)/share/doc/rust/COPYRIGHT-library.html" \
    "$doc/LICENSES-rust.html"
chmod 644 "$licenses"

desktop-file-validate "$tree/share/applications/$id.desktop"
appstreamcli validate --no-net "$tree/share/metainfo/$id.metainfo.xml"

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# tar.gz
name=oxicaster-$version-x86_64
cp -R "$tree" "$work/$name"
tar -C "$work" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$SOURCE_DATE_EPOCH" \
    -c "$name" | gzip -n9 > "$out/$name.tar.gz"

# AppImage. It brings the libraries that not every desktop has; the others
# (glibc, libxcb, graphics) have to fit the system and come from there.
app=$work/AppDir
mkdir -p "$app/usr/lib"
cp -R "$tree/bin" "$tree/share" "$app/usr/"
for lib in libxkbcommon.so.0 libxkbcommon-x11.so.0 libxcb-xkb.so.1; do
    cp -L "/usr/lib/x86_64-linux-gnu/$lib" "$app/usr/lib/"
    patchelf --set-rpath '$ORIGIN' "$app/usr/lib/$lib"
    package=$(dpkg-query -S "/usr/lib/x86_64-linux-gnu/$lib" | cut -d: -f1)
    section "$package" < "/usr/share/doc/$package/copyright" \
        >> "$app/usr/share/doc/oxicaster/LICENSES.txt"
done
section "The runtime of the AppImage" < packaging/appimage-runtime.txt \
    >> "$app/usr/share/doc/oxicaster/LICENSES.txt"
patchelf --set-rpath '$ORIGIN/../lib' "$app/usr/bin/oxicaster"
ln -s usr/bin/oxicaster "$app/AppRun"
ln -s "usr/share/applications/$id.desktop" "$app/$id.desktop"
ln -s "usr/share/icons/hicolor/256x256/apps/$id.png" "$app/$id.png"
ln -s "$id.png" "$app/.DirIcon"
ARCH=x86_64 appimagetool --no-appstream --runtime-file "$APPIMAGE_RUNTIME" \
    "$app" "$out/oxicaster-$version-x86_64.AppImage"
