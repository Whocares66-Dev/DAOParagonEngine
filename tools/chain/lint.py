"""lint.py: a mechanical check of a patch's added Rust lines for the shortcuts we keep making.

    python lint.py <patch> [--all] [--tree <worktree>]   # exit 1 if anything is flagged; --tree finds test modules

Flags, on added lines of .rs files:
- GUESS: a guess marker (INFERRED, TODO, FIXME, assume, approximate, for now, placeholder, stand-in, fitted, tuned,
  guess, fudge, hack, workaround, temporary, not read).
- NUMBER: a literal number other than 0, 1, 2, -1 (or 0.0, 0.5, 1.0, 2.0) in code, with no exe address (0x00XXXXXX)
  on the same line or in the comment lines just above it. Test code (#[cfg(test)] modules, tests.rs, tests/) is skipped.
- TABLE: a const or static named like a table row or column (ROW, COLUMN, _GDA, _2DA, ADD_BEHAVIOUR) with a literal
  value: the game reads those from data.
Each flag prints file:line, the kind and the line. The lint cannot prove a port right; it catches the known shortcuts.
"""
import re
import sys

GUESS = re.compile(r"\b(INFERRED|TODO|FIXME|assum(e|ed|ing)|approximat\w*|for now|placeholder|stand-in|fitted|tuned|"
                   r"guess\w*|fudge|hack|workaround|temporar\w*|not read)\b", re.I)
ADDR = re.compile(r"0x00[0-9A-Fa-f]{6}\b")
NUM = re.compile(r"(?<![\w.])(-?\d+\.\d+|-?\d+)(_?[fiu](8|16|32|64|size))?(?![\w.])")
OK_NUMS = {"0", "1", "2", "-1", "0.0", "0.5", "1.0", "2.0", "-1.0"}
TABLE = re.compile(r"\b(const|static)\s+[A-Z0-9_]*(ROW|COLUMN|_GDA|_2DA|ADD_BEHAVIOU?R)[A-Z0-9_]*\s*:\s*[^=]+=\s*[-\d]")


def files(patch):
    cur, line, comments, in_test = None, 0, [], False
    for raw in open(patch, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\n").rstrip("\r")
        if raw.startswith("+++ "):
            cur = raw[6:] if raw.startswith("+++ b/") else raw[4:]
            in_test = "/tests/" in cur or cur.endswith("tests.rs")
            comments = []
            continue
        if raw.startswith("@@"):
            m = re.search(r"\+(\d+)", raw)
            line = int(m.group(1)) - 1 if m else 0
            continue
        if cur is None or not cur.endswith(".rs"):
            continue
        if raw.startswith("-"):
            continue
        line += 1
        text = raw[1:] if raw[:1] in "+ " else raw
        if "#[cfg(test)]" in text or re.match(r"\s*mod tests\b", text):
            in_test = True
        yield cur, line, raw.startswith("+"), text, list(comments), in_test
        s = text.strip()
        if s.startswith("//"):
            comments = (comments + [s])[-4:]
        elif s:
            comments = []


def test_start(tree, f):
    """The first line of a file's #[cfg(test)] module in the patched tree, if the tree is given."""
    import os
    if not tree:
        return None
    path = os.path.join(tree, f)
    if not os.path.isfile(path):
        return None
    for i, l in enumerate(open(path, encoding="utf-8", errors="replace"), 1):
        if l.strip().startswith("#[cfg(test)]"):
            return i
    return None


def lint(patch, all_lines=False, tree=None):
    flags = []
    starts = {}
    for f, n, added, text, above, in_test in files(patch):
        if f not in starts:
            starts[f] = test_start(tree, f)
        if starts[f] is not None and n >= starts[f]:
            in_test = True
        if not added and not all_lines:
            continue
        s = text.strip()
        if GUESS.search(s):
            flags.append((f, n, "GUESS", s))
        if in_test or "assert" in s:
            continue
        code = s.split("//")[0]
        if TABLE.search(code):
            flags.append((f, n, "TABLE", s))
        if not code or code.startswith(("#[", "use ", "///", "//")):
            continue
        context = " ".join(above) + " " + s
        nums = [m.group(1) for m in NUM.finditer(re.sub(r'"[^"]*"', '""', code))]
        bad = [x for x in nums if x not in OK_NUMS and not re.match(r"0x", x)]
        if bad and not ADDR.search(context):
            flags.append((f, n, "NUMBER", s))
    return flags


if __name__ == "__main__":
    tree = sys.argv[sys.argv.index("--tree") + 1] if "--tree" in sys.argv else None
    flags = lint(sys.argv[1], "--all" in sys.argv, tree)
    for f, n, kind, s in flags:
        print("%s:%d\t%s\t%s" % (f, n, kind, s[:160]))
    print("%d flagged" % len(flags))
    sys.exit(1 if flags else 0)
