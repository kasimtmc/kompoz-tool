#!/bin/bash
# A libmpv package's FFmpeg checked to have no decoder and no encoder of the codecs named (libmpv-linux.sh's
# --codecs-left-out): its libavcodec has no `ff_<codec>_decoder`, `ff_<codec>_<…>_decoder`, `ff_<codec>_encoder` or
# `ff_<codec>_<…>_encoder` symbol (its dynamic ones, and its symbol table where it is left unstripped), and loaded,
# it neither decodes nor encodes them (checks/codecs-check.c: avcodec_find_decoder and avcodec_find_encoder of each
# codec's id null, no decoder or encoder of that id among all it has).
#
#   verify-codecs.sh <the package's lib dir> <codec>…
#
# Run by libmpv-linux.sh on its own build and by verify-linux.sh on the package installed elsewhere; the kompoz tool
# checks the same of what it ships (package/libraries.rs's codecs_left_out).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
LIB=$1
shift
[ $# -gt 0 ] || { echo "::error::verify-codecs.sh: no codecs named"; exit 1; }
# (its soname: the shortest name)
avcodec=$(find "$LIB" -maxdepth 1 -name 'libavcodec.so.*' | awk '{print length, $0}' | sort -n | head -n 1 | cut -d' ' -f2-)
[ -n "$avcodec" ] || { echo "::error::$LIB: no libavcodec.so.*"; exit 1; }
symbols=$( (nm -D --defined-only "$avcodec"; nm --defined-only "$avcodec" 2>/dev/null || true) | awk '{print $NF}')
for c in "$@"; do
    if grep -E "^ff_${c}(_[a-z0-9_]+)?_(decoder|encoder)$" <<< "$symbols"; then
        echo "::error::$avcodec has a decoder or encoder of $c (above)"
        exit 1
    fi
done
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
gcc -o "$WORK/codecs-check" "$HERE/checks/codecs-check.c" -ldl
if ! "$WORK/codecs-check" "$avcodec" "$@"; then
    echo "::error::$avcodec decodes or encodes what it should leave out: $*"
    exit 1
fi
echo "$(basename "$avcodec"): no decoder or encoder of $*"
