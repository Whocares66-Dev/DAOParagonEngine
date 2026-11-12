"""The chain's mechanical rules: what is out of scope by name, and how two readings of one function are reconciled.

Two kinds of rule only, and never a tolerance:
- a canonicalisation that loses no meaning (344 is 0x158; an access is a set; a field path has one spelling);
- a settlement where the script reads the instruction itself (mnemonic, operand order, signedness, the immediate)
  and overrides a reader the instruction contradicts.
Everything else is a disagreement and fails the node. Offline: nothing here calls an agent or Ghidra.
"""
import copy
import re

# ---------------------------------------------------------------- scope by name (configurable lists, all here)

# The classes of the file-format readers DAOLib core does: the node is done at once with verdict `daolib`, no agent, and a
# citation of one counts as read where DAOLib names it (check_readings.py). Whole class names: a bare `Resource` matched
# any name with those letters first. `Resources::` is the resource manager, whose search order DAOLib's core reads.
DAOLIB_PREFIXES = ("Gff4::", "LocString::", "Resource::", "Resources::", "ResourceArray::", "ResourceHandle::",
                   "TalkTable::", "TwoDA::")


def daolib_owned(name):
    """Whether the function is a file-format reader DAOLib core does: chain.py stops it unread (`daolib-prefix`), and
    check_readings.py lets it be cited without a reading of its own where DAOLib's dev/ notes or core source name its
    address at the pinned commit. The one name rule for both."""
    return bool(name) and name.startswith(DAOLIB_PREFIXES)
# Names the chain does not descend into, like the stop-list's subsystems (regexes on the function's name).
STOP_NAMES = (r"^Online", r"(?i)telemetry", r"^Multithreading::", r"^ECString::")  # ECString: the engine's string class
# Maths routines: stopped as library, with the note naming glam's stand-in, unless one reads game data or a tuning
# constant (an absolute memory address in a non-flow instruction) or calls outside the library and maths.
MATHS_NAME = r"^(Quaternion|Matrix|Vector)\d*::"
GLAM_TYPE = {"Quaternion": "glam::Quat", "Matrix": "glam::Mat4", "Vector": "glam::Vec3"}
GLAM_FN = {"FromYawPitchRoll": "from_euler", "FromAxisAngle": "from_axis_angle", "Normalize": "normalize", "Dot": "dot",
           "Cross": "cross", "Length": "length", "Slerp": "slerp", "Lerp": "lerp", "Inverse": "inverse",
           "Transpose": "transpose", "Conjugate": "conjugate", "Determinant": "determinant", "Multiply": "mul",
           "LookAt": "look_at_rh", "Add": "add", "Subtract": "sub", "Scale": "mul"}
# Subsystems (dev/exe_ledger.csv) whose constructors and destructors are plumbing: auto-verdict `not-needed`.
PLUMBING_SUBSYSTEMS = ("Memory", "Multithreading", "Resources")
# The queue reads rules before plumbing: a function's subsystem class first, its depth second (the overseer, 2026-11-07:
# a priority queue, not a depth cap; what a budget leaves is deferred and listed, not cut).
SUBSYSTEM_RANK = {s: 0 for s in ("Game", "AI", "World", "Scripting", "Conversation", "GameModes", "Save")}
SUBSYSTEM_RANK.update({s: 1 for s in ("Animation", "Camera", "Input", "Messaging", "Physics", "GUI", "Audio", "Video",
                                      "Rendering", "App")})
SUBSYSTEM_RANK.update({s: 3 for s in ("Core", "Data", "Resources", "Network", "Tools", "Memory", "Multithreading")})


# Functions a standing rule defers: a failed reading of one blocks no path, and the report lists it apart, with the rule.
DEFERRED_BY_RULE = {
    "0x007B8ED0": "GUI::WriteHeroStatsXml is %s" % "a serialiser of vanilla's character format: Paragon must read vanilla's files, and writing vanilla's format waits until a round trip loses nothing (the user's saves rule, 2026-11-02); its reading is a field inventory for DAOLib's save notes, reconciled by section on the field list, not a port",
    "0x007BE490": "GUI::GUIPaperdoll::WriteCharFile is %s" % "a serialiser of vanilla's character format: Paragon must read vanilla's files, and writing vanilla's format waits until a round trip loses nothing (the user's saves rule, 2026-11-02); its reading is a field inventory for DAOLib's save notes, reconciled by section on the field list, not a port",
}


def rank(subsystem):
    """The queue class of a subsystem: 0 rules, 1 engine, 2 unknown, 3 plumbing."""
    return SUBSYSTEM_RANK.get(subsystem, 2)


def is_plumbing(node):
    """A node whose reading is spent on plumbing: a plumbing-class subsystem, or scoped out by name as library or stop."""
    return rank(node.get("subsystem")) == 3 or node.get("scope_rule") in ("library", "stop-name", "daolib-prefix")

VERDICTS_FAIL_NOTE = "different against equivalent or not-needed, and missing against anything else, fail"


def blank_answer(addr, name, verdict, summary, lacks=""):
    return {"address": addr, "name": name, "summary": summary, "branches": [], "fields": [], "callees": [],
            "indirect_calls": [], "paragon": [], "verdict": verdict,
            "daolib_handoff": {"core": "", "lacks": lacks}, "shader_handoff": {"family": "", "pass": ""},
            "differences": [], "inferred": []}


def is_ctor_dtor(name):
    parts = name.split("::")
    return "::~" in name or (len(parts) >= 2 and parts[-1] == parts[-2])


def reads_data(disassembly):
    """An absolute address in a non-flow instruction: a global, a table or a tuning constant is read."""
    for _, text in parse_dis(disassembly):
        m = text.split(None, 1)[0].upper()
        if m.startswith("J") or m == "CALL":
            continue
        if re.search(r"0x00[0-9a-f]{6}\b", text.lower()):
            return True
    return False


def glam_note(name):
    cls, _, fn = name.partition("::")
    t = GLAM_TYPE[re.sub(r"\d+$", "", cls)]
    leaf = fn.split("::")[-1]
    m = GLAM_FN.get(leaf)
    return "%s stands in for %s::%s" % (name, t, m) if m else "%s stands in for %s (method by name: %s)" % (name, t, leaf)


