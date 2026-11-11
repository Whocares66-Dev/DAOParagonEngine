"""Gate check: a new engine rule goes on the type it is about, not on `Functions` or `World` (the user, 2026-11-11: "how is
the code this badly organized? A fucking intern would know not to churn out this"; "Isn't the struct the implicit first
argument? What the hell would we even pass").

`Functions` is one script run's context (the world, the log, the event, the scripts, the tables): its methods are the
script commands. `World` holds the objects. An engine rule's receiver is what the rule is about (a creature's equipment,
the backpack's item list), taking as arguments only what it reads. So a fn a commit adds inside `impl Functions` or
`impl World` (a name the file's base version has no `fn` of; test code excluded) must be a script command: its `///`
doc names one (a `ForScript_` function, or "script command N"). Anything else is listed.

Usage: check_receivers.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees. Exit 1 on a miss;
the --list file gets `RECEIVER <file>:<line> <fn> in impl <Type>` per miss."""
import os
import re
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import check_names as cn  # noqa: E402
import check_readings as cr  # noqa: E402

GOD_TYPES = ("Functions", "World")
SCRIPT_COMMAND = re.compile(r"ForScript_\w+|script command\s+\d+", re.I)


def check(repo, base, head):
    misses, cache = [], {}
    for path, n, text in cr.added_lines(repo, base, head, ["crates"]):
        if not path.endswith(".rs") or cr.is_test_path(path):
            continue
        m = cr.FN.match(text)
        if not m:
            continue
        if path not in cache:
            lines = cr.read_file(repo, head, path)
            try:
                old = cr.read_file(repo, base, path)
            except Exception:  # a new file
                old = []
            old_fns = {f.group(2) for f in map(cr.FN.match, old) if f}
            new_fns = {f.group(2) for f in map(cr.FN.match, lines) if f}
            # a rename: as many new names as old ones the file lost are the old fns renamed, not new rules
            cache[path] = (lines, cr.test_lines(lines), old_fns, [len(old_fns - new_fns)])
        lines, tests, old_fns, renames = cache[path]
        name = m.group(2)
        if n - 1 >= len(lines) or (n - 1) in tests or name in old_fns:
            continue
        if renames[0] > 0:
            renames[0] -= 1
            continue
        cls = cn.impl_class(lines, n - 1)
        if cls not in GOD_TYPES:
            continue
        if SCRIPT_COMMAND.search(cn.doc_text(lines, n - 1)):
            continue
        misses.append("RECEIVER %s:%d %s in impl %s: an engine rule goes on the type it is about" % (path, n, name, cls))
    return misses


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    misses = check(repo, base, head)
    print("receivers check: %d new fns on Functions or World that are not script commands" % len(misses))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(misses) + ("\n" if misses else ""))
    for s in misses[:40]:
        print(" ", s)
    sys.exit(1 if misses else 0)


if __name__ == "__main__":
    main()
