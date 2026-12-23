#!/bin/bash
# WPE WebKit for the WebView on Linux (kompoz-webview loads libWPEWebKit-2.0.so.1 and drives it through its WPE
# Platform API: its own WPEDisplay, drawing on the CPU into shared memory), for x86-64, AArch64 and ARMv7 (hard
# float). Built as KompozR uses it:
#   - the WPE Platform API only (ENABLE_WPE_LEGACY_API=OFF): no libwpe, no WPEBackend-fdo; the headless platform
#     kept (DRM and Wayland platforms off: KompozR brings its own display);
#   - media through this repository's GStreamer packages (gstreamer.sh: core, base, good, bad, libav, which it
#     depends on): <video> and <audio>, Web Audio, Media Source Extensions; GStreamer's GL on (WebKit's tested
#     configuration: without it, its GBM build doesn't compile); no camera or microphone (MEDIA_STREAM), WebRTC, encrypted media, WebCodecs or
#     media recorder; no bubblewrap sandbox (its helper programs aren't in a relocatable package), no speech, spell
#     checking, gamepads, WebXR, WebDriver, documentation or introspection;
#   - relocatable (wpewebkit-relocatable.py): the library finds its helper processes and injected bundle beside
#     itself.
# LGPL-2.1-or-later and BSD-2-Clause (WebKit), with the libraries it needs that a desktop may not have (libsoup 3,
# ICU, libxslt, libwebp, libavif, WOFF2, Little CMS, libepoxy, …) carried from Debian 12 with their copyright files.
#
# Built in debian:bookworm (glibc 2.36, GCC 12.2: WebKit's minimum): natively for the runner's architecture, or
# cross-compiled for ARMv7 on x86-64 against a sysroot: Debian 12 armhf with the libraries' development packages,
# installed in an emulated armhf container first (`wpewebkit.sh sysroot <target>`, which tars it as sysroot.tar).
# GStreamer from gstreamer.sh's run for the same target: its whole prefix as gst-dev.tar (headers, pkg-config files)
# and its packages in gst-stage/<target>/ (WPE's libraries reach theirs by RUNPATH; they aren't carried again).
#   wpewebkit.sh [sysroot] <target triple>
. "$(dirname "$0")/lib.sh"

SYSROOT_MODE=
if [ "$1" = sysroot ]; then
    SYSROOT_MODE=1
    shift
fi
TARGET=$1
VERSION=2.54.5
SHA=f9b8bad19d2873a5a433b2d69877319ad1d910cb10fce7d35e2ae8ac42f6f77c
JOBS=${JOBS:-$(nproc)}

case "$TARGET" in
    armv7-unknown-linux-gnueabihf) CROSS=arm-linux-gnueabihf; DEBARCH=armhf ;;
    *) CROSS= ; DEBARCH= ;;
esac

export DEBIAN_FRONTEND=noninteractive
DEPS=(libglib2.0-dev libsoup-3.0-dev libharfbuzz-dev libicu-dev libepoxy-dev libgcrypt20-dev libxkbcommon-dev
    libxml2-dev libfreetype-dev libfontconfig-dev libjpeg-dev libtasn1-6-dev libpng-dev libsqlite3-dev libwebp-dev
    zlib1g-dev libwoff-dev libavif-dev liblcms2-dev libxslt1-dev libdrm-dev libgbm-dev libegl-dev libgles-dev)
if [ -n "$SYSROOT_MODE" ]; then
    # (in the emulated armhf container: the sysroot is this system's /usr with the development packages)
    apt-get update
    apt-get install -y --no-install-recommends libc6-dev libstdc++-12-dev "${DEPS[@]}"
    tar -C / -cf "$PWD/sysroot.tar" usr/include usr/lib usr/share/pkgconfig usr/share/doc var/lib/dpkg etc/alternatives
    exit 0
fi
if [ -n "$CROSS" ]; then
    # (a cross build in an emulated container of the target's architecture would take many hours)
    if [ "$(dpkg --print-architecture)" = "$DEBARCH" ]; then
        echo "wpewebkit.sh: the cross build runs in a $DEBARCH container; run it in the runner's own" >&2
        exit 1
    fi
    apt-get update
    # (the host's compiler too: WebKit's code generators run its preprocessor, /usr/bin/gcc -E)
    apt-get install -y --no-install-recommends crossbuild-essential-"$DEBARCH" build-essential libglib2.0-dev-bin
    SYSROOT=/opt/sysroot
    mkdir -p "$SYSROOT"
    tar -C "$SYSROOT" -xf "$PWD/sysroot.tar"
    ln -sfn usr/lib "$SYSROOT/lib"
    tar -C "$SYSROOT" -xf "$PWD/gst-dev.tar"
    # (links to absolute paths pointed into the sysroot; Debian's cross compiler finds the C++ headers and runtime
    # in the sysroot's multiarch folders, where libstdc++-12-dev put them)
    find "$SYSROOT" -type l -lname '/*' | while read -r l; do ln -sfn "$SYSROOT$(readlink "$l")" "$l"; done
else
    apt-get update
    apt-get install -y --no-install-recommends build-essential "${DEPS[@]}"
    tar -C / -xf "$PWD/gst-dev.tar"
fi
# (GStreamer's prefix: what WebKit finds by pkg-config first; libsoup 3 and libxml2 are its builds too)
GST=${SYSROOT:-}/opt/gst
export LDFLAGS="-Wl,-rpath-link=$GST/lib"
apt-get install -y --no-install-recommends cmake ninja-build gperf ruby perl libjson-pp-perl python3 pkg-config \
    unifdef curl ca-certificates xz-utils patchelf file binutils binutils-multiarch