def scope(name, facts, subsystem, library_re):
    """None, or (kind, rule, note): kind is `stop`, `auto-daolib` or `auto-not-needed`; decided from the name alone,
    before an agent sees the function."""
    if daolib_owned(name):
        return "auto-daolib", "daolib-prefix", "name is a file-format reader DAOLib core does"
    for r in STOP_NAMES:
        if re.search(r, name):
            return "stop", "stop-name", "name matches %s" % r
    if re.match(MATHS_NAME, name):
        outside = [c["name"] for c in facts["callees"] if not (library_re.match(c["name"]) or re.match(MATHS_NAME, c["name"]))]
        if not reads_data(facts["disassembly"]) and not outside:
            return "stop", "maths", "library: " + glam_note(name)
        return None
    if is_ctor_dtor(name) and subsystem in PLUMBING_SUBSYSTEMS:
        return "auto-not-needed", "plumbing-ctor", "constructor or destructor in plumbing subsystem %s" % subsystem
    return None


# ---------------------------------------------------------------- disassembly

def parse_dis(text):
    out = []
    for line in (text or "").splitlines():
        m = re.match(r"^([0-9a-f]{8}): (.*)$", line.strip())
        if m:
            out.append((int(m.group(1), 16), m.group(2).strip()))
    return out


def split_ins(text):
    t = re.sub(r"^(LOCK|REP|REPE|REPNE|REPZ|REPNZ)\s+", "", text, flags=re.I)
    parts = t.split(None, 1)
    ops = re.split(r",(?![^\[]*\])", parts[1]) if len(parts) > 1 else []
    return parts[0].upper(), [o.strip() for o in ops]


def imm_of(op):
    if re.fullmatch(r"-?0x[0-9a-f]+", op, re.I):
        return int(op, 16)
    if re.fullmatch(r"-?\d+", op):
        return int(op)
    return None


FLAG_SETTERS = {"CMP", "TEST", "SUB", "AND", "OR", "XOR", "ADD", "INC", "DEC", "NEG", "SHL", "SHR", "SAR", "SAL", "ROL", "ROR",
                "ADC", "SBB", "BT"}
FLOATS = {"UCOMISS", "COMISS", "UCOMISD", "COMISD", "FCOM", "FCOMP", "FCOMPP", "FUCOM", "FUCOMP", "FUCOMPP", "FNSTSW", "FSTSW",
          "SAHF", "FCOMI", "FCOMIP", "FUCOMI", "FUCOMIP"}
JMAP = {"JZ": "eq", "JE": "eq", "JNZ": "ne", "JNE": "ne", "JA": "a", "JNBE": "a", "JAE": "ae", "JNB": "ae", "JNC": "ae",
        "JB": "b", "JNAE": "b", "JC": "b", "JBE": "be", "JNA": "be", "JG": "g", "JNLE": "g", "JGE": "ge", "JNL": "ge",
        "JL": "l", "JNGE": "l", "JLE": "le", "JNG": "le"}
CMPOP = {"eq": "==", "ne": "!=", "a": ">", "ae": ">=", "b": "<", "be": "<=", "g": ">", "ge": ">=", "l": "<", "le": "<="}
INVERSE = {"eq": "ne", "ne": "eq", "a": "be", "be": "a", "ae": "b", "b": "ae", "g": "le", "le": "g", "ge": "l", "l": "ge"}


def flag_setter(dis, addr):
    """The index of the instruction that sets the flags the conditional jump at addr reads, within 8 before it and with
    no call, return or jump between; None when there is none or a float compare sets them."""
    idx = {a: i for i, (a, _) in enumerate(dis)}
    i = idx.get(addr)
    if i is None or (JMAP.get(split_ins(dis[i][1])[0]) is None and split_ins(dis[i][1])[0] not in ("JP", "JPE", "JNP", "JPO")):
        return None
    for j in range(i - 1, max(-1, i - 9), -1):
        m, _ = split_ins(dis[j][1])
        if m in FLOATS:
            return None
        if m in FLAG_SETTERS:
            return j
        if m == "CALL" or m == "RET" or m.startswith("J"):
            return None
    return None


MIRROR = {">": "<", "<": ">", ">=": "<=", "<=": ">="}


# Instructions whose flags are those of a difference or a comparison of exactly two operands: what the jump tests is
# "a - b is zero" (a == b) or "a - b is nonzero" (a != b). TEST is not here: it ANDs, it does not subtract.
DIFF_SETTERS = {"CMP", "SUB", "SUBPS", "SUBSS", "SUBPD", "SUBSD", "FSUB", "FSUBP", "FSUBR", "FSUBRP", "FISUB", "FISUBR",
                "FCOM", "FCOMP", "FCOMPP", "FUCOM", "FUCOMP", "FUCOMPP", "FCOMI", "FCOMIP", "FUCOMI", "FUCOMIP", "UCOMISS",
                "COMISS", "UCOMISD", "COMISD", "CMPSB", "CMPSW", "CMPSD", "SCASB", "SCASW"}
WORDED = {"zero": "==", "nonzero": "!="}  # the same fact over the same pair when a difference sets the flags
NEGATED_OP = re.compile(r"^\s*(?:not|!)\s*\(?\s*(<=|>=|<|>|==|!=)\s*\)?\s*$", re.I)
NOT_OP = {"<": ">=", ">": "<=", "<=": ">", ">=": "<", "==": "!=", "!=": "=="}


def difference_site(dis, addr):
    """True when the conditional jump at addr tests the flags of a comparison or difference: a DIFF_SETTERS instruction
    within 10 before it, nothing between that is a call, a return or an unconditional jump (the FNSTSW / TEST AH / JP of a
    float compare and the REPE of a string compare are part of the pattern)."""
    idx = {a: i for i, (a, _) in enumerate(dis)}
    i = idx.get(addr)
    if i is None:
        return False
    mn = split_ins(dis[i][1])[0]
    if not mn.startswith("J") or mn == "JMP":
        return False
    for j in range(i - 1, max(-1, i - 11), -1):
        m = split_ins(dis[j][1])[0].split(".")[0]
        if m in DIFF_SETTERS:
            return True
        if m in ("CALL", "RET", "JMP"):
            return False
    return False


# The 32-bit registers and the narrower names that write part of them.
REGISTER_FAMILY = {r: {r, r[1:], r[1] + "l", r[1] + "h"} if r[1] in "abcd" else {r, r[1:]}
                   for r in ("eax", "ebx", "ecx", "edx", "esi", "edi", "ebp", "esp")}
