#!/bin/bash
# GStreamer for the media library on Linux, in three packages (the tool's names: repository.rs `needed_by`):
#   gstreamer-core  GStreamer's core: libgstreamer, -base, -controller, -net, the core elements and tracers, the
#                   plugin scanner, gst-launch/-inspect/-typefind
#   gstreamer-base  gst-plugins-base: its libraries (app, audio, video, pbutils, allocators, tag, riff, rtp, rtsp,
#                   sdp, fft) and the plugins KompozR's playbin3 pipeline uses (playback, app, audioconvert,
#                   audioresample, videoconvertscale, typefind, volume, ogg, alsa, …); gst-play, gst-discoverer
#   gstreamer-good  gst-plugins-good: the demuxers (isomp4, matroska, avi, flv, adaptivedemux2 for HLS/DASH/MSS),
#                   parsers, audiofx (scaletempo), videofilter (videoflip), autodetect, pulse, soup, rtp/rtsp
# All LGPL-2.1-or-later, shared libraries; no -bad, -ugly or libav plugins: KompozR decodes AV1, VP9, VP8, Theora,
# Opus, Vorbis, FLAC and MP3 itself (its own GStreamer decoders), H.264/H.265 come from the system's VA-API plugins
# where it has them.
#
# Built in debian:bookworm (glibc 2.36) for the runner's architecture: gstreamer.sh <target triple>
. "$(dirname "$0")/lib.sh"

TARGET=$1
VERSION=1.28.10
SRC=https://gstreamer.freedesktop.org/src
declare -A SHA=(
    [gstreamer]=041320e1889a998af84084546dbc4028d977727c4b9e247e67b6716dc0e597f8
    [gst-plugins-base]=b8794b37bf24ab961444a32e4584d80718ef46f6172b5894a1cff472703520ab
    [gst-plugins-good]=1d5b4eadb355abebc73007431040802697331f50800b301369dcdbe1435ecd80
)
ORC=0.4.44
ORC_SHA=4aeb97aea2b58224029dc2b23d7d064cfa990cb4fb8c4da440bcbe9c95bc5d2d
LIBXML2=2.13.9
LIBXML2_SHA=a2c9ae7b770da34860050c309f903221c67830c86e4a7e760692b803df95143a
LIBSOUP=3.6.6
LIBSOUP_SHA=51ed0ae06f9d5a40f401ff459e2e5f652f9a510b7730e1359ee66d14d4872740
MESON=1.9.1

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends build-essential ninja-build pkg-config python3 python3-venv flex bison \
    curl ca-certificates xz-utils patchelf file binutils \
    libglib2.0-dev libpulse-dev libasound2-dev libogg-dev libbz2-dev libnghttp2-dev libpsl-dev libsqlite3-dev \
    libbrotli-dev \
    libgcrypt20-dev libdrm-dev zlib1g-dev
python3 -m venv /opt/venv
/opt/venv/bin/pip install "meson==$MESON"
export PATH=/opt/venv/bin:$PATH

PREFIX=/opt/gst
STAGE=$PWD/stage
WORK=$PWD/work
mkdir -p "$WORK" "$STAGE"
export PKG_CONFIG_PATH=$PREFIX/lib/pkgconfig
export PATH=$PREFIX/bin:$PATH

# Orc (BSD-2-Clause), newer than Debian 12's (gst-plugins-base wants 0.4.34): into the prefix, carried by the
# package that needs it first (gstreamer-base).
fetch "$SRC/orc/orc-$ORC.tar.xz" "$ORC_SHA" "$WORK/orc-$ORC.tar.xz"
tar -C "$WORK" -xf "$WORK/orc-$ORC.tar.xz"
meson setup "$WORK/orc-$ORC/build" "$WORK/orc-$ORC" --prefix="$PREFIX" --libdir=lib --buildtype=release \
    -Dtests=disabled -Dbenchmarks=disabled -Dexamples=disabled
ninja -C "$WORK/orc-$ORC/build" install

