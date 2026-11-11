"""Gate check: a core test goes in its subsystem's own file under crates/core/tests/, not a new file named for the batch
that wrote it (paragon-agent, 2026-11-11: "tests go in the subsystem's own file ... not a batch-named file like
script_sweep_s2c.rs"; reviewed by the overseer).

Judges only NEW files directly under crates/core/tests/ (the batch-named ones already there are folded into their
subsystems after porting, with the other file moves). A new file's stem must name a module of crates/core/src at the
commit's head: a file `<stem>.rs` or a folder `<stem>/`, so a new subsystem adding src/foo.rs and tests/foo.rs together
passes. A module whose tests live in a file of another name (TEST_HOMES) sends them there both ways: a new tests/vm.rs is
refused while vm's tests have a home in scripts.rs.

Usage: check_test_files.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees. Exit 1 on a miss."""
import subprocess
import sys

TESTS = "crates/core/tests/"
SRC = "crates/core/src/"

# Modules whose tests live in a file of another name: module (crates/core/src/<module>) -> its tests' file stem.
# The one place to change when a home is renamed (scripts.rs -> vm.rs makes this entry go).
TEST_HOMES = {"vm": "scripts"}


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, check=True).stdout


def new_test_files(repo, base, head):
    """The .rs files directly under crates/core/tests/ at head that aren't at base."""
    def files(rev):
        out = git(repo, "ls-tree", "--name-only", rev, TESTS)
        return {p for p in out.split() if p.endswith(".rs") and "/" not in p[len(TESTS):]}

    return sorted(files(head) - files(base))


def src_modules(repo, head):
    """The module names crates/core/src has at head: its files' stems and its folders."""
    out = git(repo, "ls-tree", head, SRC)
    mods = set()
    for line in out.splitlines():
        kind, path = line.split()[1], line.split("\t", 1)[1]
        name = path[len(SRC):]
        mods.add(name[:-3] if kind == "blob" and name.endswith(".rs") else name)
    return mods


def check(repo, base, head):
    mods = src_modules(repo, head)
    misses = []
    for path in new_test_files(repo, base, head):
        stem = path[len(TESTS):-3]
        if stem in TEST_HOMES:
            misses.append("TESTFILE %s: tests for %s%s go in %s%s.rs" % (path, SRC, stem, TESTS, TEST_HOMES[stem]))
        elif stem not in mods and stem not in TEST_HOMES.values():
            misses.append("TESTFILE %s: no module %s%s at head; tests for crates/core/src/<module> go in "
                          "%s<module>.rs, the subsystem's own file" % (path, SRC, stem, TESTS))
    return misses


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    misses = check(repo, base, head)
    print("test files check: %d new test files not named for a core module" % len(misses))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(misses) + ("\n" if misses else ""))
    for s in misses[:40]:
        print(" ", s)
    sys.exit(1 if misses else 0)


if __name__ == "__main__":
    main()