# Instructions that write a register they do not name as their first operand.
IMPLICIT_WRITERS = {"CDQ", "CWD", "MUL", "IMUL", "DIV", "IDIV", "CPUID", "RDTSC", "XCHG", "XADD", "CMPXCHG", "LODSB",
                    "LODSW", "LODSD", "MOVSB", "MOVSW", "MOVSD", "STOSB", "STOSW", "STOSD", "SCASB", "SCASW", "SCASD",
                    "CMPSB", "CMPSW", "CMPSD", "POPAD", "LEAVE", "ENTER"}


def zero_compared(dis, addr):
    """The zero a CMP feeding the jump at addr compares with, or None: the operand that is an immediate 0, or a
    register whose last write in the 10 instructions before the CMP zeroes it (XOR r,r / SUB r,r / MOV r,0), nothing
    between being a call, a return, a jump, an implicit register writer or another write to any part of it. Returns
    the register's name (lower case) or "0". Such a CMP is a test against zero: what a reader names '!=' or '==' over
    the other operand alone is 'nonzero' or 'zero'."""
    idx = {a: i for i, (a, _) in enumerate(dis)}
    i = idx.get(addr)
    if i is None or not split_ins(dis[i][1])[0].startswith("J"):
        return None
    for j in range(i - 1, max(-1, i - 11), -1):
        mn, ops = split_ins(dis[j][1])
        mn = mn.split(".")[0]
        if mn in ("CALL", "RET", "JMP"):
            return None
        if mn not in DIFF_SETTERS and mn != "TEST":
            continue
        if mn != "CMP" or len(ops) != 2:
            return None
        for op in ops:
            if imm_of(op) == 0:
                return "0"
        for op in ops:
            reg = op.lower()
            fam = REGISTER_FAMILY.get(reg)
            if fam is None:
                continue
            for k in range(j - 1, max(-1, j - 11), -1):
                m2, o2 = split_ins(dis[k][1])
                m2 = m2.split(".")[0]
                if m2 in ("CALL", "RET", "JMP") or m2 in IMPLICIT_WRITERS or m2.startswith("J"):
                    break
                if not o2 or o2[0].lower() not in fam:
                    continue
                if o2[0].lower() == reg and ((m2 in ("XOR", "SUB") and len(o2) == 2 and o2[1].lower() == reg)
                                             or (m2 == "MOV" and len(o2) == 2 and imm_of(o2[1]) == 0)):
                    return reg
                break
        return None
    return None


# Instructions that leave the flags alone: the ones a jump's flag setter may be separated from it by.
FLAG_NEUTRAL = {"MOV", "MOVZX", "MOVSX", "LEA", "PUSH", "POP", "NOP", "XCHG", "CDQ", "CWD", "CBW", "CWDE"}
LOADS = {"MOV", "MOVZX", "MOVSX"}


def flag_writer_before(dis, addr):
    """The index of the instruction that sets the flags the conditional jump at addr reads, found by walking back over
    FLAG_NEUTRAL instructions only; None when anything else comes first, when a branch from inside the function lands
    between the setter and the jump (the flags then have two sources), or when the setter is further than 10 back."""
    idx = {a: i for i, (a, _) in enumerate(dis)}
    i = idx.get(addr)
    if i is None or not split_ins(dis[i][1])[0].startswith("J"):
        return None
    targets = set()
    for _, t in dis:
        m, o = split_ins(t)
        if m.startswith("J") and o and imm_of(o[0]) is not None:
            targets.add(imm_of(o[0]))
    for j in range(i - 1, max(-1, i - 11), -1):
        if dis[j + 1][0] in targets:
            return None
        m = split_ins(dis[j][1])[0]
        if m in FLAG_SETTERS or m in DIFF_SETTERS:
            return j
        if m not in FLAG_NEUTRAL:
            return None
    return None


def compares_no_zero(dis, addr):
    """True when the jump at addr tests a CMP (found by flag_writer_before) of two operands none of which is zero: no
    immediate 0, and each register operand was loaded (MOV / MOVZX / MOVSX) from a non-zero source within the 10
    instructions before the CMP, with nothing between that is a call, a jump or an implicit writer. A reader's const:0
    over '==' or '!=' is then not an operand of this CMP. False when unsure."""
    j = flag_writer_before(dis, addr)
    if j is None:
        return False
    mn, ops = split_ins(dis[j][1])
    if mn != "CMP" or len(ops) != 2 or any(imm_of(o) == 0 for o in ops):
        return False
    for op in ops:
        reg = op.lower()
        fam = next((f for f in REGISTER_FAMILY.values() if reg in f), None)
        if fam is None:
            if "[" in reg:
                continue
            return False
        for k in range(j - 1, max(-1, j - 11), -1):
            m2, o2 = split_ins(dis[k][1])
            if m2 in ("CALL", "RET", "JMP") or m2 in IMPLICIT_WRITERS or m2.startswith("J"):
                return False
            if not o2 or o2[0].lower() not in fam:
                continue
            if m2 in LOADS and len(o2) == 2 and imm_of(o2[1]) != 0 and o2[1].lower() not in fam:
                break
            return False
        else:
            return False
    return True


# ---------------------------------------------------------------- float compares
# A float compare leaves one of four outcomes of `a ? b` in the status word (x87: C3 C2 C0 in AH after FNSTSW AX) or in
# the flags (FCOMI, COMISS, UCOMISS, or FNSTSW AX / SAHF): greater G, less L, equal E, unordered U (a NaN). The jump (or
# the TEST AH, mask before it) selects a set of them; the operator is the set's name over the ordered outcomes, a NaN
# taking whichever way the instruction sends it (readers write `<=` for the jump that also takes a NaN).
FLOAT_COMPARES = {"FCOM", "FCOMP", "FCOMPP", "FUCOM", "FUCOMP", "FUCOMPP", "FTST"}
FLAGS_COMPARES = {"UCOMISS", "COMISS", "UCOMISD", "COMISD", "FCOMI", "FCOMIP", "FUCOMI", "FUCOMIP"}
# (ZF, PF, CF) of each outcome, as FCOMI/COMISS set them and SAHF loads them from C3, C2, C0.
OUTCOME_FLAGS = {"G": (0, 0, 0), "L": (0, 0, 1), "E": (1, 0, 0), "U": (1, 1, 1)}
# AH after FNSTSW AX of each outcome: C0 is bit 0, C2 bit 2, C3 bit 6.
OUTCOME_AH = {"G": 0x00, "L": 0x01, "E": 0x40, "U": 0x45}
ORDERED_OP = {frozenset("G"): ">", frozenset("GE"): ">=", frozenset("L"): "<", frozenset("LE"): "<=", frozenset("E"): "==",
              frozenset("GL"): "!="}
