"""Field-by-field diff of two .das saves through DAOLib's gff4.py: every differing field by its name path, grouped by the
path with list indexes folded, with a count and the first example. A list is matched by position, so an inserted element
shows as the later ones differing; a list of different length is reported as such.

usage: savediff.py A.das B.das [--examples N] [--ignore FILE]

DAOLib's tools\gff4.py is imported from the sibling checkout (DAOLIB_TOOLS names another folder). The allowed list of what
the original game itself changes between two loads and saves of one file is tools/savediff_allowed.txt (one folded path
per line, "#" a reason). A list of structs with an ObjectID (or a ScriptVarTableName, a journal resref) is matched by that
key, so a reordering is not a difference. Nothing of a game is in this repository: run it over saves of your own.
"""
import os, re, struct, sys

sys.path.insert(0, os.environ.get("DAOLIB_TOOLS", r"C:\project\DAOLib-pa2-saves\tools"))
import gff4  # noqa: E402

NAMES = gff4.field_names()


def load(path):
    f = gff4.Gff4(open(path, "rb").read())
    return f.walk()


def name(label):
    return NAMES.get(label, str(label)) if isinstance(label, int) else str(label)


def diff(a, b, path, out):
    if isinstance(a, dict) and isinstance(b, dict):
        for k in a.keys() | b.keys():
            if k == "@":
                if a.get(k) != b.get(k):
                    out.append((path + "/@", a.get(k), b.get(k)))
                continue
            p = path + "/" + name(k)
            if k not in a:
                out.append((p, "<absent>", short(b[k])))
            elif k not in b:
                out.append((p, short(a[k]), "<absent>"))
            else:
                diff(a[k], b[k], p, out)
    elif isinstance(a, list) and isinstance(b, list):
        key = list_key(a, b)
        if key is not None:
            ka = {key_of(x, key): x for x in a}
            kb = {key_of(y, key): y for y in b}
            for k in ka.keys() - kb.keys():
                out.append((path + "[only-in-A]", k, ""))
            for k in kb.keys() - ka.keys():
                out.append((path + "[only-in-B]", "", k))
            for k in ka.keys() & kb.keys():
                diff(ka[k], kb[k], path + "[%s]" % k, out)
            return
        if len(a) != len(b):
            out.append((path + "[len]", len(a), len(b)))
        for i, (x, y) in enumerate(zip(a, b)):
            diff(x, y, path + "[%d]" % i, out)
    elif a != b:
        out.append((path, short(a), short(b)))


KEYS = [
    "ObjectID", "ScriptVarTableName", "SavegameJournalResRef", "SavegameWorldDBIDgroup", "SavegamePlotGuid",
    "SavegameWorldmapMapTag", "SavegameWorldmapMapPinTag", "SavegameStatPropertyIndex", "SavegameGroupID",
]


def list_key(a, b):
    for lst in (a, b):
        if not lst or not all(isinstance(x, dict) for x in lst):
            return None
    for name_ in KEYS:
        ids = [k for k, v in NAMES.items() if v == name_] if isinstance(next(iter(NAMES), 0), int) else []
        for lbl in ids:
            if all(lbl in x for x in a + b):
                ka = [x[lbl] for x in a]
                kb = [x[lbl] for x in b]
                if len(set(ka)) == len(ka) and len(set(kb)) == len(kb):
                    return lbl
    return None


def key_of(x, lbl):
    return str(x[lbl])


def short(v):
    s = repr(v)
    return s if len(s) < 80 else s[:77] + "..."


def fold(path):
    return re.sub(r"\[(?!len\]|only-in)[^\]]*\]", "[*]", path)


def main(argv):
    examples = 2
    ignore = set()
    args = []
    i = 1
    while i < len(argv):
        if argv[i] == "--examples":
            examples = int(argv[i + 1]); i += 2
        elif argv[i] == "--ignore":
            ignore = {l.split("#")[0].strip() for l in open(argv[i + 1], encoding="utf-8") if l.split("#")[0].strip()}
            i += 2
        else:
            args.append(argv[i]); i += 1
    a, b = load(args[0]), load(args[1])
    out = []
    diff(a, b, "", out)
    groups = {}
    for p, x, y in out:
        groups.setdefault(fold(p), []).append((p, x, y))
    shown = 0
    for g in sorted(groups):
        if g in ignore:
            continue
        shown += 1
        items = groups[g]
        print("%5d  %s" % (len(items), g))
        for p, x, y in items[:examples]:
            print("         %s: %s -> %s" % (p, x, y))
    print("groups: %d, differing fields: %d, groups not ignored: %d" % (len(groups), len(out), shown))


if __name__ == "__main__":
    main(sys.argv)
