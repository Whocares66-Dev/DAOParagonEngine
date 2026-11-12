"""lint.py: a mechanical check of a patch's added Rust lines for the shortcuts we keep making.

    python lint.py <patch> [--all] [--tree <worktree>] [--no-ghidra]   # exit 1 if anything is flagged

Flags, on added lines of .rs files:
- GUESS: a guess word (TODO, FIXME, assume, approximate, for now, placeholder, stand-in, fitted, tuned, guess, fudge,
  hack, workaround, temporary, not read). A comment describing the exe says what the exe does ("the exe requires the
  slot set", not "assumes it"); what is not read keeps the mark `INFERRED: <statement>`, registered.
- INFERRED: a line with the word INFERRED passes only when dev/inferences.csv has its row (inferences.py: file and
  statement); a row a patch adds must have `runtime-state: <observation>` or `external: <dll>!<function>` in its read
  column (INFERENCE-READ: new_row_problem) and name an exe function with a reconciled reading (INFERENCE-UNREAD); `seed`
  rows are exempt. INFERRED-REMOVED: a removed INFERRED line is flagged unless its hunk adds an exe address or the patch
  removes its register row.
- NUMBER: a literal number other than 0, 1, -1 (0.0, 1.0, -1.0) in code, with no exe address (0x00XXXXXX) on the
  line or in the comment lines just above it (for a multi-line const or static, above its first line; it counts once).
- NUMBER-NOT-IN-FUNCTION: a number with an address above it that the exe does not hold there: none of the cited
  functions' instructions has it as an immediate or reads it as a constant (int, float, double), and no cited data
  address stores it. Read from Ghidra (ghidra-dao, read only) and cached by address; --no-ghidra skips the check, and
  an unreachable Ghidra makes the numbers NUMBER-UNCHECKED (printed, not failed).
- TABLE: a const or static whose name has a table's row or column as a word (ROW, COLUMN, GDA, 2DA, ADD_BEHAVIOUR)
  with a literal value: the game reads those from data, whatever address is cited above. A table's id (TABLE_X) is
  the exe's own immediate and is not flagged, nor is "ARROW" a row.
Build scripts (build.rs) and tools/ are not ported code and are not judged at all.
Test code (#[cfg(test)] modules, tests.rs, tests/) is judged for NUMBER and GUESS as code is (a test uses the source's
named values, never bare ones: the user, 2026-11-11), and skipped for TABLE. A NUMBER flag names the source's constant
holding the value when one does (a `const` in crates/*/src outside test files). Each flag prints
file:line, the kind and the line. The lint cannot prove a port right; it catches the known shortcuts.
"""
import os
import re
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
GUESS = re.compile(r"\b(INFERRED|TODO|FIXME|assum(e|ed|es|ing|ption)|approximat\w*|for now|placeholder|stand-in|fitted|tuned|"
                   r"guess\w*|fudge|hack|workaround|temporar\w*|not read)\b", re.I)
GUESS_HINT = ("if this describes what the exe does, reword it; if it marks something not read, keep the mark as "
              "INFERRED: and register it in dev/inferences.csv")
INFER_HINT = ("an inference is allowed when registered: add the row to dev/inferences.csv; "
              "if a reading can settle it, read it instead")
UNREAD_HINT = ("%s has no reconciled reading: that is an unread function, not an inference; read it: python "
               "tools/chain/chain.py sweep <runs>/read-<tag>-<n> --from-file <file>, then chain.py run")
REMOVED_HINT = ("an INFERRED mark removed with no exe address added beside it and no register row removed: cite the "
                "address that settles it, or remove its row from dev/inferences.csv")
