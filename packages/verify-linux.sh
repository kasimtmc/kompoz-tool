#!/bin/bash
# The Linux packages checked on another system than the one they were built on: installed from the repository
# folder with the tool (`kompoz packages install --repository`) into an empty store, then used from there —
# GStreamer's plugins load and a pipeline plays, libmpv plays a clip (a build without codecs' decoders decodes none
# of them: verify-decoders.sh), WPE WebKit loads a page (its helper processes found beside it).
#
#   verify-linux.sh <kompoz> <repository dir> <target triple> <package>…
#   verify-linux.sh --installed <store> <target triple> <package>…
#
# With --installed the packages are in <store> already (`KOMPOZ_PACKAGES_HOME=<store> kompoz packages install …`
# run outside): an emulated system's check (ARMv7, in an armhf container), which the tool built for the runner
# can't run in. The store keeps its path: mount it at the same one.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
if [ "$1" = --installed ]; then
    STORE=$(realpath "$2")
    TARGET=$3
    shift 3
    OWN_STORE=
else
    KOMPOZ=$(realpath "$1")
    REPO=$(realpath "$2")
    TARGET=$3
    shift 3
    STORE=$(mktemp -d)
    OWN_STORE=1
fi
[ $# -gt 0 ] || { echo "::error::verify-linux.sh: no packages named for $TARGET"; exit 1; }
export KOMPOZ_PACKAGES_HOME=$STORE XDG_CACHE_HOME=$STORE/cache
if [ -n "$OWN_STORE" ]; then
    "$KOMPOZ" packages install "$@" --target "$TARGET" --repository "$REPO" --yes
    "$KOMPOZ" packages list --target "$TARGET"
fi
S=$STORE/$TARGET
WORK=$(mktemp -d)
# (GStreamer's packages found as an app finds them: package/linux.rs's launcher, prebuilt.rs)
GST_PLUGIN_SYSTEM_PATH_1_0=
LD_LIBRARY_PATH=
for p in "$S"/gstreamer-*; do
    [ -d "$p" ] || continue
    GST_PLUGIN_SYSTEM_PATH_1_0+="${GST_PLUGIN_SYSTEM_PATH_1_0:+:}$p/lib/gstreamer-1.0"
    LD_LIBRARY_PATH+="${LD_LIBRARY_PATH:+:}$p/lib"
done
export GST_PLUGIN_SYSTEM_PATH_1_0 LD_LIBRARY_PATH
export GST_PLUGIN_SCANNER_1_0="$S/gstreamer-core/libexec/gstreamer-1.0/gst-plugin-scanner"
export GST_REGISTRY_1_0=$WORK/registry.bin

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
        libmpv | libmpv-no-*)
            gcc -o "$WORK/mpv-check" "$HERE/checks/mpv-check.c" -ldl
            python3 -c "import wave,sys; w=wave.open(sys.argv[1],'wb'); w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000); w.writeframes(bytes(48000*4)); w.close()" "$WORK/t.wav"
            "$WORK/mpv-check" "$S/$name/lib/libmpv.so.2" "$WORK/t.wav"
            # (a build without codecs' decoders, libmpv-no-<codec>-<codec>…: none of them decoded)
            if [ "$name" != libmpv ]; then
                IFS=- read -r -a left_out <<< "${name#libmpv-no-}"
                bash "$HERE/verify-decoders.sh" "$S/$name/lib" "${left_out[@]}"
            fi
            ;;
        gstreamer-libav)
            for e in avdec_h264 avdec_h265 avdec_aac h264parse tsdemux av1dec vp9dec opusdec; do
                "$S/gstreamer-core/bin/gst-inspect-1.0" --exists "$e" || { echo "::error::$e isn't there"; exit 1; }
            done
            echo "GStreamer: the web's decoders are there"
            ;;
        wpewebkit)
            gcc -o "$WORK/wpe-check" "$HERE/checks/wpe-check.c" $(pkg-config --cflags --libs gobject-2.0) -ldl
            # (WPE_TIMEOUT: an emulated system's is slower)
            timeout "${WPE_TIMEOUT:-300}" "$WORK/wpe-check" "$S/wpewebkit/lib/libWPEWebKit-2.0.so.1" media
            ;;
    esac
done
rm -rf "$WORK"
[ -z "$OWN_STORE" ] || rm -rf "$STORE"