# libxml2 (MIT) without ICU, for adaptivedemux2's DASH manifests (Debian's links ICU's 30 MB in), and libsoup 3
# (LGPL-2.1-or-later) without Kerberos and NTLM: gst-plugins-good's soup and adaptivedemux2 plugins load it at
# run time (by its name: an app has the packages' lib/ folders on LD_LIBRARY_PATH) and register their elements
# only where it loads. Both into the prefix, carried by gstreamer-good.
fetch "https://download.gnome.org/sources/libxml2/${LIBXML2%.*}/libxml2-$LIBXML2.tar.xz" "$LIBXML2_SHA" \
    "$WORK/libxml2-$LIBXML2.tar.xz"
tar -C "$WORK" -xf "$WORK/libxml2-$LIBXML2.tar.xz"
meson setup "$WORK/libxml2-$LIBXML2/build" "$WORK/libxml2-$LIBXML2" --prefix="$PREFIX" --libdir=lib \
    --buildtype=release -Dicu=disabled -Dlzma=disabled -Dpython=disabled -Dreadline=disabled -Dhistory=disabled
ninja -C "$WORK/libxml2-$LIBXML2/build" install
fetch "https://download.gnome.org/sources/libsoup/${LIBSOUP%.*}/libsoup-$LIBSOUP.tar.xz" "$LIBSOUP_SHA" \
    "$WORK/libsoup-$LIBSOUP.tar.xz"
tar -C "$WORK" -xf "$WORK/libsoup-$LIBSOUP.tar.xz"
meson setup "$WORK/libsoup-$LIBSOUP/build" "$WORK/libsoup-$LIBSOUP" --prefix="$PREFIX" --libdir=lib \
    --buildtype=release -Dgssapi=disabled -Dntlm=disabled -Dbrotli=enabled -Dtls_check=false \
    -Dintrospection=disabled -Dvapi=disabled -Ddocs=disabled -Ddoc_tests=false -Dtests=false -Dautobahn=disabled \
    -Dinstalled_tests=false -Dsysprof=disabled -Dpkcs11_tests=disabled
ninja -C "$WORK/libsoup-$LIBSOUP/build" install

build() {
    local project=$1 package=$2
    shift 2
    fetch "$SRC/$project/$project-$VERSION.tar.xz" "${SHA[$project]}" "$WORK/$project-$VERSION.tar.xz"
    tar -C "$WORK" -xf "$WORK/$project-$VERSION.tar.xz"
    local src=$WORK/$project-$VERSION
    meson setup "$src/build" "$src" --prefix="$PREFIX" --libdir=lib --buildtype=release -Db_ndebug=if-release \
        -Dexamples=disabled -Dtests=disabled -Dnls=disabled -Ddoc=disabled -Dpackage-origin="kompoz-tool packages" \
        "$@"
    ninja -C "$src/build"
    DESTDIR="$STAGE/$package" meson install -C "$src/build" --no-rebuild
    meson install -C "$src/build" --no-rebuild
    local pkg=$OUT/$TARGET/$package
    rm -rf "$pkg"
    mkdir -p "$(dirname "$pkg")"
    mv "$STAGE/$package$PREFIX" "$pkg"
    tidy "$pkg"
    license "$pkg" "$package" "$src/COPYING"
    if [ -f "$src/AUTHORS" ]; then cp "$src/AUTHORS" "$pkg/share/licenses/$package/"; fi
}

build gstreamer gstreamer-core \
    -Dintrospection=disabled -Dbash-completion=disabled -Dlibunwind=disabled -Dlibdw=disabled \
    -Dptp-helper=disabled -Dcheck=disabled -Dbenchmarks=disabled -Dtools=enabled -Dcoretracers=enabled

base_plugins=(app audioconvert audiomixer audiorate audioresample audiotestsrc compositor debugutils drm dsd encoding
    gio gio-typefinder overlaycomposition pbtypes playback rawparse subparse tcp typefind videoconvertscale videorate
    videotestsrc volume alsa ogg)
build gst-plugins-base gstreamer-base -Dauto_features=disabled -Dorc=enabled -Dtools=enabled \
    $(printf -- '-D%s=enabled ' "${base_plugins[@]}")

