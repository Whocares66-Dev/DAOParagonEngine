"""lint.py: the guess words in a patch's added Rust lines.

    python lint.py <patch> [--all]   # exit 1 if anything is flagged

GUESS: a guess word (TODO, FIXME, assume, approximate, stand-in, tuned, guess, fudge, hack, workaround) on an added line
of a .rs file, test code included. The porter has the function's decompile: it says what the exe does, or it does not
port. The flag names the word. Not words: "temporary" (a C++ temporary is the exe's); "inferred", the marker CLAUDE.md
asks for on what cannot be read yet, each listed in dev/inferences.csv for #169; "fitted", "placeholder" and "for
now", which every flag of theirs read in 888 ported functions showed as plain use (a type named Fitted, Bevy's
Entity::PLACEHOLDER, a string). "not read" stays a guess word: it also marks a porter that skipped the code it ports
("its caller not read"), and a sample was not reason enough to drop that; where it describes the exe, say what the
exe does instead ("the exe never reads z"). A line marked `inferred` is not judged: it is the admission itself. The
number and table rules, and their Ghidra client, are gone:
none of their 65 flags was a wrong number (pipeline plan, 2026-11-14). Build scripts and tools/ are not ported code
and are not judged. --all reads every line of the patch, not only the added ones. Each flag prints file:line, the kind
and the line; the last line counts them.
"""
import re
import sys

GUESS = re.compile(r"\b(TODO|FIXME|assum(e|ed|es|ing|ption)|approximat\w*|stand-in|tuned|guess\w*|fudge|hack|workaround|not read)\b",
                   re.I)
GUESS_HINT = "say what the exe does, from the decompile in your packet; nothing is ported from a guess"


def not_game_code(path):
    """A build script (build.rs) or a tool (tools/): the project's own machinery, not a port of the game."""
    p = path.replace("\\", "/")
    return p.endswith("/build.rs") or p == "build.rs" or p.startswith("tools/")


def lines(patch, all_lines=False):
    """(file, line, text) for each added line of a .rs file in the patch (every new-side line with `all_lines`)."""
    cur, line = None, 0
    for raw in open(patch, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\n").rstrip("\r")
        if raw.startswith("+++ "):
            cur = raw[6:] if raw.startswith("+++ b/") else raw[4:]
            continue
        if raw.startswith("@@"):
            m = re.search(r"\+(\d+)", raw)
            line = int(m.group(1)) - 1 if m else 0
            continue
        if cur is None or not cur.endswith(".rs") or not_game_code(cur) or raw.startswith(("-", "diff ", "index ", "--- ")):
            continue
        line += 1
        if raw.startswith("+") or all_lines:
            yield cur, line, raw[1:] if raw[:1] in "+ " else raw


# CLAUDE.md's marker for what cannot be read yet. A line carrying it is the honest admission the guess words exist to
# force, listed in dev/inferences.csv for #169, so its own words ("not read", "assumed") are not flagged again.
INFERRED = re.compile(r"\binferred\b", re.I)


def lint(patch, all_lines=False):
    """Every guess word in the patch's added lines, as (file, line, kind, text): not on a line marked inferred."""
    return [(f, n, "GUESS", t.strip() + "   <- \"%s\": %s" % (m.group(0), GUESS_HINT))
            for f, n, t in lines(patch, all_lines) if not INFERRED.search(t) for m in [GUESS.search(t)] if m]


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    flags = lint(sys.argv[1], "--all" in sys.argv)
    for f, n, kind, s in flags:
        print("%s:%d\t%s\t%s" % (f, n, kind, s))
    print("%d flagged" % len(flags))
    sys.exit(1 if flags else 0)
