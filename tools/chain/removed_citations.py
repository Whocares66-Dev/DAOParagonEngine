"""Exe addresses a patch takes out of crates/ and native/ and doesn't cite again. A porter who deletes a citation to quiet
the readings check shows up here.

removed_citations.py <patch> [--tree DIR]. An address on a removed line is REMOVED only when both are true:
- it is gone from the head version of that file (DIR/<path>, DIR the worktree whose files are head, "." by default), so
  a line still citing it, unchanged, keeps it;
- it is on no added line anywhere in the patch, so a fn moved to another file in the same patch keeps it.
Still a patch-plus-one-file check: only the files the patch removes lines from are read, never the whole tree.
Exit 1 on any."""
import os
import re
import sys

ADDR = re.compile(r"0x00[4-9A-Fa-f][0-9A-Fa-f]{5}")


def removed_citations(patch_lines, tree="."):
    """[(address, path)] of the citations the patch takes out for good."""
    removed, added = {}, set()
    path = None
    for line in patch_lines:
        if line.startswith("+++ "):
            path = line[6:].strip() if line.startswith("+++ b/") else None
            continue
        if line.startswith("--- "):
            continue
        if not path or not path.startswith(("crates/", "native/")):
            continue
        if line.startswith("-"):
            for a in ADDR.findall(line):
                removed.setdefault(a.upper(), path)
        elif line.startswith("+"):
            added |= {a.upper() for a in ADDR.findall(line)}
    heads = {}

    def in_head(addr, path):
        if path not in heads:
            full = os.path.join(tree, path)
            text = open(full, encoding="utf-8", errors="replace").read() if os.path.exists(full) else ""
            heads[path] = {a.upper() for a in ADDR.findall(text)}
        return addr in heads[path]

    return sorted((a, p) for a, p in removed.items() if a not in added and not in_head(a, p))


def main():
    args = sys.argv[1:]
    tree = "."
    if "--tree" in args:
        i = args.index("--tree")
        tree = args[i + 1]
        del args[i:i + 2]
    with open(args[0], encoding="utf-8", errors="replace") as f:
        gone = removed_citations(f, tree)
    for a, p in gone:
        print("REMOVED %s (%s): a citation taken out and not given again" % (a, p))
    sys.exit(1 if gone else 0)


if __name__ == "__main__":
    main()