# Jumps on the unsigned and equality flags a float compare sets (the signed ones say nothing about it).
JUMP_OF_FLAGS = {"JZ": lambda z, p, c: z, "JE": lambda z, p, c: z, "JNZ": lambda z, p, c: not z, "JNE": lambda z, p, c: not z,
                 "JA": lambda z, p, c: not c and not z, "JNBE": lambda z, p, c: not c and not z,
                 "JAE": lambda z, p, c: not c, "JNB": lambda z, p, c: not c, "JNC": lambda z, p, c: not c,
                 "JB": lambda z, p, c: c, "JNAE": lambda z, p, c: c, "JC": lambda z, p, c: c,
                 "JBE": lambda z, p, c: c or z, "JNA": lambda z, p, c: c or z,
                 "JP": lambda z, p, c: p, "JPE": lambda z, p, c: p, "JNP": lambda z, p, c: not p, "JPO": lambda z, p, c: not p}
EAX_NAMES = {"eax", "ax", "ah", "al"}


def float_ops(taken):
    """The operators the ordered outcomes the jump takes are named by (the operator and its mirror), or None."""
    op = ORDERED_OP.get(frozenset(taken))
    if op is None:
        return None
    return {op, MIRROR.get(op, op)} | {"==": {"zero"}, "!=": {"nonzero"}}.get(op, set())


def float_info(dis, i):
    """branch_info for the jump at index i when a float compare sets what it tests: FCOM/FUCOM/FTST then FNSTSW AX and
    TEST AH, mask (or SAHF), or FCOMI / COMISS / UCOMISS directly. None when the pattern is not exactly that."""
    jm = split_ins(dis[i][1])[0]
    jump = JUMP_OF_FLAGS.get(jm)
    if jump is None:
        return None
    j = i - 1
    while j >= 0 and j > i - 16:
        m, ops = split_ins(dis[j][1])
        m = m.split(".")[0]
        if m in FLAGS_COMPARES:
            def taken(o):
                return bool(jump(*map(bool, OUTCOME_FLAGS[o])))
            cmp_at = j
            break
        if m == "SAHF" or (m == "TEST" and len(ops) == 2 and ops[0].lower() in ("ah", "ax") and imm_of(ops[1]) is not None):
            if m == "TEST":
                mask = imm_of(ops[1])
                if ops[0].lower() == "ax":
                    if mask & 0xFF:
                        return None
                    mask >>= 8
                if mask > 0xFF:
                    return None

                def taken(o, mask=mask):
                    res = OUTCOME_AH[o] & mask
                    return bool(jump(res == 0, bin(res).count("1") % 2 == 0, False))
            else:
                def taken(o):
                    return bool(jump(*map(bool, OUTCOME_FLAGS[o])))
            # back to the FNSTSW AX, nothing between writing AX (an FLD there does not), then back to the compare
            k = j - 1
            while k >= 0 and k > j - 8:
                m2, o2 = split_ins(dis[k][1])
                if m2 in ("FNSTSW", "FSTSW") and o2 and o2[0].lower() == "ax":
                    break
                if m2 in ("CALL", "RET") or m2.startswith("J") or m2 in IMPLICIT_WRITERS                         or (o2 and o2[0].lower() in EAX_NAMES) or m2 in FLAGS_COMPARES:
                    return None
                k -= 1
            else:
                return None
            if k < 0 or split_ins(dis[k][1])[0] not in ("FNSTSW", "FSTSW"):
                return None
            c = k - 1
            while c >= 0 and c > k - 8:
                m3 = split_ins(dis[c][1])[0].split(".")[0]
                if m3 in FLOAT_COMPARES:
                    break
                if m3 in ("CALL", "RET") or m3.startswith("J") or m3.startswith("F") or m3 in FLAGS_COMPARES:
                    return None
                c -= 1
            else:
                return None
            if c < 0:
                return None
            cmp_at = c
            break
        if m in ("CALL", "RET") or m.startswith("J") or m in FLAG_SETTERS or m in FLOATS:
            return None
        j -= 1
    else:
        return None
    taken_set = {o for o in "GLE" if taken(o)}
    other = {o for o in "GLE"} - taken_set
    acc, neg = float_ops(taken_set), float_ops(other)
    if acc is None:
        return None
    return {"acc": acc, "neg": neg or set(), "imms": [], "ins": dis[i][1], "flag": dis[cmp_at][1], "float": True}


def branch_info(dis, addr):
    """What the instruction states about the jump at addr: the operators it can be read as when taken, those of its
    inverse, and the nonzero immediates of the CMP or TEST that sets its flags. None when the instruction cannot be
    settled mechanically (not a plain integer CMP or TEST directly feeding it, or a float compare)."""
    idx = {a: i for i, (a, _) in enumerate(dis)}
    i = idx.get(addr)
    if i is None:
        return None
    mn, _ = split_ins(dis[i][1])
    fi = float_info(dis, i)
    if fi is not None:
        return fi
    kind = JMAP.get(mn)
    if kind is None:
        return None
    f = None
    for j in range(i - 1, max(-1, i - 9), -1):
        m, _ = split_ins(dis[j][1])
        if m in FLOATS:
            return None
        if m in FLAG_SETTERS:
            f = j
            break
        if m == "CALL" or m == "RET" or m.startswith("J"):
            return None
    if f is None:
        return None
    for j in range(max(0, f - 3), f):
        if split_ins(dis[j][1])[0] in FLOATS:
            return None
    fm, ops = split_ins(dis[f][1])
    if fm == "TEST" and len(ops) == 2 and ops[0].lower() == ops[1].lower() and kind in ("eq", "ne"):
        # SETcc r8 / TEST r8,r8 / Jcc: the jump is the SETcc's comparison, kept by JNZ and inverted by JZ.
        for j in range(f - 1, max(-1, f - 4), -1):
            sm, sops = split_ins(dis[j][1])
            if sm.startswith("SET") and sops and sops[0].lower() == ops[0].lower():
                cond = JMAP.get("J" + sm[3:])
                inner = branch_info(dis[:j] + [(dis[i][0], ("J" + sm[3:]) + " 0x0")], dis[i][0]) if cond else None
                if inner:
                    byte = {"ne": "nonzero", "eq": "zero"}[kind]
                    acc = inner["acc"] if kind == "ne" else inner["neg"]
                    neg = inner["neg"] if kind == "ne" else inner["acc"]
                    return {"acc": acc | {byte}, "neg": neg | ({"zero"} if byte == "nonzero" else {"nonzero"}),
                            "imms": inner["imms"], "ins": dis[i][1], "flag": inner["flag"], "setcc": ops[0].lower()}
                break
            if sm in FLAG_SETTERS or sm == "CALL" or sm.startswith("J"):
                break
    if fm in ("ADD", "SUB", "AND", "OR", "XOR", "INC", "DEC", "NEG") and kind in ("eq", "ne"):
        # The result compared with zero.
        z = {"eq": {"==", "zero"}, "ne": {"!=", "nonzero"}}
        return {"acc": z[kind], "neg": z[INVERSE[kind]], "imms": [], "ins": dis[i][1], "flag": dis[f][1]}
    if fm not in ("CMP", "TEST") or len(ops) != 2:
        return None
    a, b = imm_of(ops[0]), imm_of(ops[1])
    zero = fm == "TEST" or a == 0 or b == 0

    def accepted(k):
        s = {CMPOP[k]}
        if zero:
            if k == "eq" or (k == "be" and b == 0 and fm == "CMP"):
                s.add("zero")
            if k == "ne" or (k == "a" and b == 0 and fm == "CMP"):
                s.add("nonzero")
        if fm == "TEST":
            s |= {"eq": {"zero"}, "ne": {"nonzero"}}.get(k, set())
        return s
    return {"acc": accepted(kind), "neg": accepted(INVERSE[kind]),
            "imms": sorted({x for x in (a, b) if x not in (None, 0)}), "ins": dis[i][1], "flag": dis[f][1]}