good_plugins=(apetag audiofx audioparsers auparse autodetect avi deinterlace debugutils equalizer flv icydemux id3demux
    interleave isomp4 level matroska multifile multipart replaygain rtp rtpmanager rtsp udp videobox videocrop
    videofilter wavenc wavparse adaptivedemux2 bz2 pulse soup)
build gst-plugins-good gstreamer-good -Dauto_features=disabled -Dorc=enabled -Dhls-crypto=libgcrypt \
    $(printf -- '-D%s=enabled ' "${good_plugins[@]}")

# Self-contained, each package's RUNPATHs to itself and the packages it depends on.
TRIPLET=$(gcc -dumpmachine)
search=(--search "/usr/lib/$TRIPLET" --search "/lib/$TRIPLET" --search /usr/lib)
orc=(--search "$PREFIX/lib" --from-recipe "liborc=Orc $ORC, built by this recipe (BSD-2-Clause)\torc/COPYING")
mkdir -p "$OUT/$TARGET/gstreamer-base/share/licenses/gstreamer-base/orc"
cp "$WORK/orc-$ORC/COPYING" "$OUT/$TARGET/gstreamer-base/share/licenses/gstreamer-base/orc/"
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name gstreamer-core "${search[@]}"
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name gstreamer-base --depends gstreamer-core "${orc[@]}" "${search[@]}"
good_licenses=$OUT/$TARGET/gstreamer-good/share/licenses/gstreamer-good
mkdir -p "$good_licenses/libxml2" "$good_licenses/libsoup"
cp "$WORK/libxml2-$LIBXML2/Copyright" "$good_licenses/libxml2/"
cp "$WORK/libsoup-$LIBSOUP/COPYING" "$good_licenses/libsoup/"
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name gstreamer-good --depends gstreamer-core \
    --depends gstreamer-base --extra libsoup-3.0.so.0 --search "$PREFIX/lib" \
    --from-recipe "libxml2=libxml2 $LIBXML2, built by this recipe (MIT)\tlibxml2/Copyright" \
    --from-recipe "libsoup=libsoup $LIBSOUP, built by this recipe (LGPL-2.1-or-later)\tlibsoup/COPYING" "${search[@]}"

# A check, run from the packages alone (the build's prefix moved away): the plugins load, a pipeline plays.
mv "$PREFIX" "$PREFIX.built"
S=$OUT/$TARGET
export GST_PLUGIN_SYSTEM_PATH_1_0="$S/gstreamer-core/lib/gstreamer-1.0:$S/gstreamer-base/lib/gstreamer-1.0:$S/gstreamer-good/lib/gstreamer-1.0"
export GST_PLUGIN_SCANNER_1_0="$S/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner"
export GST_REGISTRY_1_0=$WORK/registry.bin
export LD_LIBRARY_PATH="$S/gstreamer-core/lib:$S/gstreamer-base/lib:$S/gstreamer-good/lib"
for e in playbin3 decodebin3 uridecodebin3 appsink audioconvert scaletempo videoflip videoconvert qtdemux \
    matroskademux hlsdemux2 dashdemux2 mssdemux2 souphttpsrc autoaudiosink pulsesink alsasink fakesink typefind; do
    "$S/gstreamer-core/bin/gst-inspect-1.0" --exists "$e" || { echo "::error::$e isn't there"; exit 1; }
done
"$S/gstreamer-core/bin/gst-launch-1.0" -q audiotestsrc num-buffers=50 ! audioconvert ! scaletempo ! fakesink
if "$S/gstreamer-core/bin/gst-inspect-1.0" --exists x264enc; then echo "::error::a GPL plugin"; exit 1; fi
"$S/gstreamer-core/bin/gst-launch-1.0" -q videotestsrc num-buffers=30 ! videoflip method=clockwise ! videoconvert \
    ! matroskamux ! filesink location="$WORK/t.mkv"
"$S/gstreamer-base/bin/gst-discoverer-1.0" "$WORK/t.mkv"
"$S/gstreamer-core/bin/gst-inspect-1.0" | tail -n 1
mv "$PREFIX.built" "$PREFIX"
