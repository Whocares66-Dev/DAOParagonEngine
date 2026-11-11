"""Exe addresses a patch removes from crates/ and native/ without citing them again anywhere in the patch's added lines.
A porter who deletes a citation to quiet the readings check shows up here. removed_citations.py <patch>; exit 1 on any."""
import re
import sys

ADDR = re.compile(r"0x00[4-9A-Fa-f][0-9A-Fa-f]{5}")
removed, added = {}, set()
path = None
for line in open(sys.argv[1], encoding="utf-8", errors="replace"):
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
gone = sorted(a for a in removed if a not in added)
for a in gone:
    print("REMOVED %s (%s): a citation taken out and not given again" % (a, removed[a]))
sys.exit(1 if gone else 0)
