"""lint.py: a mechanical check of a patch's added Rust lines for the shortcuts we keep making.

    python lint.py <patch> [--all] [--tree <worktree>] [--no-ghidra]   # exit 1 if anything is flagged

Flags, on added lines of .rs files:
- GUESS: a guess word (TODO, FIXME, assume, approximate, for now, placeholder, stand-in, fitted, tuned, guess, fudge,
  hack, workaround, not read). The porter has the function's decompile: it says what the exe does, or it does not
  port. The flag names the word. ("temporary" is not one: a C++ temporary is what the exe has; nor is Bevy's own
  `Entity::PLACEHOLDER`, an API's name; nor is `inferred`, the marker CLAUDE.md asks for on what cannot be read yet,
  each listed in dev/inferences.csv for #169.)
- NUMBER-NOT-IN-FUNCTION: a number with an exe address (0x00XXXXXX) on its line or in the comment lines just above it
  (for a multi-line const or static, above its first line; it counts once) that the exe does not hold there: a false
  citation. None of the cited
  functions' instructions has it as an immediate or reads it as a constant (int, float, double), and no cited data
  address stores it. Read from Ghidra (ghidra-dao, read only) and cached by address; --no-ghidra skips the check, and
  an unreachable Ghidra makes the numbers NUMBER-UNCHECKED (printed, not failed).
- TABLE: a const or static whose name has a table's row or column as a word (ROW, COLUMN, GDA, 2DA, ADD_BEHAVIOUR)
  with a literal value: the game reads those from data, whatever address is cited above. A table's id (TABLE_X) is
  the exe's own immediate and is not flagged, nor is "ARROW" a row.
A number with no address is not flagged. Whether a reader would wonder why a number is there (a threshold, an epsilon,
a flag, a tuning value: named, with where it comes from) or not (a half, a doubling, a turn in degrees: left as it
stands) is a judgement, and a pattern cannot make it: it is the porter's, by port.py's brief, and the reader's.
Build scripts (build.rs) and tools/ are not ported code and are not judged at all.
Test code (#[cfg(test)] modules, tests.rs, tests/) is judged for GUESS only: a test's numbers are its own. Each flag
prints file:line, the kind and the line. The lint cannot prove a port right; it catches the known shortcuts.
"""
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
GUESS = re.compile(r"\b(TODO|FIXME|assum(e|ed|es|ing|ption)|approximat\w*|for now|placeholder|stand-in|fitted|tuned|"
                   r"guess\w*|fudge|hack|workaround|not read)\b", re.I)
# Bevy's constant for an entity not yet known: an API's name, not a guess of ours.
BEVY_NO_ENTITY = "Entity::PLACEHOLDER"
GUESS_HINT = "say what the exe does, from the decompile in your packet; nothing is ported from a guess"
ADDR = re.compile(r"0x00[0-9A-Fa-f]{6}\b")
NUM = re.compile(r"(?<![\w.])(-?\d[\d_]*(?:\.\d[\d_]*)?(?:[eE]-?\d+)?)(_?[fiu](8|16|32|64|size))?(?![\w.])")
# 0 and 1 are not looked for in a cited function: the exe makes them without an immediate (XOR, FLDZ, FLD1).
def plain(lit):
    """Whether a decimal literal is 0 or 1, either sign."""
    return abs(float(lit.replace("_", ""))) in (0.0, 1.0)


# A number written in hex is a number like any other (two porters wrote command ids as 0x52 to get past NUMBER): checked
# the same way, unless it is an exe address (0x00XXXXXX, eight digits), which ADDR treats as a citation.
HEX = re.compile(r"(?<![\w.])(0x[0-9A-Fa-f][0-9A-Fa-f_]*)(_?[iu](8|16|32|64|size))?(?![\w.])")
TABLE = re.compile(r"\b(const|static)\s+([A-Z0-9_]*_)?(ROWS?|COLUMNS?|GDA|2DA|ADD_BEHAVIOU?R)(_[A-Z0-9_]*)?\s*:\s*[^=]+=\s*-?\d")
ITEM = re.compile(r"^\s*(pub(\([\w:]+\))?\s+)?(const|static)\s+\w+\s*:")


