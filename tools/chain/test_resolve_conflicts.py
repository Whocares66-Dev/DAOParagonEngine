"""resolve_conflicts.py, with a stub in place of the claude CLI:
1. a real (non-append) conflict, the stub answering resolved with merged text: the text replaces the markers only, the
   rest of the file is byte-identical, the file is staged, the note is written;
2. the stub answering unresolved: exit 1, the file untouched;
3. an answer leaving a block out: exit 1, the file untouched."""
import json
import os
import subprocess
import sys
import tempfile

SCRIPT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "resolve_conflicts.py")


def git(d, *a):
    return subprocess.run(["git", "-C", d, "-c", "user.name=t", "-c", "user.email=t@t", *a], capture_output=True, text=True)


def conflicted():
    d = tempfile.mkdtemp()
    git(d, "init", "-q")
    f = os.path.join(d, "a.rs")
    head, tail = "// head line\n", "// tail line\n"
    open(f, "w", newline="\n").write(head + "fn area_of() { one() }\n" + tail)
    git(d, "add", "-A"); git(d, "commit", "-qm", "base")
    git(d, "checkout", "-qb", "side")
    open(f, "w", newline="\n").write(head + "fn area_of() { theirs() }\n" + tail)
    git(d, "commit", "-qam", "theirs: the engine's GetArea 0x00695CD0")
    git(d, "checkout", "-q", "-")
    open(f, "w", newline="\n").write(head + "fn area_of() { ours() }\n" + tail)
    git(d, "commit", "-qam", "ours: the script's GetArea 0x00655000")
    git(d, "-c", "merge.conflictStyle=diff3", "cherry-pick", "side")
    return d, f, head, tail


def stub(answer):
    d = tempfile.mkdtemp()
    p = os.path.join(d, "stub.py")
    open(p, "w").write("import json,sys\nsys.stdin.read()\nprint(json.dumps({'structured_output': %r}))\n" % answer)
    cmd = os.path.join(d, "stub.cmd")
    open(cmd, "w").write('@"%s" "%s" %%*\n' % (sys.executable, p))
    return cmd


def run(d, answer, note):
    return subprocess.run([sys.executable, SCRIPT, d, "--claude", stub(answer), "--note", note],
                          capture_output=True, text=True)


d, f, head, tail = conflicted()
assert "|||||||" in open(f).read(), "diff3 markers expected"
note = os.path.join(d, "note.txt")
merged = "fn area_of() { ours() }\nfn object_area() { theirs() }\n"
r = run(d, {"resolved": True, "why": "two functions, one per caller", "blocks": [{"file": "a.rs", "index": 0, "text": merged}]}, note)
text = open(f).read()
assert r.returncode == 0, r.stdout + r.stderr
assert text == head + merged + tail, repr(text)
assert "a.rs" not in git(d, "diff", "--name-only", "--diff-filter=U").stdout
assert "two functions" in open(note).read()
print("1 resolved: PASS")

d, f, head, tail = conflicted()
before = open(f).read()
r = run(d, {"resolved": False, "why": "the readings don't settle it", "blocks": []}, os.path.join(d, "n"))
assert r.returncode == 1 and open(f).read() == before
print("2 unresolved: PASS")

d, f, head, tail = conflicted()
before = open(f).read()
r = run(d, {"resolved": True, "why": "x", "blocks": []}, os.path.join(d, "n"))
assert r.returncode == 1 and open(f).read() == before and "left blocks out" in r.stdout
print("3 incomplete answer: PASS")
