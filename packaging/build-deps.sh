#!/usr/bin/env bash
# Installs what packaging/build.sh needs besides Rust, on Debian and as root.
# The tools that Debian does not have are pinned by version and checksum.
set -euo pipefail

apt-get update
apt-get install -y --no-install-recommends \
    build-essential ca-certificates curl git jq pkg-config \
    libxkbcommon-x11-dev libwayland-dev libfontconfig-dev libx11-xcb-dev libxcb1-dev \
    libpipewire-0.3-dev clang \
    appstream desktop-file-utils file librsvg2-bin patchelf

fetch() { # url sha256 file
    curl -fsSL --retry 3 "$1" -o "$3"
    echo "$2  $3" | sha256sum -c -
}
github=https://github.com
# Its licenses are in packaging/appimage-runtime.txt: bring them along with a new version.
fetch $github/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d /opt/appimage-runtime
fetch $github/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0 /opt/appimagetool.AppImage
fetch $github/EmbarkStudios/cargo-about/releases/download/0.9.3/cargo-about-0.9.3-x86_64-unknown-linux-musl.tar.gz \
    3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4 /tmp/cargo-about.tar.gz

# Unpacked, because containers have no FUSE.
chmod +x /opt/appimagetool.AppImage
(cd /opt && ./appimagetool.AppImage --appimage-extract > /dev/null && mv squashfs-root appimagetool)
chmod -R a+rX /opt/appimagetool
ln -sf /opt/appimagetool/AppRun /usr/local/bin/appimagetool
tar -xzf /tmp/cargo-about.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/cargo-about'
