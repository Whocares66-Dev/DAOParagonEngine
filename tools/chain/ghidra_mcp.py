"""A minimal client for the ghidra-dao MCP server (streamable HTTP at 127.0.0.1:8090/mcp), and the exe's facts read
through it, cached by address.

Used by packet.py and lint.py to get facts deterministically (a function's code, callees, callers, branches, indirect
sites, constants), so no agent decides what exists. Read-only: eval_python here only reads the program.

The cache is the exe's, not a run's: $CHAIN_CACHE, else %LOCALAPPDATA%/paragon-chain (facts/, funcs/, consts/,
slots/; port/ is port.py's records). Delete it, or bump FACTS_VERSION, when the Ghidra database is rebuilt in a way that
changes what is read (names are re-read with the facts)."""
import json
import os
import re
import time
import urllib.request

URL = os.environ.get("GHIDRA_MCP_URL", "http://127.0.0.1:8090/mcp")
FACTS_VERSION = 3
CACHE = os.environ.get("CHAIN_CACHE") or os.path.join(
    os.environ.get("LOCALAPPDATA") or os.path.join(os.path.expanduser("~"), ".cache"), "paragon-chain")


class Ghidra:
    def __init__(self, url=URL):
        self.url = url
        self.session = None
        self.next_id = 1
        self._initialize()

    def _post(self, payload, timeout=300):
        data = json.dumps(payload).encode("utf-8")
        headers = {"Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
        if self.session:
            headers["Mcp-Session-Id"] = self.session
        req = urllib.request.Request(self.url, data=data, headers=headers, method="POST")
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            sid = resp.headers.get("Mcp-Session-Id")
            if sid:
                self.session = sid
            body = resp.read().decode("utf-8")
            ctype = resp.headers.get("Content-Type", "")
        if not body.strip():
            return None
        if "text/event-stream" in ctype:
            last = None
            for line in body.splitlines():
                if line.startswith("data:"):
                    last = json.loads(line[5:].strip())
            return last
        return json.loads(body)

    def _initialize(self):
        self._post({"jsonrpc": "2.0", "id": self._id(), "method": "initialize",
                    "params": {"protocolVersion": "2025-03-26", "capabilities": {},
                               "clientInfo": {"name": "paragon-chain", "version": "0.2"}}})
        self._post({"jsonrpc": "2.0", "method": "notifications/initialized"})

    def _id(self):
        self.next_id += 1
        return self.next_id

    def tools(self):
        r = self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/list"})
        return [t["name"] for t in r["result"]["tools"]]

    @staticmethod
    def _text(r):
        parts = r["result"].get("content", [])
        return "".join(p.get("text", "") for p in parts if p.get("type") == "text")

    def call(self, name, timeout=900, **args):
        r = self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/call",
                        "params": {"name": name, "arguments": args}})
        if "error" in r:
            raise RuntimeError(r["error"])
        text = self._text(r)
        m = re.search(r"Task ID:\s*(\S+)", text)
        if m and re.search(r"Status:\s*(RUNNING|PENDING|QUEUED|SUBMITTED)", text) or "submitted for async" in text:
            return self._await(m.group(1), timeout)
        return text

    def _await(self, task, timeout):
        """Polls an async task until it leaves RUNNING, for at most `timeout` seconds."""
        deadline = time.time() + timeout
        while time.time() < deadline:
            time.sleep(0.5)
            text = self._text(self._post({"jsonrpc": "2.0", "id": self._id(), "method": "tools/call",
                                          "params": {"name": "get_task_status", "arguments": {"task_id": task}}}))
            m = re.search(r"Status:\s*(\w+)", text)
            if m and m.group(1).upper() in ("RUNNING", "PENDING", "QUEUED", "SUBMITTED"):
                continue
            if m and m.group(1).upper() in ("FAILED", "ERROR", "CANCELLED", "TIMEOUT"):
                raise RuntimeError("ghidra task %s %s: %s" % (task, m.group(1), text[-1500:]))
            return text
        raise TimeoutError("ghidra task %s still running after %d s" % (task, timeout))

    def py(self, script, timeout=600):
        """Runs a read-only script; its output is the JSON after the marker line."""
        text = self.call("eval_python", script=script, timeout_seconds=timeout, timeout=timeout + 60)
        if "@@JSON@@" not in text:
            raise RuntimeError("ghidra script gave no result: " + text[-2000:])
        return json.loads(text.split("@@JSON@@", 1)[1].strip().splitlines()[0])