RMW = {"ADD", "SUB", "AND", "OR", "XOR", "INC", "DEC", "NEG", "NOT", "SHL", "SHR", "SAR", "SAL", "ROL", "ROR", "ADC", "SBB",
       "XCHG", "XADD", "CMPXCHG", "BTS", "BTR", "BTC"}


def access_of(m, k):
    if k == 0 and (m.startswith(("MOV", "SET", "FST", "FIST", "FNST", "STMXCSR")) or m == "POP") and m != "MOVSX":
        return {"write"}
    if k == 0 and m in RMW:
        return {"read", "write"}
    return {"read"}


def mem_parts(content):
    parts = [p.strip() for p in re.split(r"\+", content.lower().replace(" ", ""))]
    regs = [p for p in parts if re.fullmatch(r"[a-z]{2,3}(\*\d)?", p)]
    disp = [int(p, 16) for p in parts if re.fullmatch(r"0x[0-9a-f]+", p)]
    return regs, disp


def access_events(dis):
    """[(is_global, offset, {accesses}, how)] the body shows. `direct`: a memory operand off a register (not ESP or EBP)
    at its displacement, or an absolute address for a global. `path`: a displacement added to what a register holds after
    LEA reg, [base + a] (or ADD, or a MOV of such a register): +0x190 then +4 is +0x194. The path is tracked straight-line
    and forgotten at a call (for the scratch registers), at any other write to the register and at a jump target."""
    targets = set()
    for _, text in dis:
        m, ops = split_ins(text)
        if m.startswith("J") and ops and re.fullmatch(r"0x[0-9a-f]+", ops[0].lower()):
            targets.add(int(ops[0], 16))
    ev, held = [], {}
    for addr, text in dis:
        if addr in targets:
            held.clear()
        m, ops = split_ins(text)
        for k, o in enumerate(ops):
            c = re.search(r"\[([^\]]*)\]", o)
            if not c or m == "LEA":
                continue
            regs, disp = mem_parts(c.group(1))
            acc = access_of(m, k)
            for d in disp:
                ev.append((True, d, acc, "direct"))
            names = [r.split("*")[0] for r in regs]
            if names and "esp" not in names and "ebp" not in names:
                ev.append((False, sum(disp) if len(disp) == 1 else (disp[0] if disp else 0), acc, "direct"))
            if len(regs) == 1 and "*" not in regs[0] and regs[0] in held:
                ev.append((False, held[regs[0]] + sum(disp), acc, "path"))
        dest = ops[0].lower() if ops and re.fullmatch(r"[a-z]{3}", ops[0].lower()) else None
        if m == "CALL":
            for r in ("eax", "ecx", "edx"):
                held.pop(r, None)
        elif m == "LEA" and dest and len(ops) == 2:
            c = re.search(r"\[([^\]]*)\]", ops[1])
            regs, disp = mem_parts(c.group(1)) if c else ([], [])
            if len(regs) == 1 and "*" not in regs[0] and regs[0] not in ("esp", "ebp"):
                held[dest] = held.get(regs[0], 0) + sum(disp)
            else:
                held.pop(dest, None)
        elif m == "MOV" and dest and len(ops) == 2 and ops[1].lower() in held:
            held[dest] = held[ops[1].lower()]
        elif m == "ADD" and dest in held and len(ops) == 2 and imm_of(ops[1]) is not None:
            held[dest] += imm_of(ops[1])
        elif dest and m not in ("CMP", "TEST", "PUSH"):
            held.pop(dest, None)
    return ev


def trivial_listings(facts):
    """(callee address, name, parsed listing) of each callee whose whole body Ghidra gave: at most 12 instructions, no
    conditional branch, no indirect call."""
    out = []
    for c in (facts or {}).get("callees", []):
        if c.get("listing") and not c.get("conditional") and not c.get("indirect"):
            body = []
            for l in c["listing"]:
                m = re.match(r"^0x([0-9a-f]+)\s+(.*)$", l.strip(), re.I)
                if m:
                    body.append((int(m.group(1), 16), m.group(2)))
            out.append((c["address"], c["name"], body))
    return out


def confirmed_access(dis, glob, off, facts=None):
    """{access: how} the function's disassembly shows at a field: directly, along an address path, or in a trivial callee's
    body (the callee named)."""
    got = {}
    sources = [(0, "this function", access_events(dis))] + \
              [(2, "trivial callee %s %s" % (a, n), access_events(b)) for a, n, b in trivial_listings(facts)]
    for rank, src, ev in sources:
        for g, o, acc, how in ev:
            if g == glob and o == off:
                key = rank if how == "direct" else (1 if rank == 0 else 3)
                label = src if how == "direct" else "a path sum in " + src
                for x in acc:
                    if x not in got or got[x][0] > key:
                        got[x] = (key, label)
    return {x: v[1] for x, v in got.items()}


# ---------------------------------------------------------------- the two readings

