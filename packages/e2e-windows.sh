#!/bin/bash
# The Windows packages end to end, on a Windows runner (Git's bash): a new KompozR app with the mpv library
# (`kompoz add mpv`, which installs libmpv from the repository folder into an empty store), lavapipe and the Vulkan
# loader installed with `kompoz packages install`; `kompoz package windows --check` then ships the three from the
# store (with their licence files) and runs the program from its zip headless on the shipped lavapipe.
#
#   e2e-windows.sh <kompoz.exe> <repository dir> <KompozR checkout> <target triple>
set -euo pipefail
# (Windows' own paths, D:/…, for the tool: Git's bash gives /d/…)
win() { cygpath -m "$(realpath "$1")"; }
KOMPOZ=$(win "$1")
REPO=$(win "$2")
KOMPOZR=$(win "$3")
TARGET=$4
WORK=$(win "$(mktemp -d)")
export KOMPOZ_PACKAGES_HOME=$WORK/store
APP=$WORK/apps/w2e

"$KOMPOZ" new w2e --rust --path "$WORK/apps" --id dev.kompozr.w2e --framework "path:$KOMPOZR"
# (the program ships libmpv though it doesn't play: the manifest says it plays with it)
sed -i 's/^\[package.metadata.kompoz\]$/[package.metadata.kompoz]\nmpv = true/' "$APP/Cargo.toml"
"$KOMPOZ" add mpv --manifest-path "$APP/Cargo.toml" --target "$TARGET" --repository "$REPO" --yes
"$KOMPOZ" packages install lavapipe vulkan-loader --target "$TARGET" --repository "$REPO" --yes
"$KOMPOZ" packages list --target "$TARGET"
"$KOMPOZ" package windows --manifest-path "$APP/Cargo.toml" --target "$TARGET" --out "$WORK/out" --check

D=$(ls -d "$WORK"/out/w2e-windows/w2e-*)
ls -R "$D" | head -n 80
for f in w2e.exe vulkan_lvp.dll lvp_icd.x86_64.json vulkan-1.dll libmpv-2.dll; do
    test -f "$D/$f" || { echo "::error::the folder hasn't $f"; exit 1; }
done
# (the same files as the packages': taken from the store)
S=$KOMPOZ_PACKAGES_HOME/$TARGET
cmp "$D/vulkan_lvp.dll" "$S/lavapipe/bin/vulkan_lvp.dll"
cmp "$D/vulkan-1.dll" "$S/vulkan-loader/bin/vulkan-1.dll"
cmp "$D/libmpv-2.dll" "$S/libmpv/bin/libmpv-2.dll"
grep -rl "LGPL" "$D/licenses/mpv" >/dev/null || { echo "::error::libmpv's licence texts aren't shipped"; exit 1; }
test -n "$(ls "$D/licenses/lavapipe/package" 2>/dev/null)" || { echo "::error::lavapipe's licence files aren't shipped"; exit 1; }
test -n "$(ls "$D/licenses/vulkan-loader/package" 2>/dev/null)" || { echo "::error::the loader's licence files aren't shipped"; exit 1; }
sed -n '1,60p' "$D/NOTICE.txt"
echo "e2e: the Windows folder has the store's lavapipe, Vulkan loader and libmpv, and its program ran"
rm -rf "$WORK"
