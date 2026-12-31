#!/bin/bash
# GStreamer on Linux, in packages (the tool's names: repository.rs `needed_by`, packages.json's depends):
#   gstreamer-core   GStreamer's core: libgstreamer, -base, -controller, -net, the core elements and tracers, the
#                    plugin scanner, gst-launch/-inspect/-typefind
#   gstreamer-base   gst-plugins-base: its libraries (app, audio, video, pbutils, allocators, tag, riff, rtp, rtsp,
#                    sdp, fft, gl) and the plugins KompozR's playbin3 pipeline uses (playback, app, audioconvert,
#                    audioresample, videoconvertscale, typefind, volume, ogg, alsa, …), Opus, Vorbis and Theora's
#                    decoders, OpenGL (EGL); gst-play, gst-discoverer
#   gstreamer-good   gst-plugins-good: the demuxers (isomp4, matroska, avi, flv, adaptivedemux2 for HLS/DASH/MSS),
#                    parsers, audiofx (scaletempo), videofilter (videoflip), autodetect, pulse, soup (with libsoup 3),
#                    rtp/rtsp, vpx (VP8/VP9)
#   gstreamer-bad    gst-plugins-bad: its libraries (mpegts, codecparsers, play, cuda, …) and the video parsers, the
#                    MPEG-TS demuxer, opusparse, AV1 (libaom's decoder) and the hardware decoders: VA-API's (every
#                    architecture), NVIDIA's NVDEC (nvcodec: x86_64, aarch64; it loads the driver's libcuda and
#                    libnvcuvid at run time) and the V4L2 stateless decoders (v4l2codecs: aarch64, ARMv7)
#   gstreamer-libav  gst-libav over FFmpeg's decoders of H.264, H.265, AAC, MP3, AC-3 (FFmpeg built LGPL, linked
#                    statically into gst-libav's plugin: no FFmpeg shared libraries)
# The media library needs core, base and good (KompozR decodes AV1, VP9, VP8, Theora, Opus, Vorbis, FLAC and MP3
# itself); WPE WebKit's media (<video>, <audio>, Web Audio, MSE) all five. All LGPL-2.1-or-later, shared libraries;
# nothing GPL (no -ugly, no x264).
#
# Built in debian:bookworm (glibc 2.36) for the container's architecture (ARMv7: an emulated armhf container):
# gstreamer.sh <target triple>. With GST_DEV=<file>, the whole prefix (headers, pkg-config files) is also written
# there as a tar, for WPE WebKit's build.
. "$(dirname "$0")/lib.sh"

TARGET=$1
VERSION=1.28.10
SRC=https://gstreamer.freedesktop.org/src
declare -A SHA=(
    [gstreamer]=041320e1889a998af84084546dbc4028d977727c4b9e247e67b6716dc0e597f8
    [gst-plugins-base]=b8794b37bf24ab961444a32e4584d80718ef46f6172b5894a1cff472703520ab
    [gst-plugins-good]=1d5b4eadb355abebc73007431040802697331f50800b301369dcdbe1435ecd80
    [gst-plugins-bad]=d1f977b31a955f2e4056bf76e4140aedb6514dd4ac6cf827677053b6778b37ae
    [gst-libav]=0a1988dff6fee52a238544187c58a843091d054b2c93bcb559cb505153930153
)
FFMPEG=8.1.4
FFMPEG_SHA=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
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
    curl ca-certificates xz-utils patchelf file binutils git \
    libglib2.0-dev libpulse-dev libasound2-dev libogg-dev libbz2-dev libnghttp2-dev libpsl-dev libsqlite3-dev \
    libbrotli-dev libopus-dev libvorbis-dev libtheora-dev libvpx-dev libaom-dev libva-dev nasm \
    libegl-dev libgles-dev libgl-dev libgbm-dev \
    libgcrypt20-dev libdrm-dev zlib1g-dev