def hexint(s):
    s = str(s or "").strip().lower()
    m = re.search(r"0x([0-9a-f]+)", s)
    if m:
        return int(m.group(1), 16)
    m = re.search(r"\d+", s)
    return int(m.group(0)) if m else None


def hexaddr(a):
    return "0x%08X" % int(str(a).strip(), 16)


def canon_op(s):
    s = re.sub(r"\s+", "", s.lower())
    m = re.fullmatch(r"const:(-?)(0x[0-9a-f]+|\d+|null|false|true)", s)
    if m:
        v = m.group(2)
        n = {"null": 0, "false": 0, "true": 1}.get(v)
        if n is None:
            n = int(v, 16) if v.startswith("0x") else int(v)
        return "const:%d" % (-n if m.group(1) else n)
    s = re.sub(r"0x0*([0-9a-f]+)", r"0x\1", s)
    return re.sub(r"^.*(?=\+0x[0-9a-f]+$)", "", s)  # a field path by its last field, whatever object it was reached from


def canon_branch(b, oper=None):
    oper = oper or b["operator"]
    ops = {canon_op(o) for o in b["operands"]}
    if oper in ("!=", "==") and "const:0" in ops:
        oper, ops = {"!=": "nonzero", "==": "zero"}[oper], ops - {"const:0"}
    elif oper in ("zero", "nonzero"):
        ops -= {"const:0"}
    return oper, frozenset(ops)


def is_const(o):
    return o.startswith("const:")


def access_set(acc):
    return {"read": {"read"}, "write": {"write"}, "read-write": {"read", "write"}}[acc]


NO_CALLER_RE = re.compile(r"\b(no callers?|never called|nothing (calls|reads)|dead code|unused|unreachable)\b", re.I)


def cites_shim(X, source):
    """The reader's Paragon citation is DAOLib's shim or core: a file under native/ or crates/daolib-sys, or a line that
    calls a shim function (a dl_ name on the line)."""
    for p in X["paragon"]:
        f = p["file"].replace("\\", "/")
        if f.startswith(("native/", "crates/daolib-sys")):
            return True
        text = (source(p["file"], p["line"]) if source else "") or ""
        if re.search(r"\bdl_\w+", text) or re.search(r"\bdl_\w+", p.get("what", "")):
            return True
    return False


def settle_verdict(A, B, facts=None, source=None):
    """(verdict or None, note). Settled by rule, in the report as such:
    - daolib with equivalent: daolib, only when the equivalent reader cites the shim (native/, daolib-sys, a dl_ call);
    - not-needed with equivalent: by Ghidra's caller count. No callers and the not-needed reason is no caller: not-needed
      (Paragon carries code vanilla never runs). Callers and the equivalent reader cites code: equivalent. Else fail;
    - every other pair, any including `different`, fails."""
    va, vb = A["verdict"], B["verdict"]
    if va == vb:
        return va, None
    pair = {va, vb}
    if pair == {"daolib", "equivalent"}:
        eq = A if va == "equivalent" else B
        if cites_shim(eq, source):
            return "daolib", "daolib with equivalent, settled by rule: the equivalent reader cites the shim, so DAOLib does the work"
        return None, None
    if pair == {"not-needed", "equivalent"}:
        nn, eq = (A, B) if va == "not-needed" else (B, A)
        callers = None if not facts or "callers" not in facts else len(facts["callers"])
        if callers == 0 and NO_CALLER_RE.search(nn["summary"] or ""):
            return "not-needed", ("not-needed with equivalent, settled by rule: Ghidra lists no caller and the reason is no caller" +
                                  ("; Paragon carries code vanilla never runs" if eq["paragon"] else ""))
        if callers and eq["paragon"]:
            return "equivalent", "not-needed with equivalent, settled by rule: Ghidra lists %d callers and the equivalent reader cites code" % callers
    return None, None


WIDTH = {"float": 1, "double": 4, "dword": 0, "word": 2, "byte": 3}  # index into the consts reader's data values


def window_memory(dl, site, before=6):
    """{address: width} of the absolute memory operands of the jump's flag setter and the `before` instructions ahead of it."""
    i = flag_setter(dl, site)
    if i is None:
        return {}
    out = {}
    for _, text in dl[max(0, i - before):i + 1]:
        for m in re.finditer(r"(?i)\b(float|double|dword|word|byte)?\s*(?:ptr\s*)?\[0x([0-9a-f]{6,8})\]", text):
            out["0x%08X" % int(m.group(2), 16)] = (m.group(1) or "dword").lower()
    return out


def operand_number(o):
    """A reader's constant operand as a number, or None: const:N, const:0.25, imm:65, or a bare number."""
    m = re.fullmatch(r"(?:const:|imm:)?(-?(?:0x[0-9a-f]+|\d+(?:\.\d*)?(?:e-?\d+)?))f?", o.strip().lower())
    if not m:
        return None
    v = m.group(1)
    return float(int(v, 16)) if v.lstrip("-").startswith("0x") else float(v)


def operand_address(o):
    m = re.search(r"(?i)0x([0-9a-f]{6,8})\b", o)
    return "0x%08X" % int(m.group(1), 16) if m else None


def settle_memory(xo, yo, mem, values):
    """Which side's differing operands are the instruction's: 'x', 'y', 'both' (one operand two ways), or None."""
    if not mem or values is None:
        return None
    stored = {}
    for addr, width in mem.items():
        vals = (values(addr) or {}).get("values") or []
        if len(vals) > WIDTH[width]:
            stored[addr] = vals[WIDTH[width]]

    def fits(ops):
        for o in ops:
            ad = operand_address(o)
            if ad in mem:
                continue
            n = operand_number(o)
            if n is None or not any(abs(n - v) <= 1e-6 * max(1.0, abs(v)) for v in stored.values()):
                return False
        return True
    fx, fy = fits(xo), fits(yo)
    return "both" if fx and fy else "x" if fx else "y" if fy else None


