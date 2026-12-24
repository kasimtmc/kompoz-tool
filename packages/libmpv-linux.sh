#!/bin/bash
# libmpv for the mpv library on Linux (kompoz-mpv loads libmpv.so.2), LGPL throughout, shared libraries:
#   mpv built with -Dgpl=false (LGPL-2.1-or-later), libmpv only (no player), its render API's OpenGL/EGL, Wayland
#   and VA-API (through Wayland) where the build has them, PipeWire, PulseAudio and ALSA for sound (no DRM output:
#   it needs libdisplay-info, which Debian 12 hasn't, and an app renders through the render API);
#   FFmpeg built shared without --enable-gpl and --enable-version3 (LGPL-2.1-or-later), with dav1d and GnuTLS;
#   libplacebo (LGPL-2.1-or-later) built for OpenGL.
# The libraries they need that the system doesn't give (libass, FriBidi, dav1d, GnuTLS and its own, Little CMS, …)
# are carried from Debian 12 with their copyright files.
#
# Built in debian:bookworm (glibc 2.36) for the runner's architecture: libmpv-linux.sh <target triple>
. "$(dirname "$0")/lib.sh"

TARGET=$1
MPV=0.42.0
MPV_SHA=bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd
FFMPEG=8.1.4
FFMPEG_SHA=8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
PLACEBO=v7.387.0
PLACEBO_COMMIT=275f7dea27924cdd34ab2e6c20e448b6bc4fab65
MESON=1.9.1

export DEBIAN_FRONTEND=noninteractive
apt-get update
apt-get install -y --no-install-recommends build-essential ninja-build pkg-config python3 python3-venv nasm git \
    curl ca-certificates xz-utils patchelf file binutils \
    libass-dev libfreetype-dev libfribidi-dev libharfbuzz-dev libpulse-dev libasound2-dev libpipewire-0.3-dev \
    libegl-dev libgl-dev libgles-dev libwayland-dev wayland-protocols libxkbcommon-dev libva-dev libdrm-dev \
    libgbm-dev libdav1d-dev libgnutls28-dev zlib1g-dev liblcms2-dev
python3 -m venv /opt/venv
/opt/venv/bin/pip install "meson==$MESON" jinja2
export PATH=/opt/venv/bin:$PATH

PREFIX=/opt/mpv
WORK=$PWD/work
mkdir -p "$WORK"
export PKG_CONFIG_PATH=$PREFIX/lib/pkgconfig

# FFmpeg, LGPL, shared.
fetch "https://ffmpeg.org/releases/ffmpeg-$FFMPEG.tar.xz" "$FFMPEG_SHA" "$WORK/ffmpeg.tar.xz"
tar -C "$WORK" -xf "$WORK/ffmpeg.tar.xz"
(
    cd "$WORK/ffmpeg-$FFMPEG"
    ./configure --prefix="$PREFIX" --libdir="$PREFIX/lib" --enable-shared --disable-static --disable-programs \
        --disable-doc --disable-debug --enable-pic --enable-gnutls --enable-libdav1d --enable-vaapi --enable-libdrm
    grep -E '^(GPL|VERSION3|NONFREE)' ffbuild/config.mak || true
    if grep -qE 'CONFIG_GPL 1|CONFIG_VERSION3 1|CONFIG_NONFREE 1' config.h; then
        echo "::error::FFmpeg configured beyond LGPL-2.1"
        exit 1
    fi
    make -j"$(nproc)"
    make install
)

# libplacebo, OpenGL.
git_at https://code.videolan.org/videolan/libplacebo.git "$PLACEBO" "$PLACEBO_COMMIT" "$WORK/libplacebo"
meson setup "$WORK/libplacebo/build" "$WORK/libplacebo" --prefix="$PREFIX" --libdir=lib --buildtype=release \
    -Dvulkan=disabled -Dopengl=enabled -Dd3d11=disabled -Dglslang=disabled -Dshaderc=disabled -Dlcms=enabled \
    -Dlibdovi=disabled -Ddemos=false -Dtests=false -Dunwind=disabled -Dxxhash=disabled
ninja -C "$WORK/libplacebo/build" install