def not_game_code(path):
    """A build script (build.rs) or a tool (tools/): the project's own machinery, not a port of the game. Its numbers and
    words are Paragon's, so the rules for ported code don't judge it."""
    p = path.replace("\\", "/")
    return p.endswith("/build.rs") or p == "build.rs" or p.startswith("tools/")


def files(patch, all_ext=False):
    """(file, line, added, text, comment lines above, in test code) for each new-side line of the patch."""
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
        if cur is None or (not all_ext and not cur.endswith(".rs")) or raw.startswith(("-", "diff ", "index ", "--- ")):
            continue
        if not_game_code(cur):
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


def test_lines(lines):
    """Indices of the lines inside an item marked `#[test]` or `#[cfg(test)]` (a mod, fn or impl): from the attribute to
    the brace that closes the item. Strings and `//` comments are dropped before braces are counted."""
    out, i = set(), 0
    while i < len(lines):
        if re.match(r"\s*#\[(test|cfg\(test\))\]", lines[i]):
            j = i
            while j < len(lines) and lines[j].lstrip().startswith("#["):
                j += 1
            depth, seen = 0, False
            k = j
            while k < len(lines):
                text = re.sub(r'"(?:\\.|[^"\\])*"', '""', re.sub(r"//.*", "", lines[k]))
                depth += text.count("{") - text.count("}")
                seen = seen or "{" in text
                if (seen and depth <= 0) or (not seen and text.rstrip().endswith(";")):
                    break
                k += 1
            out.update(range(i, min(k, len(lines) - 1) + 1))
            i = k + 1
        else:
            i += 1
    return out


def test_region(tree, f):
    """The 1-based lines of a file's `#[test]` and `#[cfg(test)]` items in the patched tree, each from its attribute to
    its closing brace (test_lines), so code after a test module, or below a test-only item, is still
    linted; None when no tree is given."""
    if not tree:
        return None
    path = os.path.join(tree, f)
    if not os.path.isfile(path):
        return set()
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    return {i + 1 for i in test_lines(lines)}


def value(lit):
    lit = lit.replace("_", "")
    return float(int(lit, 16)) if lit.lower().startswith("0x") else float(lit)


def same(v, c):
    if c is None:
        return False
    try:
        c = float(c)
    except (TypeError, ValueError):
        return False
    if abs(abs(c) - abs(v)) <= 1e-9 * max(1.0, abs(v)):
        return True
    try:  # an f32 in the exe against the literal rounded to f32
        return struct.pack("<f", abs(c)) == struct.pack("<f", abs(v))
    except (OverflowError, struct.error):
        return False


CONST_DEF = re.compile(r"^\s*(pub(\([^)]*\))?\s+)?(const|static)\s+[A-Z][A-Z0-9_]*\s*:")
_COMMANDS = None


def script_commands():
    """id -> name from DAOLib's dev/script_commands.csv (the registration table read from InitializeCommands 0x00675210),
    at DAOLib's pushed master; {} when DAOLib can't be read."""
    global _COMMANDS
    if _COMMANDS is None:
        import csv
        import io
        import subprocess
        repo = os.environ.get("DAOLIB_REPO", r"C:\project\DAOLib")
        r = subprocess.run(["git", "-C", repo, "show", "origin/master:dev/script_commands.csv"], capture_output=True)
        _COMMANDS = {}
        if r.returncode == 0:
            for row in csv.DictReader(io.StringIO(r.stdout.decode("utf-8", "replace"))):
                try:
                    _COMMANDS[int(row["id"])] = row["script_name"]
                except (KeyError, ValueError):
                    continue
    return _COMMANDS