def compare(a, b, facts, source=None, values=None):
    """Reconcile two readings (answer, derived) of one function. Returns (disagreements, answer A, answer B, notes):
    the disagreements are (what, A, B) and the node fails when there are any; the answers are copies with the
    settlements applied, ready to merge; the notes are (rule, text) for each settlement."""
    A, B = copy.deepcopy(a[0]), copy.deepcopy(b[0])
    dis, notes = [], []
    dl = parse_dis(facts.get("disassembly") if facts else "")

    v, note = settle_verdict(A, B, facts, source)
    if v is None:
        dis.append(("verdict", A["verdict"], B["verdict"]))
    elif note:
        notes.append(("verdict", note))
        src = A if A["verdict"] == v else B
        for X in (A, B):
            X["verdict"], X["daolib_handoff"] = v, copy.deepcopy(src["daolib_handoff"])

    # Fields: a field's accesses are a set. What one reader saw and the other did not is accepted only when the
    # disassembly shows that access at that offset; a reader's access nothing in the body shows fails.
    def fkey(f):
        return f["object"].strip().lower() == "global", hexint(f["offset"])
    fa, fb = {}, {}
    for X, d in ((A, fa), (B, fb)):
        for f in X["fields"]:
            e = d.setdefault(fkey(f), {"f": f, "acc": set()})
            e["acc"] |= access_set(f["access"])
    merged = []
    for k in sorted(set(fa) | set(fb), key=lambda t: (t[0], t[1] or 0)):
        x, y = fa.get(k), fb.get(k)
        sx, sy = (x["acc"] if x else set()), (y["acc"] if y else set())
        base = (x or y)["f"]
        if sx != sy:
            ok = confirmed_access(dl, k[0], k[1], facts)
            lost = sorted((sx ^ sy) - set(ok))
            if lost:
                notes.append(("field", "%s 0x%X %s: one reader's, not in this function's body, its trivial callees or a path "
                              "sum: dropped (a non-trivial callee's access is in that callee's audit)"
                              % ("global" if k[0] else "+", k[1] or 0, "/".join(lost))))
            found = sorted((sx ^ sy) & set(ok))
            if found:
                notes.append(("field", "%s 0x%X: %s found in %s" % ("global" if k[0] else "+", k[1] or 0, "/".join(found),
                                                                   "; ".join(sorted({ok[x] for x in found})))))
        u = (sx & sy) | ((sx ^ sy) & set(confirmed_access(dl, k[0], k[1], facts) if sx != sy else ()))
        if not u:
            continue
        f = dict(base)
        f["access"] = "read-write" if u == {"read", "write"} else next(iter(u))
        merged.append(f)
    A["fields"], B["fields"] = merged, copy.deepcopy(merged)

    # Branches, by the address both cite. A site one reader does not cite fails: no nearest-instruction matching.
    ba = {hexaddr(x["address"]): x for x in A["branches"]}
    bb = {hexaddr(x["address"]): x for x in B["branches"]}
    for k in sorted(set(ba) | set(bb)):
        x, y = ba.get(k), bb.get(k)
        if x is None or y is None:
            dis.append(("branch %s: cite the site" % k, canon_summary(x), canon_summary(y)))
            continue
        zero = zero_compared(dl, int(k, 16)) if x["operator"] != "switch" else None
        if zero:
            # A CMP against zero (an immediate 0, or a register zeroed just before): a reader's '!=' or '==' is over the
            # other operand and zero, whether or not it names the zero; the zeroed register is the zero, not an operand.
            for r in (x, y):
                if r["operator"].strip() in ("!=", "=="):
                    kept = [o for o in r["operands"] if canon_op(o) != zero]
                    if "const:0" not in {canon_op(o) for o in kept}:
                        kept.append("const:0")
                    if kept != list(r["operands"]):
                        notes.append(("operator", "%s: '%s' over %s is a test against zero: the CMP's other side is %s"
                                      % (k, r["operator"].strip(), "/".join(r["operands"]), "0" if zero == "0" else
                                         "%s, zeroed just before" % zero)))
                        r["operands"] = kept
        elif x["operator"] != "switch" and compares_no_zero(dl, int(k, 16)):
            # Neither operand of the CMP is zero (loaded from memory, no immediate 0): a const:0 beside '==' or '!=' is not
            # one of its operands, and would turn the comparison into a test against zero.
            for r in (x, y):
                if r["operator"].strip() in ("!=", "==") and "const:0" in {canon_op(o) for o in r["operands"]}:
                    notes.append(("operator", "%s: const:0 under '%s' dropped: the CMP's operands %s are not zero"
                                  % (k, r["operator"].strip(), "/".join(x.get("literals") or []))))
                    r["operands"] = [o for o in r["operands"] if canon_op(o) != "const:0"]
        ca, cb = canon_branch(x), canon_branch(y)
        info = branch_info(dl, int(k, 16)) if x["operator"] != "switch" else None
        for r in (x, y):
            # "not <" is ">=" over integers (a plain CMP or SUB sets the flags); over floats it also takes NaN, so no rule there
            m = NEGATED_OP.match(r["operator"])
            if m and info and info["flag"].split(None, 1)[0].upper() in ("CMP", "SUB"):
                notes.append(("operator", "%s: '%s' is %s over the integer compare %s" % (k, r["operator"].strip(), NOT_OP[m.group(1)], info["flag"])))
                r["operator"] = NOT_OP[m.group(1)]
        ca, cb = canon_branch(x), canon_branch(y)
        if ca[0] != cb[0] and ca[1] == cb[1] and {ca[0], cb[0]} in ({"zero", "=="}, {"nonzero", "!="}) and difference_site(dl, int(k, 16)):
            # What the flags carry is the difference (or comparison) of the pair: 'nonzero' of it is '!=', 'zero' is '=='.
            notes.append(("operator", "%s: %s and %s over the same pair are one fact: a difference or comparison of them sets "
                          "the flags" % (k, ca[0], cb[0])))
            same = WORDED.get(ca[0]) or WORDED[cb[0]]
            x["operator"] = y["operator"] = same
            ca, cb = canon_branch(x), canon_branch(y)
        if ca[0] != cb[0] and MIRROR.get(ca[0]) == cb[0] and set(ca[1]) == set(cb[1]):
            # The operands are a set, so 'a >= b' and 'b <= a' are one comparison written from either side.
            notes.append(("operator", "%s: %s and %s over the same operands are one comparison read from either side" % (k, ca[0], cb[0])))
            y["operator"] = x["operator"]
            ca, cb = canon_branch(x), canon_branch(y)
        if ca[0] != cb[0]:
            if info is None:
                dis.append(("branch %s (operator): the instruction cannot settle it" % k, ca, cb))
                continue
            inA, inB = ca[0] in info["acc"], cb[0] in info["acc"]
            if (inA and cb[0] in info["neg"]) or (inB and ca[0] in info["neg"]):
                dis.append(("branch %s (operator): one reading has the polarity inverted (%s)" % (k, info["ins"]), ca, cb))
                continue
            if not inA and not inB:
                dis.append(("branch %s (operator): neither matches %s after %s" % (k, info["ins"], info["flag"]), ca, cb))
                continue
            if inA != inB:
                good, bad = (x, y) if inA else (y, x)
                bad["operator"] = good["operator"]
                notes.append(("operator", "%s: %s settled to %s by %s (the other reader's effect text is on the spec to be read)"
                              % (k, "B" if inA else "A", good["operator"], info["ins"])))
            else:
                notes.append(("operator", "%s: %s and %s are one test under %s" % (k, ca[0], cb[0], info["ins"])))
                y["operator"] = x["operator"]
            ca, cb = canon_branch(x), canon_branch(y)
        if ca[0] != cb[0]:
            dis.append(("branch %s (operator)" % k, ca, cb))
            continue
        xs, ys = set(ca[1]), set(cb[1])
        lx, ly = {lit_norm(o) for o in x.get("literals") or []}, {lit_norm(o) for o in y.get("literals") or []}
        if lx and ly:  # both readers' literals are checked against the instruction: the interpretations are read, not compared
            fs = flag_setter(dl, int(k, 16))
            flag = dl[fs][1] if fs is not None else None
            # A float compare's values are the FLD/FCOM chain's ahead of its TEST AH: the window's operands count.
            have = {lit_norm(o) for _, t in (dl[max(0, fs - 6):fs + 1] if fs is not None else []) for o in split_ins(t)[1]}
            if lx != ly and have and lx <= have and ly <= have:
                notes.append(("literals", "%s: %s and %s are both operands of %s: settled to it" % (k, sorted(lx), sorted(ly),
                                                                                                    flag)))
                x["literals"] = y["literals"] = sorted(set(x["literals"]) | set(y["literals"]))
            elif lx != ly:
                dis.append(("branch %s (literal operands)" % k, sorted(lx), sorted(ly)))
            elif not (xs <= ys or ys <= xs):
                notes.append(("interpretation", "%s: operands read as %s and %s of the literals %s (to be read)"
                              % (k, sorted(xs), sorted(ys), sorted(lx))))
            continue
        if xs <= ys or ys <= xs:  # a reader naming more of what a value is computed from does not contradict the other
            continue
        xo, yo = xs - ys, ys - xs
        if info and info["imms"] and all(map(is_const, xo | yo)):
            imm = {"const:%d" % i for i in info["imms"]}
            cx = {o for o in xs if is_const(o)} - {"const:0"}
            cy = {o for o in ys if is_const(o)} - {"const:0"}
            if (cx == imm) != (cy == imm):
                good, bad = (x, y) if cx == imm else (y, x)
                bad["operands"] = [o for o in bad["operands"] if not is_const(canon_op(o))] + \
                                  [o for o in good["operands"] if is_const(canon_op(o))]
                notes.append(("immediate", "%s: %s settled to %s by %s" % (k, "B" if cx == imm else "A", sorted(imm), info["flag"])))
                continue
        byte = (info or {}).get("setcc")
        if byte and (xs <= {byte} or ys <= {byte}):
            good, bad = (y, x) if xs <= {byte} else (x, y)
            bad["operands"] = list(good["operands"])
            notes.append(("setcc", "%s: the byte %s is the SETcc of the other reading's comparison" % (k, byte)))
            continue
        side = settle_memory(xo, yo, window_memory(dl, int(k, 16)), values)
        if side:
            if side != "both":
                good, bad = (x, y) if side == "x" else (y, x)
                bad["operands"] = list(good["operands"])
            notes.append(("memory", "%s: operands %s / %s settled by the stored values the instructions read (%s)"
                          % (k, sorted(xo), sorted(yo), "one operand two ways" if side == "both" else "the other names none of them")))
            continue
        dis.append(("branch %s (operands)" % k, (ca[0], tuple(sorted(xs))), (cb[0], tuple(sorted(ys)))))

    ta, tb = a[1].get("targets", {}), b[1].get("targets", {})
    for k in sorted(set(ta) | set(tb)):
        x, y = set(ta.get(k, ())), set(tb.get(k, ()))
        if not (x <= y or y <= x):
            dis.append(("indirect targets at %s" % k, sorted(x), sorted(y)))
    return dis, A, B, notes


