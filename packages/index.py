#!/usr/bin/env python3
"""The repository's index.json (format 1, crates/kompoz-tool-core/src/repository.rs) from packages.json (each
package's version, revision, summary, licence, libraries, dependencies) and the archives' entries `kompoz packages
archive` printed (one JSON object a line, with the package's name added), merged into an existing index where one is
given (its packages that aren't rebuilt here are kept as they are).

  index.py <packages.json> <entries.jsonl> [--merge <index.json>] [--partial] > index.json
"""

import json
import sys


def main():
    args = sys.argv[1:]
    merge = None
    partial = "--partial" in args
    if partial:
        args.remove("--partial")
    if "--merge" in args:
        i = args.index("--merge")
        merge = args[i + 1]
        del args[i : i + 2]
    meta_path, entries_path = args
    meta = json.load(open(meta_path))
    entries = [json.loads(line) for line in open(entries_path) if line.strip()]
    packages = []
    for p in meta["packages"]:
        archives = sorted(
            ({k: e[k] for k in ("target", "file", "size", "sha256")} for e in entries if e["name"] == p["name"]),
            key=lambda a: a["target"],
        )
        want = set(p["targets"])
        got = {a["target"] for a in archives}
        if want != got:
            message = f"index: {p['name']}: archives for {sorted(got)}, packages.json says {sorted(want)}"
            if not partial:
                sys.exit(message)
            print(message + " (--partial)", file=sys.stderr)
            if not archives:
                continue
        packages.append(
            {
                "name": p["name"],
                "version": p["version"],
                "revision": p["revision"],
                "summary": p["summary"],
                "license": p["license"],
                "libraries": p["libraries"],
                "depends": p["depends"],
                "archives": archives,
            }
        )
    if merge:
        old = json.load(open(merge))
        if old.get("format") != 1:
            sys.exit("index: the index merged into isn't format 1")
        ours = {p["name"] for p in packages}
        packages = [p for p in old["packages"] if p["name"] not in ours] + packages
    names = {p["name"] for p in packages}
    for p in packages:
        for d in p["depends"]:
            if d not in names:
                sys.exit(f"index: {p['name']} depends on {d}, which isn't there")
    json.dump({"format": 1, "packages": packages}, sys.stdout, indent=1, ensure_ascii=False)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
