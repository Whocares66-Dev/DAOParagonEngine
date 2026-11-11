"""A small rust-analyzer client over LSP stdio, for tools that need what Rust code means: references, callers,
definitions, renames. Regexes stay for plain text only.

    from ra_client import RustAnalyzer
    with RustAnalyzer(worktree) as ra:              # starts rust-analyzer, waits until it has indexed
        refs = ra.references("crates/core/src/x.rs", line, character)   # [(path, line, character), ...]
        edit = ra.rename("crates/core/src/x.rs", line, character, "new_name")
        ra.apply(edit)                              # writes the files and tells the server
        loc = ra.fn_position("crates/core/src/x.rs", "name", near_line=None)  # (line, character) of `fn name`

Lines and characters are 0-based, characters in UTF-16 as LSP has them."""
import json
import os
import re
import subprocess
import threading
import time
import urllib.parse

TOOLCHAIN = "1.99.1-x86_64-pc-windows-msvc"


def uri(path):
    return "file:///" + urllib.parse.quote(os.path.abspath(path).replace("\\", "/"), safe="/:")


def path_of(u):
    p = urllib.parse.unquote(urllib.parse.urlparse(u).path)
    return p[1:] if re.match(r"^/[A-Za-z]:", p) else p


class RustAnalyzer:
    def __init__(self, worktree, features="all", timeout=2400, toolchain=TOOLCHAIN):
        self.wt = os.path.abspath(worktree)
        self.features, self.timeout, self.toolchain = features, timeout, toolchain
        self.id, self.replies, self.texts, self.versions = 0, {}, {}, {}
        self.cv, self.quiet, self.dead = threading.Condition(), threading.Event(), False
        self.mismatches = []

    # --- the connection
    def __enter__(self):
        self.p = subprocess.Popen(["rustup", "run", self.toolchain, "rust-analyzer"], cwd=self.wt, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        threading.Thread(target=self._read, daemon=True).start()
        opts = {"cargo": {"features": self.features if self.features == "all" else [], "buildScripts": {"enable": False}},
                "procMacro": {"enable": True}, "checkOnSave": False, "cachePriming": {"enable": True}}
        self.request("initialize", {"processId": os.getpid(), "rootUri": uri(self.wt), "initializationOptions": opts,
                                    "capabilities": {"workspace": {"workspaceEdit": {"documentChanges": True}},
                                                     "experimental": {"serverStatusNotification": True}},
                                    "workspaceFolders": [{"uri": uri(self.wt), "name": "wt"}]}, 120)
        self.notify("initialized", {})
        if not self.quiet.wait(self.timeout):
            raise TimeoutError("rust-analyzer did not finish indexing in %d s" % self.timeout)
        if self.dead:
            raise RuntimeError("rust-analyzer exited while indexing")
        return self

    def __exit__(self, *exc):
        try:
            self.request("shutdown", None, 30)
            self.notify("exit", None)
        except Exception:
            pass
        if os.name == "nt":  # rust-analyzer's own children (cargo, the proc-macro server) hold the worktree's files
            subprocess.run(["taskkill", "/T", "/F", "/PID", str(self.p.pid)], capture_output=True)
        self.p.kill()
        self.p.wait()

    def _send(self, obj):
        body = json.dumps(obj).encode("utf-8")
        self.p.stdin.write(b"Content-Length: %d\r\n\r\n" % len(body) + body)
        self.p.stdin.flush()

    def _read(self):
        f = self.p.stdout
        while True:
            head = b""
            while not head.endswith(b"\r\n\r\n"):
                ch = f.read(1)
                if not ch:
                    with self.cv:
                        self.dead = True
                        self.cv.notify_all()
                    self.quiet.set()
                    return
                head += ch
            msg = json.loads(f.read(int(re.search(rb"Content-Length: (\d+)", head).group(1))))
            if "id" in msg and ("result" in msg or "error" in msg):
                with self.cv:
                    self.replies[msg["id"]] = msg
                    self.cv.notify_all()
            elif msg.get("method") == "experimental/serverStatus":
                if msg["params"].get("quiescent"):
                    self.quiet.set()
                else:
                    self.quiet.clear()
            elif "id" in msg and "method" in msg:
                self._send({"jsonrpc": "2.0", "id": msg["id"], "result": None})

    def request(self, method, params, timeout=600, retries=20):
        for attempt in range(retries):
            self.id += 1
            i = self.id
            self._send({"jsonrpc": "2.0", "id": i, "method": method, "params": params})
            with self.cv:
                if not self.cv.wait_for(lambda: i in self.replies or self.dead, timeout):
                    raise TimeoutError(method)
            if i not in self.replies:
                raise RuntimeError("rust-analyzer exited during " + method)
            r = self.replies.pop(i)
            if "error" not in r:
                return r["result"]
            if "content modified" in r["error"].get("message", "") and attempt + 1 < retries:
                time.sleep(0.5 + attempt * 0.25)  # the server is still analysing the last edit
                continue
            raise RuntimeError("%s: %s" % (method, r["error"].get("message")))

    def notify(self, method, params):
        self._send({"jsonrpc": "2.0", "method": method, "params": params})

    # --- files
    def text(self, rel):
        if rel not in self.texts:
            self.texts[rel] = open(os.path.join(self.wt, rel), encoding="utf-8", newline="").read()
        return self.texts[rel]

    def open(self, rel):
        if rel not in self.versions:
            self.versions[rel] = 1
            self.notify("textDocument/didOpen", {"textDocument": {"uri": uri(os.path.join(self.wt, rel)),
                                                                  "languageId": "rust", "version": 1, "text": self.text(rel)}})
        return uri(os.path.join(self.wt, rel))

    def fn_position(self, rel, name, near_line=None):
        lines = self.text(rel).split("\n")
        rx = re.compile(r"\bfn\s+(%s)\b" % re.escape(name))
        hits = [k for k, l in enumerate(lines) if rx.search(l)]
        if not hits or (near_line is None and len(hits) > 1):
            return None
        k = min(hits, key=lambda k: abs(k - near_line)) if near_line is not None else hits[0]
        m = rx.search(lines[k])
        return k, len(lines[k][:m.start(1)].encode("utf-16-le")) // 2

    # --- queries
    def references(self, rel, line, character, declaration=False):
        res = self.request("textDocument/references", {"textDocument": {"uri": self.open(rel)},
                                                        "position": {"line": line, "character": character},
                                                        "context": {"includeDeclaration": declaration}}) or []
        return [(os.path.relpath(path_of(r["uri"]), self.wt).replace("\\", "/"), r["range"]["start"]["line"],
                 r["range"]["start"]["character"]) for r in res]

    def rename(self, rel, line, character, new, retries=6):
        """The position is a `fn` definition, so "No references found" means the server answered from analysis not yet
        caught up with the last edits (the same rename succeeds on a fresh server): wait for it to settle and ask again."""
        for attempt in range(retries):
            try:
                return self.request("textDocument/rename", {"textDocument": {"uri": self.open(rel)},
                                                            "position": {"line": line, "character": character},
                                                            "newName": new})
            except RuntimeError as e:
                if "No references found" not in str(e) or attempt + 1 == retries:
                    raise
                time.sleep(2.0 * (attempt + 1))
                self.settle()

    def settle(self, timeout=600):
        """Wait until the server has re-analysed what it was sent and reports quiescent."""
        time.sleep(0.3)
        self.quiet.wait(timeout)

    def apply(self, edit, expect=None):
        per = {}
        for dc in edit.get("documentChanges") or []:
            if "textDocument" in dc:
                per.setdefault(dc["textDocument"]["uri"], []).extend(dc["edits"])
        for u, es in (edit.get("changes") or {}).items():
            per.setdefault(u, []).extend(es)
        n = 0
        for u, es in per.items():
            rel = os.path.relpath(path_of(u), self.wt)
            t = self.text(rel)

            def off(ln, ch):
                ls = t.split("\n")
                return sum(len(x) + 1 for x in ls[:ln]) + len(ls[ln].encode("utf-16-le")[:ch * 2].decode("utf-16-le"))

            for s0, s1, nt in sorted(((off(e["range"]["start"]["line"], e["range"]["start"]["character"]),
                                       off(e["range"]["end"]["line"], e["range"]["end"]["character"]), e["newText"])
                                      for e in es), reverse=True):
                if expect is not None and t[s0:s1] != expect and not t[s0:s1].endswith(expect):
                    self.mismatches.append("%s @%d: expected %r, found %r" % (rel, s0, expect, t[s0:s1][:60]))
                t = t[:s0] + nt + t[s1:]
                n += 1
            self.texts[rel] = t
            full = os.path.join(self.wt, rel)
            open(full + ".tmp", "w", encoding="utf-8", newline="").write(t)
            os.replace(full + ".tmp", full)
            self.open(rel)
            self.versions[rel] += 1
            self.notify("textDocument/didChange", {"textDocument": {"uri": uri(full), "version": self.versions[rel]},
                                                   "contentChanges": [{"text": t}]})
        self.settle()
        return n, len(per)