# ---------------------------------------------------------------- the scripts (run inside Ghidra, read only)

COMMON = r"""
import json
from ghidra.util.task import TaskMonitor
from ghidra.program.model.scalar import Scalar
prog = currentProgram
fm = prog.getFunctionManager(); L = prog.getListing(); mem = prog.getMemory(); st = prog.getSymbolTable()

def hx(a):
    return '0x%08X' % a.getOffset()

def real(f):
    if f is not None and f.isThunk():
        t = f.getThunkedFunction(True)
        if t is not None:
            return t
    return f

def pointer(a):
    try:
        return toAddr(mem.getInt(a) & 0xFFFFFFFF)
    except Exception:
        return None

def label(a):
    s = st.getPrimarySymbol(a)
    return s.getName(True) if s is not None else ''

def in_body(f, a):
    return a is not None and f.getBody().contains(a)

def flow_targets(ins):
    # What a computed call or jump reaches as Ghidra knows it: functions, imports, or addresses inside the function.
    out = []
    for r in ins.getReferencesFrom():
        to = r.getToAddress()
        if to.isExternalAddress():
            s = st.getPrimarySymbol(to)
            out.append(('external', None, s.getName(True) if s else str(to)))
            continue
        g = fm.getFunctionAt(to)
        if g is not None:
            g = real(g)
            out.append(('external', None, g.getName(True)) if g.isExternal() else ('function', hx(g.getEntryPoint()), g.getName(True)))
            continue
        p = pointer(to) if r.getReferenceType().isData() else None
        g = real(fm.getFunctionAt(p)) if p is not None else None
        if g is not None:
            out.append(('external', None, g.getName(True)) if g.isExternal() else ('function', hx(g.getEntryPoint()), g.getName(True)))
        elif p is not None and p.isExternalAddress():
            out.append(('external', None, label(p)))
        else:
            out.append(('address', hx(to), label(to)))
    return out

def stats(f):
    f = real(f)
    if f.isExternal():
        return {'address': None, 'name': f.getName(True), 'external': True}
    n = cond = ind = 0
    lines = []
    for ins in L.getInstructions(f.getBody(), True):
        n += 1
        ft = ins.getFlowType()
        if ft.isConditional():
            cond += 1
        if ft.isComputed() and (ft.isCall() or ft.isJump()):
            t = flow_targets(ins)
            if not t or not all(k in ('function', 'external') or in_body(f, toAddr(a)) for k, a, _ in t):
                ind += 1
        if len(lines) < 17:
            lines.append('%s  %s' % (hx(ins.getAddress()), ins))
    calls = sorted(set(real(c).getName(True) for c in f.getCalledFunctions(TaskMonitor.DUMMY)))
    return {'address': hx(f.getEntryPoint()), 'name': f.getName(True), 'external': False, 'instructions': n,
            'conditional': cond, 'indirect': ind, 'calls': calls, 'listing': lines if n <= 16 else [],
            'callers': len(list(f.getCallingFunctions(TaskMonitor.DUMMY)))}
"""

FACTS = COMMON + r"""
def facts(addr):
    f = fm.getFunctionAt(toAddr(addr))
    if f is None:
        return None
    f = real(f)
    b = f.getBody()
    out = {'address': hx(f.getEntryPoint()), 'name': f.getName(True),
           'ranges': [[hx(r.getMinAddress()), hx(r.getMaxAddress())] for r in b.getAddressRanges()],
           'callees': [], 'callers': [], 'branches': [], 'indirect': [], 'instructions': 0}
    for c in sorted(f.getCalledFunctions(TaskMonitor.DUMMY), key=lambda x: x.getEntryPoint().getOffset()):
        s = stats(c)
        if c.isThunk():
            s['via_thunk'] = hx(c.getEntryPoint())
        if s.get('address') is None:
            s['address'] = hx(c.getEntryPoint()) if not c.isExternal() else c.getName(True)
        out['callees'].append(s)
    for c in sorted(f.getCallingFunctions(TaskMonitor.DUMMY), key=lambda x: x.getEntryPoint().getOffset()):
        out['callers'].append({'address': hx(c.getEntryPoint()), 'name': c.getName(True)})
    from ghidra.program.model.block import BasicBlockModel
    blocks = BasicBlockModel(prog).getCodeBlocksContaining(b, TaskMonitor.DUMMY)
    out['blocks'] = []
    while blocks.hasNext():
        out['blocks'].append(hx(blocks.next().getMinAddress()))
    out['blocks'].sort()
    for ins in L.getInstructions(b, True):
        out['instructions'] += 1
        ft = ins.getFlowType()
        if ft.isConditional():
            out['branches'].append({'address': hx(ins.getAddress()), 'ins': str(ins), 'kind': 'conditional'})
        if ft.isComputed() and (ft.isCall() or ft.isJump()):
            t = flow_targets(ins)
            internal = [x for x in t if x[0] == 'address' and in_body(f, toAddr(x[1]))]
            if ft.isJump() and internal:
                out['branches'].append({'address': hx(ins.getAddress()), 'ins': str(ins), 'kind': 'switch'})
                continue
            prev, p = [], ins
            for i in range(8):
                p = p.getPrevious()
                if p is None or not in_body(f, p.getAddress()):
                    break
                prev.append(str(p))
            out['indirect'].append({'site': hx(ins.getAddress()), 'ins': str(ins), 'kind': 'call' if ft.isCall() else 'jump',
                                    'prev': prev, 'known': [list(x) for x in t]})
    return out

print('@@JSON@@')
print(json.dumps(facts(@ARG@)))
"""

