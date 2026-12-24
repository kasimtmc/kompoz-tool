#!/bin/bash
# The Linux packages end to end, as an app's developer meets them: a new KompozR app (`kompoz new`) given the media
# and WebView libraries by `kompoz add`, which installs their prebuilt packages from the repository folder into an
# empty store (GStreamer's five, WPE WebKit); packaged by `kompoz package linux`, which ships them in the .tar.gz
# and the AppImage with a launcher; each run on X11 (Xvfb, Vulkan on lavapipe) from where it is unpacked: the
# WebView's page and its <video>, the media library playing a clip, both from the packages (checks/e2e-app.rs).
#
#   e2e-linux.sh <kompoz> <repository dir> <KompozR checkout> <target triple>
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
KOMPOZ=$(realpath "$1")
REPO=$(realpath "$2")
KOMPOZR=$(realpath "$3")
TARGET=$4
WORK=$(mktemp -d)
export KOMPOZ_PACKAGES_HOME=$WORK/store XDG_CACHE_HOME=$WORK/cache
APP=$WORK/apps/e2e

"$KOMPOZ" new e2e --rust --path "$WORK/apps" --id dev.kompozr.e2e --title "KompozR packages check" \
    --framework "path:$KOMPOZR"
cp "$HERE/checks/e2e-app.rs" "$APP/src/lib.rs"
"$KOMPOZ" add media webview --manifest-path "$APP/Cargo.toml" --repository "$REPO" --yes
"$KOMPOZ" packages list --target "$TARGET"
for p in gstreamer-core gstreamer-base gstreamer-good gstreamer-bad gstreamer-libav wpewebkit; do
    test -f "$KOMPOZ_PACKAGES_HOME/$TARGET/$p/kompoz-installed.json" || { echo "::error::kompoz add didn't install $p"; exit 1; }
done

# A clip (VP8 and Vorbis in WebM) made with the store's GStreamer.
S=$KOMPOZ_PACKAGES_HOME/$TARGET
GST_PLUGIN_SYSTEM_PATH_1_0=$(printf '%s:' "$S"/gstreamer-*/lib/gstreamer-1.0) \
    GST_PLUGIN_SCANNER_1_0=$S/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner \
    GST_REGISTRY_1_0=$WORK/registry.bin LD_LIBRARY_PATH=$(printf '%s:' "$S"/gstreamer-*/lib) \
    "$S/gstreamer-core/bin/gst-launch-1.0" -q -e videotestsrc num-buffers=90 ! video/x-raw,width=320,height=240 \
    ! vp8enc deadline=1 ! webmmux name=m ! filesink location="$WORK/clip.webm" \
    audiotestsrc num-buffers=130 ! audioconvert ! vorbisenc ! m.

"$KOMPOZ" package linux --manifest-path "$APP/Cargo.toml" --out "$WORK/out" --no-flatpak --no-deb --no-rpm --no-aur
ls -la "$WORK/out"
TAR=$(ls "$WORK"/out/e2e-*-linux-*.tar.gz)
IMAGE=$(ls "$WORK"/out/e2e-*-linux-*.AppImage)

# What the .tar.gz has: the packages beside the program, their licenses, the launcher.
mkdir "$WORK/tar"
tar -C "$WORK/tar" -xzf "$TAR"
T=$(ls -d "$WORK"/tar/e2e-*)
for p in gstreamer-core gstreamer-base gstreamer-good gstreamer-bad gstreamer-libav wpewebkit; do
    test -d "$T/lib/e2e/packages/$p/lib" || { echo "::error::the .tar.gz hasn't $p"; exit 1; }
    test -d "$T/share/licenses/e2e/packages/$p" || { echo "::error::the .tar.gz hasn't $p's licenses"; exit 1; }
done
test -x "$T/lib/e2e/packages/wpewebkit/libexec/wpe-webkit-2.0/WPEWebProcess" || { echo "::error::no WPE web process"; exit 1; }
test -x "$T/lib/e2e/packages/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner" || { echo "::error::no scanner"; exit 1; }
head -n 3 "$T/bin/e2e" | grep -q '^#!/bin/sh' || { echo "::error::bin/e2e isn't the launcher"; exit 1; }
cat "$T/bin/e2e"
du -sh "$T" "$TAR" "$IMAGE"

run() {
    local name=$1
    shift
    VK_DRIVER_FILES=$(ls /usr/share/vulkan/icd.d/lvp_icd*.json | head -n 1) KOMPOZ_PLATFORM=x11 KOMPOZ_INFO=1 \
        KOMPOZ_E2E_CLIP=$WORK/clip.webm timeout 600 xvfb-run -a -s "-screen 0 1280x1024x24" "$@" \
        > "$WORK/$name.log" 2>&1 || true
    grep -E "kompoz: (e2e|info)" "$WORK/$name.log" || tail -n 60 "$WORK/$name.log"
    grep -q "kompoz: e2e: passed" "$WORK/$name.log" || { echo "::error::the $name's run failed"; tail -n 80 "$WORK/$name.log"; exit 1; }
    # (both libraries from the package's own folder)
    grep "kompoz: e2e: loaded libgstreamer-1.0.so" "$WORK/$name.log" | grep -q "/packages/gstreamer-core/lib/" \
        || { echo "::error::the $name's GStreamer isn't the package's"; exit 1; }
    grep "kompoz: e2e: loaded libWPEWebKit-2.0.so" "$WORK/$name.log" | grep -q "/packages/wpewebkit/lib/" \
        || { echo "::error::the $name's WPE WebKit isn't the package's"; exit 1; }
    echo "e2e: the $name ran with its packages"
}
run tar "$T/bin/e2e"
chmod +x "$IMAGE"
run appimage env APPIMAGE_EXTRACT_AND_RUN=1 "$IMAGE"
rm -rf "$WORK"