ADDR = re.compile(r"0x00[0-9A-Fa-f]{6}\b")
NUM = re.compile(r"(?<![\w.])(-?\d[\d_]*(?:\.\d[\d_]*)?(?:[eE]-?\d+)?)(_?[fiu](8|16|32|64|size))?(?![\w.])")
OK_NUMS = {"0", "1", "-1", "0.0", "1.0", "-1.0"}
# A number written in hex is a number like any other (two porters wrote command ids as 0x52 to get past NUMBER): checked
# the same way, unless it is an exe address (0x00XXXXXX, eight digits), which ADDR treats as a citation.
HEX = re.compile(r"(?<![\w.])(0x[0-9A-Fa-f][0-9A-Fa-f_]*)(_?[iu](8|16|32|64|size))?(?![\w.])")
TABLE = re.compile(r"\b(const|static)\s+([A-Z0-9_]*_)?(ROWS?|COLUMNS?|GDA|2DA|ADD_BEHAVIOU?R)(_[A-Z0-9_]*)?\s*:\s*[^=]+=\s*-?\d")
ITEM = re.compile(r"^\s*(pub(\([\w:]+\))?\s+)?(const|static)\s+\w+\s*:")


def not_game_code(path):
    """A build script (build.rs) or a tool (tools/): the project's own machinery, not a port of the game. Its numbers and
    words are Paragon's, so the rules for ported code don't judge it (the user: "Why the fuck is the build script being
    subject to the same criteria as porting?")."""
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


def test_region(tree, f):
    """The 1-based lines of a file's `#[test]` and `#[cfg(test)]` items in the patched tree, each from its attribute to
    its closing brace (check_readings.test_lines), so code after a test module, or below a test-only item, is still
    linted; None when no tree is given."""
    if not tree:
        return None
    path = os.path.join(tree, f)
    if not os.path.isfile(path):
        return set()
    sys.path.insert(0, HERE)
    import check_readings
    lines = open(path, encoding="utf-8", errors="replace").read().splitlines()
    return {i + 1 for i in check_readings.test_lines(lines)}


SOURCE_CONST = re.compile(r"^\s*(?:pub(?:\([^)]*\))?\s+)?const\s+([A-Z][A-Z0-9_]*)\s*:\s*[\w<>&\[\]' ]+=\s*(-?[\d_]+(?:\.[\d_]+)?)(?:_?[fiu](?:8|16|32|64|size))?\s*;")
_named = None


def source_names(lit, tree=None):
    """The source's constants whose value is the literal's (const NAME: T = value; in crates/*/src, test files left out),
    so a flag in a test says what to use. Read once from the checkout the lint runs in (or the tree it is given)."""
    global _named
    if _named is None:
        _named = {}
        root = os.path.join(tree or os.path.dirname(os.path.dirname(HERE)), "crates")
        for d, _, fs in os.walk(root):
            dd = d.replace("\\", "/")
            if "/src" not in dd or "/tests" in dd:
                continue
            for fn in fs:
                if not fn.endswith(".rs") or fn == "tests.rs":
                    continue
                try:
                    lines = open(os.path.join(d, fn), encoding="utf-8").read().splitlines()
                except OSError:
                    continue
                for ln in lines:
                    m = SOURCE_CONST.match(ln)
                    if m:
                        try:
                            _named.setdefault(value(m.group(2)), []).append(m.group(1))
                        except ValueError:
                            pass
    try:
        return _named.get(value(lit), [])
    except ValueError:
        return []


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
# A test's own chosen value (a geometry, a tolerance, an arbitrary id) has no source in the game: it says so in its doc.
FIXTURE = re.compile(r"^\s*///\s*Fixture:\s*\S")
# The most source names a test NUMBER's hint lists; more share the value than that, and the list is noise.
HINT_NAMES = 3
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