FUNCS = COMMON + r"""
res = {}
for a in @ARG@:
    g = fm.getFunctionAt(toAddr(a))
    if g is None:
        c = fm.getFunctionContaining(toAddr(a))
        res[a] = {'function': False, 'label': label(toAddr(a)), 'inside': hx(c.getEntryPoint()) if c else None}
    else:
        s = stats(g)
        s['function'] = True
        res[a] = s
print('@@JSON@@')
print(json.dumps(res))
"""

SLOTS = COMMON + r"""
res = []
for vt, slot in @ARG@:
    a = toAddr(vt).add(slot)
    p = pointer(a)
    g = fm.getFunctionAt(p) if p is not None else None
    res.append({'vtable': vt, 'slot': slot, 'label': label(toAddr(vt)), 'pointer': hx(p) if p is not None else None,
                'function': hx(real(g).getEntryPoint()) if g is not None and not real(g).isExternal() else None,
                'name': real(g).getName(True) if g is not None else None,
                'readable': mem.contains(a)})
print('@@JSON@@')
print(json.dumps(res))
"""

VTABLES = COMMON + r"""
res = {}
for cls in @ARG@:
    res[cls] = []
    for s in st.getSymbolIterator(cls + '::vftable*', True):
        if s.getName(True).startswith(cls + '::vftable'):
            res[cls].append([s.getName(True), hx(s.getAddress())])
print('@@JSON@@')
print(json.dumps(res))
"""

DUMP = COMMON + r"""
import struct
a = toAddr(@ARG@)
rows = []
for i in range(@N@):
    x = a.add(4 * i)
    if not mem.contains(x):
        break
    v = mem.getInt(x) & 0xFFFFFFFF
    va = toAddr('0x%08X' % v)  # by string: a value at or above 2**31 overflows a Java int
    g = fm.getFunctionAt(va) if mem.contains(va) else None
    f32 = struct.unpack('<f', struct.pack('<I', v))[0]
    rows.append({'at': hx(x), 'value': '0x%08X' % v, 'int': v - (1 << 32) if v >= 1 << 31 else v,
                 'float': f32, 'function': real(g).getName(True) if g is not None else None, 'label': label(x)})
print('@@JSON@@')
print(json.dumps({'label': label(a), 'rows': rows}))
"""

CONSTS = COMMON + r"""
import struct
def data_values(a):
    out = []
    try:
        v = mem.getInt(a) & 0xFFFFFFFF
        out.append(v - (1 << 32) if v >= 1 << 31 else v)
        out.append(struct.unpack('<f', struct.pack('<I', v))[0])
        out.append(mem.getShort(a)); out.append(mem.getByte(a))
        lo = v; hi = mem.getInt(a.add(4)) & 0xFFFFFFFF
        out.append(struct.unpack('<d', struct.pack('<II', lo, hi))[0])
    except Exception:
        pass
    return out

res = {}
for a in @ARG@:
    ad = toAddr(a)
    f = fm.getFunctionAt(ad)
    if f is None and L.getInstructionAt(ad) is not None:
        # An instruction inside a function stands for that function: `TEST byte ptr [ESP+0xc], 0x10` at 0x0070D63C
        # holds 0x10, which reading the instruction's bytes as data never finds.
        f = fm.getFunctionContaining(ad)
    vals = []
    if f is None:
        vals = data_values(ad)
        res[a] = {'function': False, 'values': vals}
        continue
    f = real(f)
    for ins in L.getInstructions(f.getBody(), True):
        for i in range(ins.getNumOperands()):
            for o in ins.getOpObjects(i):
                if isinstance(o, Scalar):
                    vals.append(o.getSignedValue()); vals.append(o.getUnsignedValue())
                    u = o.getUnsignedValue() & 0xFFFFFFFF
                    vals.append(struct.unpack('<f', struct.pack('<I', u))[0])
        for r in ins.getReferencesFrom():
            to = r.getToAddress()
            if r.getReferenceType().isData() and mem.contains(to) and fm.getFunctionAt(to) is None:
                vals.extend(data_values(to))
    res[a] = {'function': True, 'name': f.getName(True), 'values': vals}
print('@@JSON@@')
print(json.dumps(res))
"""