# mpv, the library only, LGPL.
fetch "https://github.com/mpv-player/mpv/archive/refs/tags/v$MPV.tar.gz" "$MPV_SHA" "$WORK/mpv.tar.gz"
tar -C "$WORK" -xzf "$WORK/mpv.tar.gz"
M=$WORK/mpv-$MPV
meson setup "$M/build" "$M" --prefix="$PREFIX" --libdir=lib --buildtype=release -Db_ndebug=if-release \
    -Dgpl=false -Dlibmpv=true -Dcplayer=false -Dtests=false -Dfuzzers=false \
    -Dlua=disabled -Djavascript=disabled -Dlibarchive=disabled -Dcdda=disabled -Ddvbin=disabled -Ddvda=disabled \
    -Ddvdnav=disabled -Dlibbluray=disabled -Duchardet=disabled -Drubberband=disabled -Dzimg=disabled \
    -Dvapoursynth=disabled -Dlibcurl=disabled -Dsubrandr=disabled -Dcplugins=disabled -Dsdl2-audio=disabled \
    -Dsdl2-video=disabled -Dsdl2-gamepad=disabled -Djack=disabled -Dopenal=disabled -Doss-audio=disabled \
    -Dsndio=disabled -Dcaca=disabled -Dsixel=disabled -Dx11=disabled -Dxv=disabled -Dvdpau=disabled \
    -Dvulkan=disabled -Dshaderc=disabled -Dspirv-cross=disabled -Dcuda-hwaccel=disabled -Dcuda-interop=disabled \
    -Dpipewire=enabled -Dpulse=enabled -Dalsa=enabled -Degl=enabled -Dgl=enabled -Dplain-gl=enabled \
    -Ddrm=disabled -Dgbm=disabled -Degl-drm=disabled -Dvaapi-drm=disabled -Dvaapi=auto -Dwayland=auto \
    -Dlcms2=enabled -Dzlib=enabled \
    -Dlibavdevice=disabled -Djpeg=disabled -Dmanpage-build=disabled -Dhtml-build=disabled -Dpdf-build=disabled
grep -E "gpl|GPL" "$M/build/meson-logs/meson-log.txt" | tail -n 5 || true
ninja -C "$M/build" install

pkg=$OUT/$TARGET/libmpv
rm -rf "$pkg"
mkdir -p "$pkg/lib"
cp -a "$PREFIX"/lib/libmpv.so.* "$pkg/lib/"
license "$pkg" libmpv "$M/LICENSE.LGPL" "$M/Copyright"
mkdir -p "$pkg/share/licenses/libmpv/ffmpeg" "$pkg/share/licenses/libmpv/libplacebo"
cp "$WORK/ffmpeg-$FFMPEG/COPYING.LGPLv2.1" "$WORK/ffmpeg-$FFMPEG/LICENSE.md" "$pkg/share/licenses/libmpv/ffmpeg/"
cp "$WORK/libplacebo/LICENSE" "$pkg/share/licenses/libmpv/libplacebo/"

TRIPLET=$(gcc -dumpmachine)
python3 "$HERE/bundle.py" --store "$OUT/$TARGET" --name libmpv --search "$PREFIX/lib" --search "/usr/lib/$TRIPLET" \
    --search "/lib/$TRIPLET" --search /usr/lib \
    --from-recipe "libav=FFmpeg $FFMPEG, built by this recipe (LGPL-2.1-or-later)\tffmpeg/COPYING.LGPLv2.1" \
    --from-recipe "libsw=FFmpeg $FFMPEG, built by this recipe (LGPL-2.1-or-later)\tffmpeg/COPYING.LGPLv2.1" \
    --from-recipe "libplacebo=libplacebo $PLACEBO, built by this recipe (LGPL-2.1-or-later)\tlibplacebo/LICENSE"

# A check from the package alone: libmpv loads, reports its version and plays a generated clip through its null
# outputs.
mv "$PREFIX" "$PREFIX.built"
gcc -o "$WORK/check" "$HERE/checks/mpv-check.c" -ldl
python3 -c "import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(bytes(48000*4)); w.close()" "$WORK/t.wav"
"$WORK/check" "$pkg/lib/libmpv.so.2" "$WORK/t.wav"
mv "$PREFIX.built" "$PREFIX"
