#!/bin/bash
# The repository made of the recipes' packages: each `<stage>/<target>/<name>/` archived with the tool's own
# `kompoz packages archive` (its kompoz-package.json written at its top), the index written from packages.json and
# the archives' entries, each archive installed back with `kompoz packages install --repository` into an empty
# store, the Windows DLLs' imports checked.
#
#   assemble.sh <kompoz> <stage dir> <out dir> [--partial]
. "$(dirname "$0")/lib.sh"

KOMPOZ=$(realpath "$1")
STAGE=$(realpath "$2")
DIST=$3
PARTIAL=${4:-}
mkdir -p "$DIST"
DIST=$(realpath "$DIST")
: > "$DIST.entries.jsonl"

meta() { python3 -c "import json,sys; p=[p for p in json.load(open(sys.argv[1]))['packages'] if p['name']==sys.argv[2]][0]; t=sys.argv[3]; print(p.get('license_by_target',{}).get(t,p['license']) if sys.argv[4]=='license' else p[sys.argv[4]])" "$HERE/packages.json" "$@"; }

for target_dir in "$STAGE"/*/; do
    target=$(basename "$target_dir")
    for pkg in "$target_dir"*/; do
        name=$(basename "$pkg")
        version=$(meta "$name" "$target" version)
        revision=$(meta "$name" "$target" revision)
        license=$(meta "$name" "$target" license)
        [ -d "$pkg/share/licenses/$name" ] || { echo "::error::$name ($target): no share/licenses/$name"; exit 1; }
        if [[ "$target" == *-windows-* ]]; then
            check_imports "$pkg/bin"
        fi
        "$KOMPOZ" packages archive "$pkg" --name "$name" --version "$version" --revision "$revision" \
            --license "$license" --target "$target" --out "$DIST" |
            python3 -c "import json,sys; e=json.loads(sys.stdin.read()); e['name']=sys.argv[1]; print(json.dumps(e))" "$name" \
            >> "$DIST.entries.jsonl"
        tail -n 1 "$DIST.entries.jsonl"
    done
done

python3 "$HERE/index.py" "$HERE/packages.json" "$DIST.entries.jsonl" ${PARTIAL:+--partial} > "$DIST/index.json"
cat "$DIST/index.json"

# Each target's packages installed back from the folder, as a user's `kompoz packages install --repository` does.
for target_dir in "$STAGE"/*/; do
    target=$(basename "$target_dir")
    names=$(ls "$target_dir")
    store=$(mktemp -d)
    KOMPOZ_PACKAGES_HOME=$store XDG_CACHE_HOME=$store/cache "$KOMPOZ" packages install $names --target "$target" \
        --repository "$DIST" --yes
    KOMPOZ_PACKAGES_HOME=$store "$KOMPOZ" packages list --target "$target"
    rm -rf "$store"
done