# ---------------------------------------------------------------- cached access

def _cache_path(kind, key):
    d = os.path.join(CACHE, kind)
    os.makedirs(d, exist_ok=True)
    # A class name can hold characters Windows refuses in a file name (a template's <...>, a namespace's ::), so each is
    # replaced: GraphicsStructures::ObjectNodeEmitterSprite<GraphicsStructures.SpriteParticle> failed to cache.
    return os.path.join(d, re.sub(r'[<>:"/\\|?*]', "_", key) + ".json")


def _cached(kind, key):
    p = _cache_path(kind, key)
    if os.path.isfile(p):
        with open(p, encoding="utf-8") as f:
            v = json.load(f)
        if v.get("version") == FACTS_VERSION:
            return v["value"]
    return None


def _store(kind, key, value):
    p = _cache_path(kind, key)
    tmp = p + ".%d.tmp" % os.getpid()
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump({"version": FACTS_VERSION, "value": value}, f)
    os.replace(tmp, p)


class Exe:
    """The exe's facts, from the cache or from Ghidra (one connection, opened when first needed)."""

    def __init__(self):
        self._g = None

    @property
    def g(self):
        if self._g is None:
            self._g = Ghidra()
        return self._g

    def facts(self, addr):
        v = _cached("facts", addr)
        if v is not None:
            return v or None
        f = self.g.py(FACTS.replace("@ARG@", repr(addr)))
        if f is not None:
            f["decompile"] = self.g.call("get_code", function=addr, format="decompiler")
            f["disassembly"] = self.g.call("get_code", function=addr, format="disassembly")
        _store("facts", addr, f or {})
        return f

    def _batch(self, kind, script, addrs):
        out, need = {}, []
        for a in addrs:
            v = _cached(kind, a)
            if v is None:
                need.append(a)
            else:
                out[a] = v
        if need:
            got = self.g.py(script.replace("@ARG@", repr(need)))
            for a, v in got.items():
                _store(kind, a, v)
                out[a] = v
        return out

    def funcs(self, addrs):
        """For each address: is it a function's entry, its name and size facts; else its label."""
        return self._batch("funcs", FUNCS, sorted(set(addrs)))

    def consts(self, addrs):
        """For each address: the numbers a function's instructions hold or read, or the values stored at data."""
        return self._batch("consts2", CONSTS, sorted(set(addrs)))  # consts2: an instruction address is its function

    def slots(self, pairs):
        """For each (vtable, slot offset): the pointer in the slot and the function it is."""
        out, need = {}, []
        for vt, slot in pairs:
            key = "%s+0x%X" % (vt, slot)
            v = _cached("slots", key)
            if v is None:
                need.append((vt, slot))
            else:
                out[(vt, slot)] = v
        if need:
            for v in self.g.py(SLOTS.replace("@ARG@", repr(need))):
                _store("slots", "%s+0x%X" % (v["vtable"], v["slot"]), v)
                out[(v["vtable"], v["slot"])] = v
        return out

    def vtables(self, classes):
        """For each class name: its vftable labels and addresses (the primary one, then those at base offsets)."""
        return self._batch("vtables", VTABLES, sorted(set(classes)))

    def dump(self, addr, n=24):
        v = _cached("dump", "%s-%d" % (addr, n))
        if v is None:
            v = self.g.py(DUMP.replace("@ARG@", repr(addr)).replace("@N@", str(n)))
            _store("dump", "%s-%d" % (addr, n), v)
        return v


if __name__ == "__main__":
    import sys
    if len(sys.argv) > 1:
        print(json.dumps(Exe().facts(sys.argv[1]), indent=1)[:6000])
    else:
        print(Ghidra().tools())
