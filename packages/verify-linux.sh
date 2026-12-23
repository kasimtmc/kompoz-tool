#!/bin/bash
# The Linux packages checked on another system than the one they were built on: installed from the repository
# folder with the tool (`kompoz packages install --repository`) into an empty store, then used from there —
# GStreamer's plugins load and a pipeline plays, libmpv plays a clip, WPE WebKit loads a page (its helper processes
# found beside it).
#
#   verify-linux.sh <kompoz> <repository dir> <target triple> <package>…
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
KOMPOZ=$(realpath "$1")
REPO=$(realpath "$2")
TARGET=$3
shift 3
STORE=$(mktemp -d)
export KOMPOZ_PACKAGES_HOME=$STORE XDG_CACHE_HOME=$STORE/cache
"$KOMPOZ" packages install "$@" --target "$TARGET" --repository "$REPO" --yes
"$KOMPOZ" packages list --target "$TARGET"
S=$STORE/$TARGET
WORK=$(mktemp -d)

for name in "$@"; do
    echo "== $name"
    # nothing it needs is missing on this system
    find "$S/$name" -type f \( -name '*.so*' -o -perm -u+x \) -exec sh -c 'file -b "$1" | grep -q ELF' _ {} \; \
        -print | while read -r f; do
        if ldd "$f" 2>&1 | grep -q "not found"; then
            echo "::error::$f: $(ldd "$f" | grep 'not found' | tr '\n' ' ')"
            exit 1
        fi
    done
    case "$name" in
        gstreamer-good)
            export GST_PLUGIN_SYSTEM_PATH_1_0="$S/gstreamer-core/lib/gstreamer-1.0:$S/gstreamer-base/lib/gstreamer-1.0:$S/gstreamer-good/lib/gstreamer-1.0"
            export GST_PLUGIN_SCANNER_1_0="$S/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner"
            export GST_REGISTRY_1_0=$WORK/registry.bin
            export LD_LIBRARY_PATH="$S/gstreamer-core/lib:$S/gstreamer-base/lib:$S/gstreamer-good/lib"
            "$S/gstreamer-core/bin/gst-inspect-1.0" | tail -n 1
            for e in playbin3 appsink audioconvert scaletempo videoflip qtdemux matroskademux hlsdemux2 dashdemux2 \
                souphttpsrc autoaudiosink pulsesink; do
                "$S/gstreamer-core/bin/gst-inspect-1.0" --exists "$e" || { echo "::error::$e isn't there"; exit 1; }
            done
            "$S/gstreamer-core/bin/gst-launch-1.0" -q videotestsrc num-buffers=30 ! videoconvert ! matroskamux ! \
                filesink location="$WORK/t.mkv"
            "$S/gstreamer-core/bin/gst-launch-1.0" -q playbin3 uri="file://$WORK/t.mkv" video-sink=fakesink \
                audio-sink=fakesink
            echo "GStreamer: playbin3 played a Matroska file from the store"
            ;;
        libmpv)
            gcc -o "$WORK/mpv-check" "$HERE/checks/mpv-check.c" -ldl
            python3 -c "import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(bytes(48000*4)); w.close()" "$WORK/t.wav"
            "$WORK/mpv-check" "$S/libmpv/lib/libmpv.so.2" "$WORK/t.wav"
            ;;
        wpewebkit)
            gcc -o "$WORK/wpe-check" "$HERE/checks/wpe-check.c" $(pkg-config --cflags --libs gobject-2.0) -ldl
            timeout 300 "$WORK/wpe-check" "$S/wpewebkit/lib/libWPEWebKit-2.0.so.1"
            ;;
    esac
done
rm -rf "$STORE" "$WORK"
