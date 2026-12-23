#!/bin/bash
# Windows' prebuilt DLLs that are taken from their upstream's own signed or digest-published builds, pinned by
# SHA-256 (GitHub's digests of the release assets), laid out as the tool reads them (windows_dist.rs):
#   lavapipe  Mesa's lavapipe, mesa-dist-win's MSVC build (the one KompozR's CI ships today): bin/vulkan_lvp.dll
#             and bin/lvp_icd.x86_64.json. Building Mesa with LLVM for MSVC from source is mesa-dist-win's own
#             multi-hour pipeline; its release is that pipeline's output.
#   libmpv    mpv's own Windows build of its library, the LGPL variant (mpv's CI: -Dgpl=false over BtbN's LGPL
#             FFmpeg build, which is --enable-version3, so the DLL as a whole is LGPL-3.0-or-later):
#             bin/libmpv-2.dll
# Each DLL is checked to import nothing but Windows' own DLLs and the ones shipped beside it.
#
#   windows.sh lavapipe|libmpv <arch: x86_64|aarch64>
. "$(dirname "$0")/lib.sh"

WHAT=$1
ARCH=$2
MESA=26.2.4
MESA_SHA=351fc8c8b695878ffb3eaa044b3ead08672a48b1a045e3c3e3975811df0f6695
MPV=0.42.0
declare -A MPV_SHA=(
    [x86_64]=8e5f77430efc53ef175804ba6618527e3af0448a0dcabf04d3cc72659d1a6fce
    [aarch64]=e5092a8ec0878127fcac2c33d15c566c569bd9dcf13cee4829ae91a2770abbcb
)
MPV_SRC_SHA=bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd
TOOL_LICENSES=$HERE/../crates/kompoz-tool-core/windows-dist

sudo apt-get install -y --no-install-recommends p7zip-full binutils-mingw-w64-x86-64 unzip >/dev/null
WORK=$PWD/work-$WHAT-$ARCH
mkdir -p "$WORK"

targets() {
    case "$ARCH" in
        x86_64) echo x86_64-pc-windows-msvc x86_64-pc-windows-gnu ;;
        aarch64) echo aarch64-pc-windows-msvc aarch64-pc-windows-gnullvm ;;
    esac
}

case "$WHAT" in
    lavapipe)
        [ "$ARCH" = x86_64 ] || { echo "mesa-dist-win's MSVC build is x86 and x64 only"; exit 1; }
        fetch "https://github.com/pal1000/mesa-dist-win/releases/download/$MESA/mesa3d-$MESA-release-msvc.7z" \
            "$MESA_SHA" "$WORK/mesa.7z"
        7z x -o"$WORK/mesa" "$WORK/mesa.7z" >/dev/null
        ls "$WORK/mesa" "$WORK/mesa/x64" | head -50
        for t in $(targets); do
            pkg=$OUT/$t/lavapipe
            mkdir -p "$pkg/bin"
            cp "$WORK/mesa/x64/vulkan_lvp.dll" "$WORK/mesa/x64/lvp_icd.x86_64.json" "$pkg/bin/"
            # the DLLs it imports from the same folder, if any
            for i in $(imports "$pkg/bin/vulkan_lvp.dll"); do
                f=$(ls "$WORK/mesa/x64" | grep -ix "$i" || true)
                [ -n "$f" ] && cp "$WORK/mesa/x64/$f" "$pkg/bin/"
            done
            check_imports "$pkg/bin"
            license "$pkg" lavapipe "$TOOL_LICENSES/mesa.txt" "$TOOL_LICENSES/Apache-2.0-WITH-LLVM-exception.txt" \
                "$TOOL_LICENSES/zlib.txt" "$TOOL_LICENSES/zstd-BSD-3-Clause.txt"
            cat "$pkg/bin/lvp_icd.x86_64.json"
        done
        ;;
    libmpv)
        fetch "https://github.com/mpv-player/mpv/releases/download/v$MPV/libmpv-v$MPV-$ARCH-w64-mingw32-lgpl.zip" \
            "${MPV_SHA[$ARCH]}" "$WORK/libmpv.zip"
        unzip -o -d "$WORK/libmpv" "$WORK/libmpv.zip" >/dev/null
        find "$WORK/libmpv" -maxdepth 3 | head -50
        # mpv's own licence texts, from its release's source
        fetch "https://github.com/mpv-player/mpv/archive/refs/tags/v$MPV.tar.gz" "$MPV_SRC_SHA" "$WORK/mpv-src.tar.gz"
        tar -C "$WORK" -xzf "$WORK/mpv-src.tar.gz" "mpv-$MPV/LICENSE.LGPL" "mpv-$MPV/Copyright"
        for t in $(targets); do
            pkg=$OUT/$t/libmpv
            mkdir -p "$pkg/bin"
            find "$WORK/libmpv" -iname '*.dll' -exec cp {} "$pkg/bin/" \;
            [ -f "$pkg/bin/libmpv-2.dll" ] || { echo "::error::no libmpv-2.dll in the zip"; exit 1; }
            check_imports "$pkg/bin"
            license "$pkg" libmpv "$WORK/mpv-$MPV/LICENSE.LGPL" "$WORK/mpv-$MPV/Copyright" "$HERE/licenses/LGPL-3.0.txt" "$HERE/licenses/GPL-3.0.txt" \
                "$HERE/licenses/libmpv-windows.txt"
        done
        ;;
    *) echo "windows.sh lavapipe|libmpv <arch>"; exit 1 ;;
esac