PREFIX=/opt/wpe
WORK=$PWD/work
mkdir -p "$WORK"
fetch "https://wpewebkit.org/releases/wpewebkit-$VERSION.tar.xz" "$SHA" "$WORK/wpewebkit.tar.xz"
tar -C "$WORK" -xf "$WORK/wpewebkit.tar.xz"
S=$WORK/wpewebkit-$VERSION
python3 "$HERE/wpewebkit-relocatable.py" "$S"
# (GCC 12 evaluates a static_assert in ANGLE's discarded `if constexpr` branch of a template; a run-time assertion
# says the same)
f=$S/Source/ThirdParty/ANGLE/src/libANGLE/ResourceMap.h
grep -q '        static_assert(kNeedsLock);' "$f"
sed -i 's/^        static_assert(kNeedsLock);$/        ASSERT(kNeedsLock);/' "$f"

cross=()
if [ -n "$CROSS" ]; then
    cat > "$WORK/toolchain.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR arm)
set(CMAKE_C_COMPILER $CROSS-gcc)
set(CMAKE_CXX_COMPILER $CROSS-g++)
set(CMAKE_LIBRARY_ARCHITECTURE $CROSS)
set(CMAKE_SYSROOT $SYSROOT)
set(CMAKE_FIND_ROOT_PATH $SYSROOT)
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
set(PKG_CONFIG_EXECUTABLE /usr/bin/pkg-config)
EOF
    export PKG_CONFIG_SYSROOT_DIR=$SYSROOT
    export PKG_CONFIG_LIBDIR=$SYSROOT/opt/gst/lib/pkgconfig:$SYSROOT/usr/lib/$CROSS/pkgconfig:$SYSROOT/usr/share/pkgconfig
    cross=(-DCMAKE_TOOLCHAIN_FILE="$WORK/toolchain.cmake")
else
    export PKG_CONFIG_PATH=/opt/gst/lib/pkgconfig
fi

cmake -S "$S" -B "$WORK/build" -G Ninja "${cross[@]}" -DPORT=WPE -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$PREFIX" -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_INSTALL_LIBEXECDIR=libexec \
    -DCMAKE_DISABLE_PRECOMPILE_HEADERS=ON \
    -DENABLE_WPE_LEGACY_API=OFF -DENABLE_WPE_PLATFORM=ON -DENABLE_WPE_PLATFORM_HEADLESS=ON \
    -DENABLE_WPE_PLATFORM_DRM=OFF -DENABLE_WPE_PLATFORM_WAYLAND=OFF -DENABLE_WPE_QT_API=OFF \
    -DUSE_GSTREAMER=ON -DUSE_GSTREAMER_GL=ON -DUSE_GSTREAMER_TRANSCODER=OFF -DUSE_GSTREAMER_WEBRTC=OFF \
    -DENABLE_VIDEO=ON -DENABLE_WEB_AUDIO=ON -DENABLE_MEDIA_SOURCE=ON -DENABLE_MEDIA_STREAM=OFF \
    -DENABLE_MEDIA_RECORDER=OFF -DENABLE_WEB_CODECS=OFF -DENABLE_ENCRYPTED_MEDIA=OFF -DENABLE_THUNDER=OFF \
    -DENABLE_WEB_RTC=OFF -DENABLE_WEBXR=OFF -DENABLE_GAMEPAD=OFF \
    -DENABLE_BUBBLEWRAP_SANDBOX=OFF -DENABLE_SPEECH_SYNTHESIS=OFF -DUSE_FLITE=OFF -DENABLE_SPELLCHECK=OFF \
    -DENABLE_WEBDRIVER=OFF -DENABLE_MINIBROWSER=OFF -DENABLE_DOCUMENTATION=OFF -DENABLE_INTROSPECTION=OFF \
    -DENABLE_JOURNALD_LOG=OFF -DUSE_ATK=OFF -DUSE_LIBBACKTRACE=OFF -DUSE_LIBHYPHEN=OFF -DUSE_JPEGXL=OFF \
    -DUSE_SYSPROF_CAPTURE=OFF -DUSE_VULKAN=OFF
ninja -C "$WORK/build" -j"$JOBS"
DESTDIR="$WORK/stage" ninja -C "$WORK/build" install
find "$WORK/stage$PREFIX" -maxdepth 4 | sort | head -80

pkg=$OUT/$TARGET/wpewebkit
rm -rf "$pkg"
mkdir -p "$(dirname "$pkg")"
mv "$WORK/stage$PREFIX" "$pkg"
tidy "$pkg"
license "$pkg" wpewebkit "$S/Source/WebCore/LICENSE-LGPL-2.1" "$S/Source/WebCore/LICENSE-APPLE" \
    "$S/Source/JavaScriptCore/COPYING.LIB"
find "$S/Source/ThirdParty" -maxdepth 2 \( -iname 'LICENSE*' -o -iname 'COPYING*' \) | while read -r f; do
    d=$pkg/share/licenses/wpewebkit/ThirdParty/$(basename "$(dirname "$f")")
    mkdir -p "$d"
    cp "$f" "$d/"
done

TRIPLET=${CROSS:-$(gcc -dumpmachine)}
GSTS=(gstreamer-core gstreamer-base gstreamer-good gstreamer-bad gstreamer-libav)
for g in "${GSTS[@]}"; do cp -a "$PWD/gst-stage/$TARGET/$g" "$OUT/$TARGET/"; done
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name wpewebkit --root "${SYSROOT:-/}" --search "/usr/lib/$TRIPLET" \
    --search "/lib/$TRIPLET" --search /usr/lib --strip "${CROSS:+$CROSS-}strip" --readelf readelf \
    $(printf -- '--depends %s ' "${GSTS[@]}")
for g in "${GSTS[@]}"; do rm -rf "${OUT:?}/$TARGET/$g"; done
du -sh "$pkg"