# (the V4L2 stateless decoders find their devices through udev: GUdev, carried by gstreamer-bad; libudev is the system's)
case "$TARGET" in
    aarch64-*|armv7-*) apt-get install -y --no-install-recommends libgudev-1.0-dev ;;
esac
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
# (by its configure script: its libxml2.so.2 has the symbol versions Debian's libxslt asks for, which the Meson
# build doesn't give it; with the debug functions, which Debian's libxml2 exports and its libxslt calls)
(
    cd "$WORK/libxml2-$LIBXML2"
    ./configure --prefix="$PREFIX" --libdir="$PREFIX/lib" --disable-static --without-icu --without-lzma \
        --without-python --without-readline --without-history
    make -j"$(nproc)"
    make install
)
objdump -T "$PREFIX/lib/libxml2.so.2" > "$WORK/libxml2.symbols"
grep -q 'LIBXML2_2.4.30' "$WORK/libxml2.symbols" || { echo "::error::libxml2 without its symbol versions"; exit 1; }
grep -q 'xmlXPathDebugDumpObject' "$WORK/libxml2.symbols" || { echo "::error::libxml2 without its debug functions"; exit 1; }
fetch "https://download.gnome.org/sources/libsoup/${LIBSOUP%.*}/libsoup-$LIBSOUP.tar.xz" "$LIBSOUP_SHA" \
    "$WORK/libsoup-$LIBSOUP.tar.xz"
tar -C "$WORK" -xf "$WORK/libsoup-$LIBSOUP.tar.xz"
meson setup "$WORK/libsoup-$LIBSOUP/build" "$WORK/libsoup-$LIBSOUP" --prefix="$PREFIX" --libdir=lib \
    --buildtype=release -Dgssapi=disabled -Dntlm=disabled -Dbrotli=enabled -Dtls_check=false \
    -Dintrospection=disabled -Dvapi=disabled -Ddocs=disabled -Ddoc_tests=false -Dtests=false -Dautobahn=disabled \
    -Dinstalled_tests=false -Dsysprof=disabled -Dpkcs11_tests=disabled
ninja -C "$WORK/libsoup-$LIBSOUP/build" install

# FFmpeg (LGPL-2.1-or-later), its decoders and parsers of what the web plays that GStreamer's own plugins don't
# decode (H.264, H.265, AAC, MP3, AC-3): for gst-libav, linked into its plugin (static, position-independent). Not
# shared libraries: these would have the sonames of a whole FFmpeg (libmpv's package's, the system's) and be found in
# their place, by LD_LIBRARY_PATH, which an app's launcher sets to every package's lib/.
fetch "https://ffmpeg.org/releases/ffmpeg-$FFMPEG.tar.xz" "$FFMPEG_SHA" "$WORK/ffmpeg.tar.xz"
tar -C "$WORK" -xf "$WORK/ffmpeg.tar.xz"
(
    cd "$WORK/ffmpeg-$FFMPEG"
    ./configure --prefix="$PREFIX" --libdir="$PREFIX/lib" --disable-shared --enable-static --disable-programs \
        --disable-doc --disable-debug --enable-pic --disable-avdevice --disable-everything --disable-autodetect \
        --enable-decoder=h264,hevc,aac,aac_fixed,aac_latm,mp3,mp3float,mp2,mp2float,ac3,eac3,alac \
        --enable-parser=h264,hevc,aac,aac_latm,mpegaudio,ac3 --enable-swresample --enable-avfilter
    if grep -qE 'CONFIG_GPL 1|CONFIG_VERSION3 1|CONFIG_NONFREE 1' config.h; then
        echo "::error::FFmpeg configured beyond LGPL-2.1"
        exit 1
    fi
    make -j"$(nproc)"
    make install
    # (what the static libraries need themselves, in their pkg-config files' Libs: meson asks for the shared ones')
    for f in "$PREFIX"/lib/pkgconfig/libav*.pc "$PREFIX"/lib/pkgconfig/libsw*.pc; do
        private=$(sed -n 's/^Libs.private: *//p' "$f")
        sed -i -e "s|^Libs: \(.*\)|Libs: \1 $private|" -e '/^Libs.private:/d' "$f"
    done
)