def register_rows(patch):
    """(added, removed) rows of dev/inferences.csv in a patch: [(line number, row)], [row]."""
    import inferences
    added, removed, cur, n = [], [], None, 0
    for raw in open(patch, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\r\n")
        if raw.startswith("+++ "):
            cur = raw[6:] if raw.startswith("+++ b/") else raw[4:]
        elif raw.startswith("@@"):
            m = re.search(r"\+(\d+)", raw)
            n = int(m.group(1)) if m else 1
        elif cur == inferences.PATH and raw[:1] in "+-" and not raw.startswith(("+++", "---")):
            for r in inferences.parse(raw[1:]):
                (added.append((n, r)) if raw[0] == "+" else removed.append(r))
            n += raw[0] == "+"
        elif cur == inferences.PATH and raw[:1] == " ":
            n += 1
    return added, removed


def removed_marks(patch, removed_rows):
    """(file, text) of each removed INFERRED line of a .rs file whose hunk adds no exe address, whose statement no added
    line of the hunk keeps, and whose register row the patch does not remove."""
    import inferences
    gone = inferences.keys(removed_rows)
    out, cur, hunk = [], None, None

    def close():
        if hunk and not any(ADDR.search(t) for _, t in hunk["add"]):
            kept = {inferences.line_key(cur, t) for _, t in hunk["add"]}
            for n, t in hunk["rem"]:
                k = inferences.line_key(cur, t)
                if k not in kept and k not in gone:
                    out.append((cur, n, t))

    for raw in open(patch, encoding="utf-8", errors="replace"):
        raw = raw.rstrip("\r\n")
        if raw.startswith(("+++ ", "diff ")):
            close()
            hunk = None
            if raw.startswith("+++ "):
                cur = raw[6:] if raw.startswith("+++ b/") else raw[4:]
        elif raw.startswith("@@"):
            close()
            m = re.search(r"\+(\d+)", raw)
            hunk = {"add": [], "rem": [], "n": int(m.group(1)) if m else 1}
        elif hunk is not None and cur and cur.endswith(".rs") and not raw.startswith(("--- ", "index ")):
            if raw.startswith("+"):
                hunk["add"].append((hunk["n"], raw[1:]))
                hunk["n"] += 1
            elif raw.startswith("-"):
                if inferences.MARK.search(raw):
                    hunk["rem"].append((hunk["n"], raw[1:]))
            else:
                hunk["n"] += 1
    close()
    return out


def function_of(addr, starts_cache={}):
    """The exe function holding `addr` ("0x%08X"), or None when `addr` is not an exe address (an address that is in no
    function's range gives itself)."""
    import check_readings as cr
    a = addr.strip()
    if not re.fullmatch(r"0x[0-9A-Fa-f]{8}", a):
        return None
    try:
        if "starts" not in starts_cache:
            starts_cache["starts"] = cr.function_starts()
        fn = sorted(cr.containing([a], starts_cache["starts"])) or [a]
    except (OSError, KeyError, ValueError):
        fn = [a]
    return "0x%08X" % int(fn[0], 16)


def unread(addr):
    """The exe function holding `addr` when it has no reconciled reading in the chain cache, else None (an address that
    isn't one gives itself)."""
    import check_readings as cr
    fn = function_of(addr)
    if fn is None:
        return addr.strip() or "unknown"
    return None if cr.extras.reconciled(cr.extras.reading_at(cr.cache_dir(), fn)) else fn


# A new register row is accepted for one of two kinds only (read column). "runtime-state: <observation>": the value is
# not in the exe's code or the game's files but in the running game; the statement cites the instruction where it enters
# (0x00[4-9A-F]xxxxx: the exe's code) and the observation names an Eluvian tool and a field that would settle it
# ("eluvian creature.field", "creature field": a word, then a field after a dot or a space). "external: <dll>!<function>":
# the value comes from a library outside the exe; the row's exe function must CALL that import (its facts' callees). The
# function is the import's name as the facts give it: a C++ method with its `::` (FMOD::DSP::setParameter), a decorated C name with its `@`.
CODE_ADDR = re.compile(r"0x00[4-9A-Fa-f][0-9A-Fa-f]{5}\b")
OBSERVATION = re.compile(r"[A-Za-z_]\w*(?:\.|\s+)[A-Za-z_]\w*")
EXTERNAL = re.compile(r"(?P<dll>[\w\-]+?)(?:\.dll)?\s*!\s*(?P<fn>[\w:@]+)(?:\s*\(vtable\s*\+\s*(?P<slot>0x[0-9a-f]+)\))?$", re.I)
# A method the exe reaches through an object a library made (an FMOD event system's) is no import: its row names the method and
# the vtable slot, `fmod_event.dll!FMOD::EventSystem::getEvent (vtable +0x48)`, and the statement cites the CALL site's address as a
# runtime-state row cites its instruction: that site's frame (facts' `indirect` list) must load the slot, in the CALL's operand or
# the lines before it, off a register other than ESP and EBP. The object being the library's is not checked: the reader's claim.
READ_HINT = ("read the decompile in facts\\%s.json and settle it before READY; a game-file value is read from the install, a "
             "script's behaviour from the script, a wrong decompile is a database fix for addr-lib-agent")
RUNTIME_HINT = ("a runtime-state row cites the exe instruction where the value enters (0x00[4-9A-F]xxxxx) in its statement "
                "and names, after `runtime-state:`, an Eluvian tool and field that would settle it (e.g. `eluvian creature.field`)")


def vtable_called(fn, slot, statement):
    """None when the facts of exe function `fn` show, at an indirect call site the row's statement cites, a load of vtable
    slot `slot` (0x48): `[reg + 0x48]` in the CALL's own operand or in the frame's lines before it (a stack base, ESP or EBP,
    is a local, no vtable). That the object is the library's (the event system FMOD made) is not proved: it stays the
    reader's claim, and the row's note names where the method name comes from (FMOD's header order, DAOLib AUDIO.md)."""
    import json
    import check_readings as cr
    p = os.path.join(cr.cache_dir(), "facts", fn + ".json")
    if not os.path.isfile(p):
        return "no facts for %s: read it first" % fn
    try:
        sites = json.load(open(p, encoding="utf-8"))["value"].get("indirect") or []
    except (OSError, ValueError, KeyError):
        return "facts for %s unreadable: read it first" % fn
    cited = {int(a, 16) for a in CODE_ADDR.findall(statement)}
    want = re.compile(r"\[(?!esp|ebp)[a-z]{3}\+0x%x\]" % int(slot, 16))
    for s in sites:
        if not isinstance(s, dict) or int(str(s.get("site", "0")), 16) not in cited:
            continue
        lines = [str(s.get("ins", ""))] + [str(l) for l in s.get("prev") or []]
        if any(want.search(re.sub(r"\s+", "", l).lower()) for l in lines):
            return None
    return "%s has no indirect call site cited in the statement that loads vtable slot %s" % (fn, slot)


def import_called(fn, dll, name):
    """None when the facts of exe function `fn` show a CALL to import dll!name, else why not. The facts' callees list an
    import as an external callee named `KERNEL32.DLL::GetTickCount` (matched case-insensitively, with or without .dll)."""
    import json
    import check_readings as cr
    p = os.path.join(cr.cache_dir(), "facts", fn + ".json")
    if not os.path.isfile(p):
        return "no facts for %s: read it first" % fn
    try:
        callees = json.load(open(p, encoding="utf-8"))["value"].get("callees") or []
    except (OSError, ValueError, KeyError):
        return "facts for %s unreadable: read it first" % fn
    want = ("%s.dll::%s" % (dll, name)).lower()
    for c in callees:
        n = str(c.get("name", "")).lower() if isinstance(c, dict) else ""
        if n in (want, "%s::%s" % (dll.lower(), name.lower())):
            return None
    return "%s does not call %s!%s" % (fn, dll, name)


def new_row_problem(r):
    """Why a row a patch adds (not `seed`) is refused, else None."""
    read = r["read"].strip()
    kind, _, rest = read.partition(":")
    kind, rest = kind.strip().lower(), rest.strip()
    fn = function_of(r["gog"])
    hint = READ_HINT % (fn or r["gog"].strip() or "unknown")
    if kind == "runtime-state":
        if not CODE_ADDR.search(r["statement"]):
            return "%s: the statement cites no exe instruction address; %s" % (RUNTIME_HINT, hint)
        if not OBSERVATION.search(rest):
            return "%s: no observation named; %s" % (RUNTIME_HINT, hint)
        return None
    if kind == "external":
        m = EXTERNAL.fullmatch(rest)
        if not m:
            return "external names <dll>!<function>; " + hint
        if fn is None:
            return "external: the row's gog is no exe address; " + hint
        if m.group("slot"):
            why = vtable_called(fn, m.group("slot"), r["statement"])
        else:
            why = import_called(fn, m.group("dll"), m.group("fn"))
        return None if why is None else "%s; %s" % (why, hint)
    return hint


def lint(patch, all_lines=False, tree=None, ghidra=True):
    import inferences
    flags = []
    consts = Consts(ghidra)
    added_rows, removed_rows = register_rows(patch)
    path = os.path.join(tree, inferences.PATH) if tree else os.path.join(inferences.REPO, inferences.PATH)
    registered = inferences.keys(inferences.load(path)) | inferences.keys([r for _, r in added_rows])
    moved = inferences.keys(removed_rows)  # a row taken out and put back (a sort, a reworded file) moves
    for n, r in added_rows:
        if r["read"].lower() == "seed":
            # `seed` is the register's first rows, made from master's marks: a patch never makes a new one (a porter that
            # did slipped two guesses past INFERENCE-READ). A seed row is only ever moved, never added.
            if not inferences.keys([r]) <= moved:
                flags.append((inferences.PATH, n, "INFERENCE-SEED", "%s   <- a new row is never `seed`: read it, or give "
                              "it `runtime-state:` or `external:` as a new guess needs" % r["statement"][:100]))
            continue
        why = new_row_problem(r)
        if why:
            flags.append((inferences.PATH, n, "INFERENCE-READ", "%s   <- %s" % (r["statement"][:100], why)))
            continue
        bad = unread(r["gog"])
        if bad:
            flags.append((inferences.PATH, n, "INFERENCE-UNREAD", "%s   <- %s" % (r["statement"][:100], UNREAD_HINT % bad)))
    if not all_lines:
        for f, n, t in removed_marks(patch, removed_rows):
            flags.append((f, n, "INFERRED-REMOVED", t.strip() + "   <- " + REMOVED_HINT))
    for it in items(patch, all_lines, tree):
        f = it["file"]
        added = [(n, t) for n, a, t in it["lines"] if a or all_lines]
        if not added:
            continue
        for n, t in added:
            marks = [m.group(1).lower() for m in GUESS.finditer(t)]
            if "inferred" in marks and inferences.line_key(f, t) not in registered:
                flags.append((f, n, "INFERRED", t.strip() + "   <- " + INFER_HINT))
            if any(m != "inferred" for m in marks):
                flags.append((f, n, "GUESS", t.strip() + "   <- " + GUESS_HINT))
        first = it["lines"][0][2].split("//")[0]
        if not it["test"] and TABLE.search(first):
            flags.append((f, it["first"], "TABLE", it["lines"][0][2].strip()))
        bad = []
        for n, t in added:
            code = t.strip().split("//")[0]
            if not code or code.startswith(("#[", "use ")):
                continue
            code = re.sub(r";\s*\d+\s*\]", "]", re.sub(r'"[^"]*"', '""', code))  # an array type's length is not a value
            bad += [(n, m.group(1)) for m in NUM.finditer(code) if m.group(1) not in OK_NUMS]
            bad += [(n, m.group(1)) for m in HEX.finditer(code)
                    if not ADDR.fullmatch(m.group(1)) and int(m.group(1).replace("_", ""), 16) > 1]
        if not bad:
            continue
        context = " ".join(it["above"] + [t for _, _, t in it["lines"]])
        addrs = sorted({a.lower() for a in ADDR.findall(context)})
        n0, text0 = bad[0][0], dict((n, t) for n, _, t in it["lines"])[bad[0][0]].strip()
        if CONST_DEF.match(first) and len({lit for _, lit in bad}) == 1 and named_source(context, value(bad[0][1]), addrs):
            continue  # a named constant whose doc gives its source (the user: name the numbers, no magic numbers)
        if it["test"] and CONST_DEF.match(first) and any(FIXTURE.match(c) for c in it["above"]):
            continue  # a test's own value, said to be one: a const whose doc begins "Fixture:" (no source in the game)
        if not addrs:
            names = sorted(set(sum((source_names(lit, tree) for _, lit in bad), [])))
            # The source's names for the value, only where few share it: for 2 or 1000 a list of every constant is noise.
            hint = ("   <- the source names it: " + ", ".join(names)
                    if it["test"] and 0 < len(names) <= HINT_NAMES else
                    "   <- in a test: the source's constant, or a const whose doc begins \"Fixture:\"" if it["test"] else "")
            flags.append((f, n0, "NUMBER", text0 + hint))
            continue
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
