#!/usr/bin/env python3
"""A Linux package's folder made self-contained, as the repository's spec says (crates/kompoz-tool-core/src/
repository.rs): every shared library its programs and libraries need that the system doesn't give (`SYSTEM`, the
tool's own list in package/libraries.rs and GLib, zlib, the C++ runtime) copied into its `lib/` under its soname,
each ELF file's RUNPATH set relative to itself (`$ORIGIN/…`) to its package's `lib/` and to the `lib/` of each
package it depends on (siblings in the store: `<target>/<name>/`), stripped, and checked: nothing it needs left
unresolved, no absolute RUNPATH left.

The libraries copied are listed in `share/licenses/<name>/THIRD-PARTY.txt` with the Debian package each comes from,
whose copyright file (and the common licence texts it points to) is copied beside it.

  bundle.py --store <dir> --name <package> [--depends <package>]… --search <dir>… [--strip <strip>]
            [--readelf <readelf>] [--from-recipe <soname prefix>=<what>]…
"""

import argparse
import os
import re
import shutil
import subprocess
import sys

# Left to the system (as kompoz-tool's package/libraries.rs: glibc and the toolchain's runtime, the GPU and the
# display, sound servers, fonts, D-Bus, systemd, the crypto services), and what every desktop has: GLib, zlib, the
# C++ runtime.
SYSTEM = [
    "ld-linux", "libc.so", "libm.so", "libdl.so", "libpthread.so", "librt.so", "libresolv.so", "libutil.so",
    "libanl.so", "libnsl.so", "libBrokenLocale.so", "libmvec.so", "libgcc_s.so", "libstdc++.so",
    "libGL.so", "libGLX", "libGLdispatch.so", "libOpenGL.so", "libEGL", "libGLES", "libgbm.so", "libdrm",
    "libvulkan.so", "libX", "libxcb", "libxkbcommon", "libxshmfence.so", "libwayland-", "libva.so", "libva-",
    "libvdpau.so",
    "libasound.so", "libpulse", "libpipewire", "libjack",
    "libfontconfig.so", "libfreetype.so", "libharfbuzz.so", "libexpat.so", "libdbus-1.so", "libsystemd.so",
    "libudev.so", "libcap.so", "libgpg-error.so", "libcom_err.so",
    "libglib-2.0.so", "libgobject-2.0.so", "libgio-2.0.so", "libgmodule-2.0.so", "libgthread-2.0.so",
    "libz.so.1",
]


def is_system(soname):
    return any(soname.startswith(s) for s in SYSTEM)


def is_elf(path):
    if os.path.islink(path) or not os.path.isfile(path):
        return False
    with open(path, "rb") as f:
        return f.read(4) == b"\x7fELF"


def elf_files(root):
    out = []
    for d, _, files in os.walk(root):
        for f in files:
            p = os.path.join(d, f)
            if is_elf(p):
                out.append(p)
    return sorted(out)


def dynamic(readelf, path):
    """(NEEDED sonames, RPATH/RUNPATH values) of an ELF file."""
    text = subprocess.run(
        [readelf, "-d", "-W", path], capture_output=True, text=True, check=True, env={**os.environ, "LC_ALL": "C"}
    ).stdout
    needed = re.findall(r"\(NEEDED\)\s+Shared library: \[([^\]]+)\]", text)
    paths = re.findall(r"\((?:RPATH|RUNPATH)\)\s+Library (?:rpath|runpath): \[([^\]]*)\]", text)
    return needed, paths


def names_in(lib):
    names = set()
    if os.path.isdir(lib):
        for f in os.listdir(lib):
            names.add(f)
    return names


