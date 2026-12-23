#!/bin/bash
# Khronos' Vulkan loader for Windows (vulkan-1.dll), built from its source with MSVC (the C runtime linked in, as
# the loader's own build does), at the Vulkan SDK release KompozR's CI uses: bin/vulkan-1.dll. Apache-2.0.
# Runs on a Windows runner, in Git's bash: vulkan-loader.sh <arch: x86_64>
. "$(dirname "$0")/lib.sh"

ARCH=$1
TAG=vulkan-sdk-1.4.341.0
HEADERS_SHA=d73bc5036b6556b741f6985ff600ca720308c5f2850e4a43ceb498bd3de069e7
LOADER_SHA=fe982697c780a950641bfcf94707135c26c501352242d285fa95d087d691292e
case "$ARCH" in
    x86_64) PLATFORM=x64; TARGETS="x86_64-pc-windows-msvc x86_64-pc-windows-gnu" ;;
    *) echo "vulkan-loader.sh x86_64"; exit 1 ;;
esac

WORK=$PWD/work-vulkan-loader
mkdir -p "$WORK"
fetch "https://github.com/KhronosGroup/Vulkan-Headers/archive/refs/tags/$TAG.tar.gz" "$HEADERS_SHA" "$WORK/headers.tar.gz"
fetch "https://github.com/KhronosGroup/Vulkan-Loader/archive/refs/tags/$TAG.tar.gz" "$LOADER_SHA" "$WORK/loader.tar.gz"
tar -C "$WORK" -xzf "$WORK/headers.tar.gz"
tar -C "$WORK" -xzf "$WORK/loader.tar.gz"
H=$WORK/Vulkan-Headers-$TAG
L=$WORK/Vulkan-Loader-$TAG

cmake -S "$H" -B "$WORK/headers-build" -A "$PLATFORM" -DCMAKE_INSTALL_PREFIX="$WORK/headers-install"
cmake --build "$WORK/headers-build" --config Release --target install
cmake -S "$L" -B "$WORK/loader-build" -A "$PLATFORM" -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTS=OFF \
    -DUPDATE_DEPS=OFF -DVULKAN_HEADERS_INSTALL_DIR="$WORK/headers-install" \
    -DCMAKE_PREFIX_PATH="$WORK/headers-install"
cmake --build "$WORK/loader-build" --config Release
dll=$(find "$WORK/loader-build" -iname vulkan-1.dll | grep -i release | head -n 1)
[ -n "$dll" ] || { echo "::error::no vulkan-1.dll built"; exit 1; }

for t in $TARGETS; do
    pkg=$OUT/$t/vulkan-loader
    mkdir -p "$pkg/bin"
    cp "$dll" "$pkg/bin/vulkan-1.dll"
    license "$pkg" vulkan-loader "$L/LICENSE.txt"
done