build() {
    local project=$1 package=$2
    shift 2
    fetch "$SRC/$project/$project-$VERSION.tar.xz" "${SHA[$project]}" "$WORK/$project-$VERSION.tar.xz"
    tar -C "$WORK" -xf "$WORK/$project-$VERSION.tar.xz"
    local src=$WORK/$project-$VERSION
    # (the options every project of GStreamer's has but gst-libav: examples, nls)
    local common=() o
    for o in examples tests nls doc; do
        if grep -q "^option('$o'" "$src"/meson*options*; then common+=("-D$o=disabled"); fi
    done
    meson setup "$src/build" "$src" --prefix="$PREFIX" --libdir=lib --buildtype=release -Db_ndebug=if-release \
        "${common[@]}" -Dpackage-origin="kompoz-tool packages" "$@"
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
    videotestsrc volume alsa ogg opus vorbis theora gl)
# (OpenGL and OpenGL ES together where Debian's GL headers let them be: not on armhf, which has OpenGL ES)
gl_api=opengl,gles2
if [ "$TARGET" = armv7-unknown-linux-gnueabihf ]; then gl_api=gles2; fi
build gst-plugins-base gstreamer-base -Dauto_features=disabled -Dorc=enabled -Dtools=enabled \
    -Dgl_api=$gl_api -Dgl_platform=egl -Dgl_winsys=egl,surfaceless -Dgl-graphene=disabled -Dgl-jpeg=disabled \
    -Dgl-png=disabled $(printf -- '-D%s=enabled ' "${base_plugins[@]}")

good_plugins=(apetag audiofx audioparsers auparse autodetect avi deinterlace debugutils equalizer flv icydemux id3demux
    interleave isomp4 level matroska multifile multipart replaygain rtp rtpmanager rtsp udp videobox videocrop
    videofilter wavenc wavparse adaptivedemux2 bz2 pulse soup vpx)
build gst-plugins-good gstreamer-good -Dauto_features=disabled -Dorc=enabled -Dhls-crypto=libgcrypt \
    $(printf -- '-D%s=enabled ' "${good_plugins[@]}")

bad_plugins=(videoparsers mpegtsdemux opus va codectimestamper id3tag aom)
# The hardware decoders beside VA-API: NVIDIA's NVDEC where NVIDIA's drivers are (x86_64, aarch64), the V4L2 stateless
# decoders of ARM boards' video blocks (Rockchip's, Allwinner's, the Raspberry Pi 5's HEVC, i.MX 8's Hantro …)
hw_plugins=()
case "$TARGET" in
    x86_64-*) hw_plugins=(nvcodec) ;;
    aarch64-*) hw_plugins=(nvcodec v4l2codecs) ;;
    armv7-*) hw_plugins=(v4l2codecs) ;;
esac
bad_plugins+=("${hw_plugins[@]}")
build gst-plugins-bad gstreamer-bad -Dauto_features=disabled -Dorc=enabled -Dgpl=disabled \
    $(printf -- '-D%s=enabled ' "${bad_plugins[@]}")

build gst-libav gstreamer-libav

if [ -n "${GST_DEV:-}" ]; then tar -C / -cf "$GST_DEV" "${PREFIX#/}"; fi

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
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name gstreamer-bad --depends gstreamer-core \
    --depends gstreamer-base "${search[@]}"
libav_licenses=$OUT/$TARGET/gstreamer-libav/share/licenses/gstreamer-libav
mkdir -p "$libav_licenses/ffmpeg"
cp "$WORK/ffmpeg-$FFMPEG/COPYING.LGPLv2.1" "$WORK/ffmpeg-$FFMPEG/LICENSE.md" "$libav_licenses/ffmpeg/"
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name gstreamer-libav --depends gstreamer-core \
    --depends gstreamer-base "${search[@]}"