def debian_package(path, root="/"):
    root = root.rstrip("/")
    candidates = []
    for p in (path, os.path.realpath(path)):
        if root and p.startswith(root):
            p = p[len(root):]
        # (a merged /usr: dpkg knows a library by the path its package installed, /lib/… or /usr/lib/…)
        candidates += [p, p[4:] if p.startswith("/usr/lib/") else "/usr" + p if p.startswith("/lib/") else p]
    for p in candidates:
        r = subprocess.run(["dpkg", f"--root={root or '/'}", "-S", p], capture_output=True, text=True)
        if r.returncode == 0 and r.stdout:
            return r.stdout.split(":")[0].split(",")[0].strip()
    return None


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--store", required=True)
    a.add_argument("--name", required=True)
    a.add_argument("--depends", action="append", default=[])
    a.add_argument("--search", action="append", default=[])
    a.add_argument("--root", default="/")
    a.add_argument("--strip", default="strip")
    a.add_argument("--readelf", default="readelf")
    a.add_argument("--from-recipe", action="append", default=[])
    a.add_argument("--extra", action="append", default=[], help="a library loaded at run time by name (dlopen)")
    o = a.parse_args()

    root = os.path.join(o.store, o.name)
    lib = os.path.join(root, "lib")
    os.makedirs(lib, exist_ok=True)
    dep_libs = [os.path.join(o.store, d, "lib") for d in o.depends]
    for d in dep_libs:
        if not os.path.isdir(d):
            sys.exit(f"bundle: {d}: the package depended on isn't there")
    provided = set(names_in(lib))
    for d in dep_libs:
        provided |= names_in(d)
    from_recipe = [tuple(x.split("=", 1)) for x in o.from_recipe]

    bundled = []  # (soname, source, debian package or None)
    todo = elf_files(root)
    seen = set()
    first = True
    while todo or first:
        if first:
            # (the libraries named with --extra: loaded by name at run time, so no file names them)
            first, needed, f = False, list(o.extra), root
        else:
            f = todo.pop()
            if f in seen:
                continue
            seen.add(f)
            needed, _ = dynamic(o.readelf, f)
        for soname in needed:
            if soname in provided or is_system(soname):
                continue
            dirs = [o.root.rstrip("/") + d if d.startswith(("/usr", "/lib")) else d for d in o.search]
            source = next((os.path.join(d, soname) for d in dirs if os.path.exists(os.path.join(d, soname))), None)
            if source is None:
                sys.exit(f"bundle: {os.path.relpath(f, root)} needs {soname}, found nowhere ({', '.join(o.search)})")
            dest = os.path.join(lib, soname)
            shutil.copyfile(os.path.realpath(source), dest)
            os.chmod(dest, 0o755)
            provided.add(soname)
            bundled.append((soname, os.path.realpath(source), debian_package(source, o.root)))
            todo.append(dest)

    # RUNPATHs relative to each file; stripped.
    for f in elf_files(root):
        here = os.path.dirname(f)
        dirs = []
        for target in [lib] + dep_libs:
            rel = os.path.relpath(target, here)
            dirs.append("$ORIGIN" if rel == "." else f"$ORIGIN/{rel}")
        subprocess.run([o.strip, "--strip-unneeded", f], check=True)
        subprocess.run(["patchelf", "--set-rpath", ":".join(dirs), f], check=True)

    # Checked: everything needed is here, in a package depended on, or the system's; no absolute paths.
    problems = []
    for f in elf_files(root):
        needed, paths = dynamic(o.readelf, f)
        for p in ":".join(paths).split(":"):
            if p and not p.startswith("$ORIGIN"):
                problems.append(f"{os.path.relpath(f, root)}: RUNPATH {p}")
        for soname in needed:
            if soname not in provided and not is_system(soname):
                problems.append(f"{os.path.relpath(f, root)}: {soname} unresolved")
    if problems:
        sys.exit("bundle: " + "\n  ".join(problems))

    # The copied libraries' licences.
    licenses = os.path.join(root, "share", "licenses", o.name)
    os.makedirs(licenses, exist_ok=True)
    lines = []
    common = set()
    for soname, source, pkg in sorted(bundled):
        what = next((w.replace("\\t", "\t") for prefix, w in from_recipe if soname.startswith(prefix)), None)
        if what:
            lines.append(f"{soname}\t{what}")
            continue
        if pkg is None:
            sys.exit(f"bundle: {soname} ({source}): no Debian package owns it, and no --from-recipe names it")
        doc = f"{o.root.rstrip('/')}/usr/share/doc/{pkg.split(':')[0]}/copyright"
        version = subprocess.run(
            ["dpkg-query", f"--root={o.root}", "-W", "-f=${Version}", pkg], capture_output=True, text=True
        ).stdout
        lines.append(f"{soname}\tDebian 12 package {pkg} {version}\tthird-party/{pkg.split(':')[0]}.copyright")
        os.makedirs(os.path.join(licenses, "third-party"), exist_ok=True)
        if os.path.exists(doc):
            shutil.copyfile(doc, os.path.join(licenses, "third-party", f"{pkg.split(':')[0]}.copyright"))
            with open(doc, errors="replace") as fh:
                common |= set(re.findall(r"/usr/share/common-licenses/([A-Za-z0-9.+_-]+)", fh.read()))
        else:
            sys.exit(f"bundle: {doc}: missing")
    for c in sorted(common):
        src = f"/usr/share/common-licenses/{c}"
        if os.path.isfile(src):
            os.makedirs(os.path.join(licenses, "third-party", "common-licenses"), exist_ok=True)
            shutil.copyfile(src, os.path.join(licenses, "third-party", "common-licenses", c))
    if lines:
        with open(os.path.join(licenses, "THIRD-PARTY.txt"), "w") as fh:
            fh.write(f"Libraries {o.name} carries beside its own (soname, where it comes from, its licence file):\n\n")
            fh.write("\n".join(lines) + "\n")
    for soname, source, pkg in sorted(bundled):
        print(f"bundle: {o.name}: {soname} <- {source} ({pkg or 'recipe'})")


if __name__ == "__main__":
    main()
