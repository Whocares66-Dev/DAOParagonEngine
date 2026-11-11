"""Gate check: a port's tests are unit tests in the source file it changes, in that file's `#[cfg(test)] mod tests`, the
Rust convention (the Rust Book, 11.3: unit tests in each file with the code they test; integration tests in tests/
through the public API). The user, 2026-11-11: "Why aren't we following the fucking conventions".

So a port adds no file under crates/core/tests/: the integration tests there stay as they are, and a new one is refused
(a batch's tests go in the source file the batch changed).

Usage: check_test_files.py <git dir> <base> <head> [--list out.txt]. base and head are revs or trees. Exit 1 on a miss."""
import subprocess
import sys

TESTS = "crates/core/tests/"


def git(repo, *args):
    return subprocess.run(["git", "-C", repo, *args], capture_output=True, text=True, check=True).stdout


def test_files(repo, rev):
    """The .rs files under crates/core/tests/ at rev."""
    out = git(repo, "ls-tree", "-r", "--name-only", rev, TESTS)
    return {p for p in out.split() if p.endswith(".rs")}


def check(repo, base, head):
    new = sorted(test_files(repo, head) - test_files(repo, base))
    return ["TESTFILE %s: a port's tests go in the `#[cfg(test)] mod tests` of the source file it changes, and a rule "
            "crossing subsystems in the existing %s file for that feature; if no file there fits, report it (BLOCKED) "
            "rather than add a file or drop the integration test" % (path, TESTS) for path in new]


def main():
    repo, base, head = sys.argv[1], sys.argv[2], sys.argv[3]
    out = sys.argv[sys.argv.index("--list") + 1] if "--list" in sys.argv else None
    misses = check(repo, base, head)
    print("test files check: %d new files under %s" % (len(misses), TESTS))
    if out:
        with open(out, "w", encoding="utf-8") as f:
            f.write("\n".join(misses) + ("\n" if misses else ""))
    for s in misses[:40]:
        print(" ", s)
    sys.exit(1 if misses else 0)


if __name__ == "__main__":
    main()