if [ -n "$(find "$OUT/$TARGET/gstreamer-libav/lib" -maxdepth 1 \( -name 'libav*' -o -name 'libsw*' \))" ]; then
    echo "::error::gstreamer-libav carries FFmpeg's shared libraries: $(ls "$OUT/$TARGET/gstreamer-libav/lib")"
    exit 1
fi
[ -f "$libav_licenses/THIRD-PARTY.txt" ] ||
    printf 'Libraries gstreamer-libav carries beside its own (soname, where it comes from, its licence file):\n\n' \
        > "$libav_licenses/THIRD-PARTY.txt"
printf 'libgstlibav.so (linked in)\tFFmpeg %s, built by this recipe (LGPL-2.1-or-later)\tffmpeg/COPYING.LGPLv2.1\n' \
    "$FFMPEG" >> "$libav_licenses/THIRD-PARTY.txt"

# A check, run from the packages alone (the build's prefix moved away): the plugins load, a pipeline plays.
mv "$PREFIX" "$PREFIX.built"
S=$OUT/$TARGET
GST_PLUGIN_SYSTEM_PATH_1_0=
LD_LIBRARY_PATH=
for p in gstreamer-core gstreamer-base gstreamer-good gstreamer-bad gstreamer-libav; do
    GST_PLUGIN_SYSTEM_PATH_1_0+="${GST_PLUGIN_SYSTEM_PATH_1_0:+:}$S/$p/lib/gstreamer-1.0"
    LD_LIBRARY_PATH+="${LD_LIBRARY_PATH:+:}$S/$p/lib"
done
export GST_PLUGIN_SYSTEM_PATH_1_0 LD_LIBRARY_PATH
export GST_PLUGIN_SCANNER_1_0="$S/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner"
export GST_REGISTRY_1_0=$WORK/registry.bin
for e in playbin3 decodebin3 uridecodebin3 appsink audioconvert scaletempo videoflip videoconvert qtdemux \
    matroskademux hlsdemux2 dashdemux2 mssdemux2 souphttpsrc autoaudiosink pulsesink alsasink fakesink typefind \
    opusdec vorbisdec theoradec vp8dec vp9dec glupload h264parse h265parse tsdemux av1dec opusparse \
    avdec_h264 avdec_h265 avdec_aac avdec_mp3; do
    "$S/gstreamer-core/bin/gst-inspect-1.0" --exists "$e" || { echo "::error::$e isn't there"; exit 1; }
done
"$S/gstreamer-core/bin/gst-launch-1.0" -q audiotestsrc num-buffers=50 ! audioconvert ! scaletempo ! fakesink
# (the hardware decoders' plugins: built and loadable; their elements register only where the hardware is, which the
# build's container hasn't got)
for p in "${hw_plugins[@]}"; do
    [ -f "$S/gstreamer-bad/lib/gstreamer-1.0/libgst$p.so" ] || { echo "::error::the $p plugin isn't there"; exit 1; }
    "$S/gstreamer-core/bin/gst-inspect-1.0" "$p" > /dev/null || { echo "::error::the $p plugin doesn't load"; exit 1; }
done
if "$S/gstreamer-core/bin/gst-inspect-1.0" --exists x264enc; then echo "::error::a GPL plugin"; exit 1; fi
"$S/gstreamer-core/bin/gst-launch-1.0" -q videotestsrc num-buffers=30 ! videoflip method=clockwise ! videoconvert \
    ! matroskamux ! filesink location="$WORK/t.mkv"
"$S/gstreamer-base/bin/gst-discoverer-1.0" "$WORK/t.mkv"
"$S/gstreamer-core/bin/gst-inspect-1.0" | tail -n 1
mv "$PREFIX.built" "$PREFIX"
