# The recipes' shared helpers (sourced). Sources are fetched here, on CI only, each checked against its pinned
# SHA-256 before it is used.

set -euo pipefail

# fetch <url> <sha256> <file>: the file downloaded and checked; a mismatch fails and prints what it is.
fetch() {
    local url=$1 sha=$2 out=$3
    if [ ! -f "$out" ]; then
        curl -fL --retry 5 --retry-delay 5 -o "$out.part" "$url"
        mv "$out.part" "$out"
    fi
    local got
    got=$(sha256sum "$out" | cut -d' ' -f1)
    if [ "$got" != "$sha" ]; then
        echo "::error::$url: its SHA-256 is $got, the recipe pins ${sha:-nothing}"
        rm -f "$out"
        exit 1
    fi
}

# git_at <url> <tag> <commit> <dir>: a tag cloned with its submodules, checked to be the pinned commit.
git_at() {
    local url=$1 tag=$2 commit=$3 dir=$4
    git clone --depth 1 --branch "$tag" --recurse-submodules --shallow-submodules "$url" "$dir"
    local got
    got=$(git -C "$dir" rev-parse HEAD)
    if [ "$got" != "$commit" ]; then
        echo "::error::$url $tag is $got, the recipe pins $commit"
        exit 1
    fi
}

# tidy <package dir>: what a package doesn't ship (headers, pkg-config files, static and libtool archives, the
# development symlinks `libfoo.so`, documentation, translations).
tidy() {
    local d=$1
    rm -rf "$d/include" "$d/lib/pkgconfig" "$d/share/pkgconfig" "$d/share/aclocal" "$d/share/gir-1.0" \
        "$d/lib/girepository-1.0" "$d/share/man" "$d/share/doc" "$d/share/locale" "$d/share/gtk-doc" "$d/lib/cmake"
    find "$d" \( -name '*.a' -o -name '*.la' \) -delete
    find "$d/lib" -maxdepth 1 -type l -name '*.so' -delete 2>/dev/null || true
    find "$d" -depth -type d -empty -delete
}

# license <package dir> <name> <file>…: licence texts into share/licenses/<name>/.
license() {
    local d=$1 name=$2
    shift 2
    mkdir -p "$d/share/licenses/$name"
    for f in "$@"; do
        cp "$f" "$d/share/licenses/$name/"
    done
}

# The DLLs a PE file imports, lowercased.
imports() {
    ${OBJDUMP:-x86_64-w64-mingw32-objdump} -p "$1" | sed -n 's/^\s*DLL Name: //p' | tr 'A-Z' 'a-z'
}

# Fails where a DLL imports something that is neither Windows' nor beside it.
check_imports() {
    local dir=$1 bad=0
    for dll in "$dir"/*.dll; do
        echo "$(basename "$dll") imports: $(imports "$dll" | tr '\n' ' ')"
        for i in $(imports "$dll"); do
            case "$i" in
                api-ms-win-* | ext-ms-* | kernel32.dll | user32.dll | gdi32.dll | advapi32.dll | shell32.dll | \
                    ole32.dll | oleaut32.dll | ws2_32.dll | bcrypt.dll | crypt32.dll | secur32.dll | ntdll.dll | \
                    winmm.dll | version.dll | dwmapi.dll | uxtheme.dll | shlwapi.dll | setupapi.dll | cfgmgr32.dll | \
                    dxgi.dll | d3d11.dll | d3d12.dll | d3d9.dll | dxva2.dll | mfplat.dll | mf.dll | mfuuid.dll | \
                    avrt.dll | ksuser.dll | imm32.dll | comdlg32.dll | comctl32.dll | powrprof.dll | userenv.dll | \
                    iphlpapi.dll | dbghelp.dll | opengl32.dll | msvcrt.dll | ucrtbase.dll | normaliz.dll | \
                    mmdevapi.dll | propsys.dll | hid.dll | wldap32.dll | rpcrt4.dll | shcore.dll | dwrite.dll | \
                    d2d1.dll | gdiplus.dll | winhttp.dll | wininet.dll | mscoree.dll | psapi.dll | dcomp.dll | \
                    ncrypt.dll | usp10.dll | avicap32.dll | wsock32.dll | bcryptprimitives.dll | mfreadwrite.dll | \
                    winspool.drv | msimg32.dll | wtsapi32.dll | netapi32.dll) ;;
                *) if [ ! -f "$dir/$i" ] && ! ls "$dir" | grep -qix "$i"; then
                    echo "::error::$(basename "$dll") imports $i, neither Windows' nor shipped beside it"
                    bad=1
                fi ;;
            esac
        done
    done
    return $bad
}

# Where the recipes put their packages: $OUT/<target>/<name>/ (the store's layout), tarred for the assembling job.
OUT=${OUT:-$PWD/out}
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