def lit_norm(o):
    """An instruction operand as written, in one spelling: size words dropped, no spaces, lower case, an immediate as a
    number, the terms inside brackets sorted with hex numbers unpadded."""
    o = re.sub(r"\b(byte|word|dword|qword|xmmword|tbyte|float|double)\s+ptr\b|\bptr\b", "", o.strip().lower())
    o = re.sub(r"\s+", "", o)
    n = imm_of(o)
    if n is not None:
        return "imm:%d" % n
    m = re.fullmatch(r"(?:[a-z]{2}:)?\[(.*)\]", o)
    if m:
        terms = sorted(re.sub(r"^0x0*([0-9a-f]+)$", r"0x\1", t) for t in m.group(1).split("+"))
        return "[" + "+".join(terms) + "]"
    return o


def literal_errors(branch, dis):
    """Errors for one branch answer whose literal operands are not the CMP or TEST's at the cited site, [] when they are or
    when the site cannot be read mechanically (a switch, a float compare, no plain CMP or TEST feeding the jump)."""
    if branch["operator"] == "switch":
        return []
    info = branch_info(dis, int(branch["address"], 16))
    if info is None or info.get("float"):
        return []
    have = {lit_norm(o) for o in split_ins(info["flag"])[1]}
    lits = branch.get("literals") or []
    if not lits:
        return ["Branch %s: give the literal operands of %s, as the instruction writes them." % (branch["address"], info["flag"])]
    return ["Branch %s: literal '%s' is not an operand of %s, the instruction feeding the jump at the site; read the "
            "disassembly again." % (branch["address"], x, info["flag"]) for x in lits if lit_norm(x) not in have]


def canon_summary(x):
    return None if x is None else canon_branch(x)


def dis_class(d):
    w = d[0]
    if w == "verdict":
        return "verdict"
    if w.startswith("field"):
        return "field access not found (function, trivial callee, path sum)"
    if "cite the site" in w:
        return "branch site cited by one reading only"
    if "polarity" in w:
        return "branch operator polarity inverted"
    if "(operator)" in w:
        return "branch operator the instruction does not settle"
    if "literal operands" in w:
        return "branch literal operands differ"
    if "(operands)" in w:
        return "branch operands differ"
    return "indirect targets"