def named_source(context, v, addrs):
    """Whether a named constant's doc gives a source the number can be checked against:
    - a script command: `script command <id>` or its script name, as in DAOLib's table;
    - a case of a cited switch instruction (switch_cases);
    - a GFF field or talk-table string stated with the number itself (`GFF field 16303`, `TLK 123`). A data table's row
      or column is no source: the game reads it from the table (TABLE).
    An exe address that holds it is the ordinary NUMBER-NOT-IN-FUNCTION check, after this one."""
    m = re.search(r"script command (\d+)", context, re.I)
    cmds = script_commands()
    if m and int(m.group(1)) == v and v in cmds:
        return True
    if any(re.search(r"\b%s\b" % re.escape(name), context) for k, name in cmds.items() if k == v and name):
        return True
    if any(v in (switch_cases(a) or ()) for a in addrs):
        return True
    for m in re.finditer(r"\b(?:GFF field|TLK)\s+(0x[0-9A-Fa-f]+|\d+)\b", context, re.I):
        if int(m.group(1), 0) == v:
            return True
    return False


def switch_cases(addr):
    """The case values a cited switch instruction dispatches (`JMP [reg*4 + table]`), from the stored disassembly of the
    function holding it: the bias of the ADD reg,-b / SUB reg,b and the bound of the CMP reg,k before it give b..b+k.
    A case id is no immediate (CCCreature::OnAnimationEvent 0x006C0BF0: ADD EAX,-0x1, CMP EAX,0x27, then a byte index
    table and the jump at 0x006C0C3E), so NUMBER-NOT-IN-FUNCTION cannot see it. None when it isn't a switch."""
    import bisect
    import glob
    import json
    facts = os.path.join(os.environ.get("CHAIN_CACHE") or os.path.join(os.environ.get("LOCALAPPDATA", ""), "paragon-chain"), "facts")
    v = int(addr, 16)
    starts = sorted(int(os.path.basename(p)[2:10], 16) for p in glob.glob(os.path.join(facts, "0x*.json")))
    i = bisect.bisect_right(starts, v) - 1
    if i < 0:
        return None
    try:
        with open(os.path.join(facts, "0x%08X.json" % starts[i]), encoding="utf-8") as f:
            lines = json.load(f)["value"].get("disassembly", "").splitlines()
    except (OSError, ValueError, KeyError):
        return None
    at = [k for k, l in enumerate(lines) if l.lower().startswith("%08x:" % v)]
    if not at or not re.search(r"JMP dword ptr \[E\w\w\*0x4", lines[at[0]]):
        return None
    bias = bound = None
    for l in reversed(lines[max(0, at[0] - 10):at[0]]):
        m = re.search(r"\bCMP E\w\w, (0x[0-9a-fA-F]+|\d+)$", l)
        if m and bound is None:
            bound = int(m.group(1), 0)
        m = re.search(r"\bADD E\w\w, -(0x[0-9a-fA-F]+|\d+)$", l) or re.search(r"\bSUB E\w\w, (0x[0-9a-fA-F]+|\d+)$", l)
        if m and bias is None:
            bias = int(m.group(1), 0)
    if bound is None:
        return None
    return range(bias or 0, (bias or 0) + bound + 1)


class Consts:
    """The numbers each cited address holds, from Ghidra through the cache; None when Ghidra cannot be reached."""

    def __init__(self, enabled):
        self.enabled, self.exe, self.down = enabled, None, False

    def get(self, addrs):
        if not self.enabled or self.down:
            return None
        try:
            if self.exe is None:
                sys.path.insert(0, HERE)
                from ghidra_mcp import Exe
                self.exe = Exe()
            return self.exe.consts(["0x%08X" % int(a, 16) for a in addrs])
        except Exception as e:  # Ghidra down: the numbers stay unchecked, and say so
            print("lint: Ghidra unreachable (%s); numbers with an address are NUMBER-UNCHECKED" % e, file=sys.stderr)
            self.down = True
            return None


