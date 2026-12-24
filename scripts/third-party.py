#!/usr/bin/env python3
"""Prints the licenses of the crates that are part of the crustty binary for a target.

usage: scripts/third-party.py <target>   (such as x86_64-unknown-linux-gnu)
"""
import json
import os
import subprocess
import sys

NAMES = ("LICEN", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE", "ACKNOWLEDG")


def cargo(*args):
    return subprocess.run(["cargo", *args, "--locked"], check=True, stdout=subprocess.PIPE, text=True).stdout


def texts(folder):
    for name in sorted(os.listdir(folder)):
        path = os.path.join(folder, name)
        if name.upper().startswith(NAMES):
            if os.path.isdir(path):
                yield from (t for f in sorted(os.listdir(path)) for t in [read(os.path.join(path, f))])
            else:
                yield read(path)


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().replace("\r\n", "\n").strip()


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__.strip())
    packages = {(p["name"], p["version"]): p for p in json.loads(cargo("metadata", "--format-version", "1"))["packages"]}
    tree = cargo("tree", "-e", "normal,no-proc-macro", "--target", sys.argv[1], "--prefix", "none", "-f", "{p}")
    used = sorted({(w[0], w[1][1:]) for w in (line.split() for line in tree.splitlines()) if len(w) > 1})
    where = {}
    print("CRusTTY is built with these crates. The text of each license is below the list.\n")
    for key in used:
        p = packages[key]
        if p["source"] is None:
            continue
        name = f"{key[0]} {key[1]}"
        license = p["license"] or f"see {p['license_file']}"
        # the address is where the source code is, which the MPL asks for
        print(f"- {name}: {license}, https://crates.io/crates/{key[0]}/{key[1]}")
        found = list(texts(os.path.dirname(p["manifest_path"])))
        if not found:
            found = [f"The crate comes without a license text. Its authors: {', '.join(p['authors']) or 'see its page'}.\nIt is under {license}, whose text is with the other crates."]
        for text in found:
            where.setdefault(text, []).append(name)
    for text, names in where.items():
        print("\n" + "=" * 78 + "\n" + ", ".join(names) + "\n" + "-" * 78 + "\n" + text)


main()
