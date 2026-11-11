"""inferences.py: the register of inferences, dev/inferences.csv (the gate's source of truth; issue #169 mirrors it).

    python inferences.py normalise <file>     # conflict markers dropped, one row per (file, statement), sorted, proper CSV
    python inferences.py markdown [<file>]    # the register as Markdown, for posting to #169 (prints; posts nothing)
    python inferences.py added <base> [<head>]   # the rows a commit range adds, one per line
    python inferences.py count <file>         # the register's row count

A row: gog (the exe function's address, 0x00XXXXXX, or `unknown`), file, statement (the text after the word INFERRED on
the line), read (the reading or facts that bound it; `seed` for the rows made from master's marks, which the lint does
not hold to a reading). An INFERRED line passes the lint when the register has its row, matched by file and the
statement's text, normalised (whitespace collapsed, case-insensitive, the first KEY_LEN characters, so a comment
re-wrapped after them still matches). The file is merged like dev/ledger_notes.csv: append-only rows.
"""
import csv
import io
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.environ.get("PARAGON_REPO") or os.path.dirname(os.path.dirname(HERE))
PATH = "dev/inferences.csv"
HEADER = ("gog", "file", "statement", "read")
MARK = re.compile(r"\binferred\b", re.I)
KEY_LEN = 60  # characters of the normalised statement that identify it
LEAD = re.compile(r"^[\s:;,.()\-]*(?:#\d+[\s:;,.()\-]*)?")
COMMENT = re.compile(r"^\s*(//[/!]?|\*)\s*")


def norm(s):
    return " ".join(s.split()).lower()


def statement(line):
    """The text after the word INFERRED on a line: what the inference says. When nothing follows the word, the whole line
    (its comment marker dropped), so a mark at a line's end still has a statement to register."""
    m = MARK.search(line)
    if not m:
        return None
    rest = " ".join(LEAD.sub("", line[m.end():]).split())
    if len(re.sub(r"\W", "", rest)) < 3:
        rest = " ".join(COMMENT.sub("", line.strip()).split())
    return rest


def key(file, text):
    return (file.replace("\\", "/"), norm(text)[:KEY_LEN])


def line_key(file, line):
    s = statement(line)
    return None if s is None else key(file, s)


def parse(text):
    """Rows (dicts) of a register's text; conflict markers and a repeated header are skipped."""
    kept = [l for l in text.splitlines() if l.strip() and not l.startswith(("<<<<<<< ", "||||||| ", "=======", ">>>>>>> "))]
    rows = []
    for f in csv.reader(kept):
        if not f or f[0].strip().lower() == "gog":
            continue
        f = (f + [""] * 4)[:4] if len(f) <= 4 else f[:3] + [",".join(f[3:])]
        rows.append(dict(zip(HEADER, (x.strip() for x in f))))
    return rows


def load(path):
    try:
        with open(path, encoding="utf-8") as fh:
            return parse(fh.read())
    except OSError:
        return []


def keys(rows):
    return {key(r["file"], r["statement"]) for r in rows}


def render(rows):
    out = io.StringIO()
    w = csv.writer(out, lineterminator="\n")
    w.writerow(HEADER)
    for r in sorted(rows, key=lambda r: (r["file"].lower(), norm(r["statement"]), r["gog"].lower())):
        w.writerow([r[h] for h in HEADER])
    return out.getvalue()


def normalise(path):
    """The register made whole: markers dropped (the union of both sides), one row per (file, statement) (the later wins)."""
    rows = {}
    for r in load(path):
        rows[key(r["file"], r["statement"])] = r
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8", newline="") as f:
        f.write(render(list(rows.values())))
    os.replace(tmp, path)


def markdown(rows):
    by_file = {}
    for r in rows:
        by_file.setdefault(r["file"], []).append(r)
    unknown = sum(1 for r in rows if r["gog"] == "unknown")
    out = ["# Inferences (mirror of dev/inferences.csv)", "",
           "%d registered, %d of them with no exe function found. The gate's source of truth is the file, not this comment."
           % (len(rows), unknown), ""]
    for f in sorted(by_file, key=str.lower):
        out += ["## `%s`" % f, "", "| function | statement | read |", "| --- | --- | --- |"]
        for r in sorted(by_file[f], key=lambda r: norm(r["statement"])):
            cell = lambda s: s.replace("|", "\\|")
            out.append("| %s | %s | %s |" % (cell(r["gog"]), cell(r["statement"]), cell(r["read"])))
        out.append("")
    return "\n".join(out)


def added_rows(base, head=None):
    """Rows the diff base..head (or base against the work tree) adds to the register, in the current directory's repository."""
    args = ["git", "diff", "-U0", base] + ([head] if head else []) + ["--", PATH]
    text = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    plus = "\n".join(l[1:] for l in text.splitlines() if l.startswith("+") and not l.startswith("+++"))
    return parse(plus)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    cmd = sys.argv[1] if len(sys.argv) > 1 else ""
    if cmd == "normalise" and len(sys.argv) > 2:
        normalise(sys.argv[2])
    elif cmd == "count" and len(sys.argv) > 2:
        print(len(load(sys.argv[2])))
    elif cmd == "markdown":
        print(markdown(load(sys.argv[2] if len(sys.argv) > 2 else os.path.join(REPO, PATH))))
    elif cmd == "added" and len(sys.argv) > 2:
        for r in added_rows(*sys.argv[2:4]):
            print("%s  %s  %s  (%s)" % (r["gog"], r["file"], r["statement"][:100], r["read"][:60]))
    else:
        print(__doc__)
        sys.exit(2)
