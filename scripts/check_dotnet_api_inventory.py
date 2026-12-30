#!/usr/bin/env python3
"""Check the binding inventory against rustdoc JSON for the embedded crate."""

import argparse
import csv
import json
from pathlib import Path


def public_surface(document):
    index = document["index"]
    symbols = {}

    def visit(item_id, prefix, name=None, hidden=False):
        item = index[str(item_id)]
        kind, data = next(iter(item["inner"].items()))
        hidden = hidden or {"other": "#[doc(hidden)]"} in item["attrs"]
        if kind == "use":
            visit(data["id"], prefix, data["name"], hidden)
            return
        name = name or item["name"]
        if name is None:
            return

        path = f"{prefix}::{name}"
        status = "deprecated" if item["deprecation"] else "planned"
        if hidden:
            status = "hidden"
        symbols[path] = kind, status
        if status == "hidden":
            return

        children = []
        if kind == "module":
            children = data["items"]
        elif kind == "trait":
            children = data["items"]
        elif kind == "enum":
            children = data["variants"]
        elif kind in ("struct", "variant"):
            shape = data["kind"]
            if isinstance(shape, dict):
                children = shape.get("plain", shape.get("struct", {})).get("fields", [])
        if kind in ("struct", "enum"):
            for impl_id in data["impls"]:
                implementation = index[str(impl_id)]["inner"]["impl"]
                if implementation["trait"] is None:
                    children = [*children, *implementation["items"]]
        for child_id in children:
            child = index[str(child_id)]
            if child["visibility"] == "public" or kind in ("trait", "enum", "variant"):
                visit(child_id, path)

    for item_id in index[str(document["root"])]["inner"]["module"]["items"]:
        visit(item_id, "ermya_graph")
    return symbols


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rustdoc", type=Path)
    parser.add_argument("inventory", type=Path)
    parser.add_argument("--all-features", action="store_true")
    parser.add_argument("--require-verified", action="store_true",
                        help="fail if any in-scope inventory row lacks verified evidence")
    args = parser.parse_args()
    symbols = public_surface(json.loads(args.rustdoc.read_text()))
    with args.inventory.open(newline="") as inventory:
        rows = list(csv.DictReader(inventory, delimiter="\t"))
    active = [
        row for row in rows
        if args.all_features or row["configuration"] == "default"
    ]
    paths = [row["rust"] for row in active]
    missing = sorted(symbols.keys() - set(paths))
    stale = sorted(set(paths) - symbols.keys())
    if missing or stale or len(paths) != len(set(paths)):
        raise SystemExit(f"Missing: {missing}\nStale: {stale}\nDuplicates: {len(paths) - len(set(paths))}")
    for row in active:
        path = row["rust"]
        kind, rust_status = symbols[path]
        status = row["status"]
        if row["kind"] != kind:
            raise SystemExit(f"Wrong kind for {path}: expected {kind}, found {row['kind']}")
        allowed = {"planned", "implemented", "verified"}
        if rust_status == "hidden":
            allowed = {"hidden"}
        elif rust_status == "deprecated":
            allowed.add("deprecated")
        if status not in allowed:
            raise SystemExit(f"Invalid inventory status {status} for {path} (rustdoc: {rust_status})")
        if status != "hidden" and not (row["csharp"].strip() and row["acceptance"].strip()):
            raise SystemExit(f"Missing C# mapping or acceptance criterion for {path}")
    pending = [row["rust"] for row in active if row["status"] not in ("verified", "hidden")]
    print(f"Catalogued {len(paths)} Rust API paths. {len(pending)} lack verified binding evidence.")
    if args.require_verified and pending:
        raise SystemExit("Unverified binding evidence: " + ", ".join(pending[:20]))


if __name__ == "__main__":
    main()