def items(patch, all_lines, tree):
    """Logical items: a line, or a multi-line const/static as one, with its context (comments above, its addresses)."""
    starts, item = {}, None
    for f, n, added, text, above, in_test in files(patch):
        if f not in starts:
            starts[f] = test_region(tree, f)
        if starts[f] is not None:  # the tree says exactly which lines are test code; the diff's guess is dropped
            in_test = "/tests/" in f or f.endswith("tests.rs") or n in starts[f]
        code = text.split("//")[0]
        if item and item["file"] == f and item["depth"] > 0:
            item["lines"].append((n, added, text))
            item["depth"] += code.count("[") + code.count("(") + code.count("{") - code.count("]") - code.count(")") - code.count("}")
            if item["depth"] <= 0:
                yield item
                item = None
            continue
        if item:
            yield item
            item = None
        it = {"file": f, "first": n, "above": above, "test": in_test, "lines": [(n, added, text)], "depth": 0}
        if ITEM.match(code):
            it["depth"] = code.count("[") + code.count("(") + code.count("{") - code.count("]") - code.count(")") - code.count("}")
            if it["depth"] > 0:
                item = it
                continue
        yield it
    if item:
        yield item


def lint(patch, all_lines=False, tree=None, ghidra=True):
    flags = []
    consts = Consts(ghidra)
    for it in items(patch, all_lines, tree):
        f = it["file"]
        added = [(n, t) for n, a, t in it["lines"] if a or all_lines]
        if not added:
            continue
        for n, t in added:
            word = GUESS.search(t.replace(BEVY_NO_ENTITY, ""))
            if word:
                flags.append((f, n, "GUESS", t.strip() + "   <- \"%s\": %s" % (word.group(0), GUESS_HINT)))
        first = it["lines"][0][2].split("//")[0]
        if not it["test"] and TABLE.search(first):
            flags.append((f, it["first"], "TABLE", it["lines"][0][2].strip()))
        bad = []
        for n, t in added:
            code = t.strip().split("//")[0]
            if not code or code.startswith(("#[", "use ")):
                continue
            code = re.sub(r";\s*\d+\s*\]", "]", re.sub(r'"[^"]*"', '""', code))  # an array type's length is not a value
            bad += [(n, m.group(1)) for m in NUM.finditer(code) if not plain(m.group(1))]
            bad += [(n, m.group(1)) for m in HEX.finditer(code)
                    if not ADDR.fullmatch(m.group(1)) and int(m.group(1).replace("_", ""), 16) > 1]
        if not bad:
            continue
        context = " ".join(it["above"] + [t for _, _, t in it["lines"]])
        addrs = sorted({a.lower() for a in ADDR.findall(context)})
        n0, text0 = bad[0][0], dict((n, t) for n, _, t in it["lines"])[bad[0][0]].strip()
        if CONST_DEF.match(first) and len({lit for _, lit in bad}) == 1 and named_source(context, value(bad[0][1]), addrs):
            continue  # a named constant whose doc gives a source that is no exe address
        if it["test"]:
            continue  # a test's numbers are its own: nothing here can tell a game value from one the test chose
        if not addrs:
            continue  # no citation to check: whether the number wants a name is the porter's and the reader's judgement
        held = consts.get(addrs)
        if held is None:
            if ghidra:
                flags.append((f, n0, "NUMBER-UNCHECKED", text0))
            continue
        absent = sorted({lit for _, lit in bad if not any(same(value(lit), c) for a in addrs for c in held.get("0x%08X" % int(a, 16), {}).get("values", []))
                         and not any(value(lit) in (switch_cases(a) or ()) for a in addrs)})
        if absent:
            flags.append((f, n0, "NUMBER-NOT-IN-FUNCTION", "%s   <- %s not held by %s" % (text0, ", ".join(absent), ", ".join(addrs))))
    return flags


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    tree = sys.argv[sys.argv.index("--tree") + 1] if "--tree" in sys.argv else None
    flags = lint(sys.argv[1], "--all" in sys.argv, tree, "--no-ghidra" not in sys.argv)
    for f, n, kind, s in flags:
        print("%s:%d\t%s\t%s" % (f, n, kind, s[:240]))
    failing = [x for x in flags if x[2] != "NUMBER-UNCHECKED"]
    print("%d flagged" % len(failing) + (", %d unchecked" % (len(flags) - len(failing)) if len(flags) > len(failing) else ""))
    sys.exit(1 if failing else 0)
