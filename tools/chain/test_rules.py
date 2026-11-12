"""Tests of rules.py's wording rules (no Ghidra, no agent): python -m unittest discover tools/chain"""
import os
import sys
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import rules  # noqa: E402


def answer(branches):
    return ({"verdict": "equivalent", "summary": "s", "paragon": [], "daolib_handoff": {"core": "", "lacks": ""},
             "fields": [], "branches": branches}, {"targets": {}})


def branch(addr, op, ops):
    return {"address": addr, "operator": op, "operands": ops, "literals": []}


def facts(lines):
    return {"disassembly": "\n".join("%08x: %s" % (a, t) for a, t in lines), "callers": [1]}


FLOAT = facts([(0x100, "SUBPS XMM0, XMM1"), (0x103, "FCOM float ptr [ESP + 0x54]"), (0x107, "FNSTSW AX"),
               (0x109, "TEST AH, 0x44"), (0x10c, "JP 0x00000200")])
STRCMP = facts([(0x100, "MOV ECX, 0xd"), (0x105, "CMPSB.REPE ES:EDI, ESI"), (0x107, "JZ 0x00000200")])
INTCMP = facts([(0x100, "CMP EAX, dword ptr [ESI + 0x20]"), (0x103, "JL 0x00000200")])
NODIFF = facts([(0x100, "MOV EAX, [ESI]"), (0x102, "CALL 0x00001000"), (0x107, "JZ 0x00000200")])
# 0x0062A8BD (AddInstancesToStats): the list's begin pointer compared with EBX, zeroed by the XOR before it.
ZEROREG = facts([(0x100, "MOV EAX, dword ptr [EBP + 0x4]"), (0x103, "XOR EBX, EBX"), (0x105, "CMP EAX, EBX"),
                 (0x107, "JNZ 0x00000200")])
# The same, but EBX written again (from memory) between the XOR and the CMP: no longer a zero.
REZEROED = facts([(0x100, "XOR EBX, EBX"), (0x102, "MOV BL, byte ptr [ESI]"), (0x104, "CMP EAX, EBX"),
                  (0x107, "JNZ 0x00000200")])
IMMZERO = facts([(0x100, "CMP dword ptr [ESI + 0x4], 0x0"), (0x104, "NOP"), (0x107, "JZ 0x00000200")])


def at107(f, a, ops_a, b, ops_b):
    return rules.compare(answer([branch("0x00000107", a, list(ops_a))]), answer([branch("0x00000107", b, list(ops_b))]), f)


def settle(f, opa, opb, ops=("arg:1", "+0x120"), ops_b=None):
    return rules.compare(answer([branch("0x00000107" if f is STRCMP else "0x0000010C" if f is FLOAT else "0x00000103"
                                        if f is INTCMP else "0x00000107", opa, list(ops))]),
                         answer([branch("0x00000107" if f is STRCMP else "0x0000010C" if f is FLOAT else "0x00000103"
                                        if f is INTCMP else "0x00000107", opb, list(ops_b or reversed(ops)))]), f)


class Wording(unittest.TestCase):
    def test_nonzero_is_not_equal_after_a_float_difference(self):
        dis, A, B, notes = settle(FLOAT, "nonzero", "!=")
        self.assertEqual(dis, [])
        self.assertEqual(A["branches"][0]["operator"], B["branches"][0]["operator"])
        self.assertTrue(notes)

    def test_zero_is_equal_after_a_string_compare(self):
        self.assertEqual(settle(STRCMP, "zero", "==", ("slot:0x0", "const:13"))[0], [])
        self.assertEqual(settle(STRCMP, "!=", "nonzero", ("slot:0x0", "const:13"))[0], [])

    def test_not_settled_without_a_difference_at_the_site(self):
        self.assertTrue(settle(NODIFF, "nonzero", "!=")[0])

    def test_different_operands_are_not_settled(self):
        self.assertTrue(settle(FLOAT, "nonzero", "!=", ("arg:1", "+0x120"), ("arg:1", "+0x124"))[0])

    def test_opposite_facts_still_fail(self):
        self.assertTrue(settle(FLOAT, "zero", "!=")[0])
        self.assertTrue(settle(FLOAT, "nonzero", "==")[0])

    def test_not_less_is_greater_or_equal_over_integers_only(self):
        self.assertEqual(settle(INTCMP, "not <", ">=", ("eax", "+0x20"))[0], [])
        self.assertEqual(settle(INTCMP, "!(<)", ">=", ("eax", "+0x20"))[0], [])
        self.assertTrue(settle(FLOAT, "not <", ">=", ("eax", "+0x20"))[0])  # a float's 'not <' takes NaN

    def test_operand_order_of_a_symmetric_test_is_nothing(self):
        self.assertEqual(settle(INTCMP, "==", "==", ("eax", "+0x20"))[0], [])
        self.assertEqual(settle(INTCMP, "!=", "!=", ("eax", "+0x20"))[0], [])


class ZeroCompare(unittest.TestCase):
    def test_a_zeroed_register_is_the_zero_one_reader_names(self):
        # 0x0062A8BD: one reader '!=' over +0x4 and const:0, the other '!=' over +0x4 alone (EBX is 0).
        dis, A, B, notes = at107(ZEROREG, "!=", ("+0x4", "const:0"), "!=", ("+0x4",))
        self.assertEqual(dis, [])
        self.assertTrue(notes)
        self.assertEqual(at107(ZEROREG, "nonzero", ("+0x4",), "!=", ("+0x4",))[0], [])
        self.assertEqual(at107(ZEROREG, "!=", ("+0x4", "ebx"), "nonzero", ("+0x4",))[0], [])

    def test_an_immediate_zero_is_the_zero_too(self):
        self.assertEqual(at107(IMMZERO, "==", ("+0x4",), "zero", ("+0x4",))[0], [])

    def test_a_register_written_after_its_zeroing_is_not_a_zero(self):
        self.assertEqual(rules.zero_compared(rules.parse_dis(ZEROREG["disassembly"]), 0x107), "ebx")
        self.assertEqual(rules.zero_compared(rules.parse_dis(IMMZERO["disassembly"]), 0x107), "0")
        self.assertIsNone(rules.zero_compared(rules.parse_dis(REZEROED["disassembly"]), 0x107))
        self.assertIsNone(rules.zero_compared(rules.parse_dis(INTCMP["disassembly"]), 0x103))

    def test_opposite_facts_against_a_zero_still_fail(self):
        self.assertTrue(at107(ZEROREG, "==", ("+0x4",), "nonzero", ("+0x4",))[0])


# 0x007A25A2 (AimWait): a call's result (ST0) against a constant, FCOMP / FNSTSW AX / TEST AH,0x41 / JZ: taken when ST0 > it.
AIMWAIT = facts([(0x100, "CALL 0x004d4bf0"), (0x105, "FCOMP float ptr [0x00b2117c]"), (0x10b, "ADD ESP, 0x8"),
                 (0x10e, "FNSTSW AX"), (0x110, "TEST AH, 0x41"), (0x113, "JZ 0x00000200")])
OPS = ("ret:0x4d4bf0", "0xb2117c")
SSE = facts([(0x100, "COMISS XMM0, dword ptr [ESI + 0x10]"), (0x105, "JBE 0x00000200")])
SAHF = facts([(0x100, "FCOM float ptr [ESI + 0x10]"), (0x103, "FNSTSW AX"), (0x105, "SAHF"), (0x106, "JAE 0x00000200")])
CALL_BETWEEN = facts([(0x100, "FCOMP float ptr [0x00b2117c]"), (0x106, "CALL 0x00001000"), (0x10b, "FNSTSW AX"),
                      (0x10d, "TEST AH, 0x41"), (0x110, "JZ 0x00000200")])
AX_WRITTEN = facts([(0x100, "FCOMP float ptr [0x00b2117c]"), (0x106, "FNSTSW AX"), (0x108, "MOV AH, 0x1"),
                    (0x10a, "TEST AH, 0x41"), (0x10d, "JZ 0x00000200")])


def at(f, site, a, b, ops=OPS):
    return rules.compare(answer([branch(site, a, list(ops))]), answer([branch(site, b, list(ops))]), f)


class NamedOverOther(unittest.TestCase):
    def test_x87_test_ah_masks_give_the_operator(self):
        info = rules.branch_info(rules.parse_dis(AIMWAIT["disassembly"]), 0x113)
        self.assertEqual(info["acc"], {">", "<"})
        self.assertEqual(info["neg"], {"<=", ">="})
        for mask, jump, op in ((0x41, "JNZ", "<="), (0x01, "JZ", ">="), (0x01, "JNZ", "<"), (0x40, "JZ", "!="),
                               (0x40, "JNZ", "=="), (0x05, "JNP", "<"), (0x44, "JP", "!=")):
            dis = rules.parse_dis(facts([(0x100, "FCOMP ST1"), (0x102, "FNSTSW AX"), (0x104, "TEST AH, 0x%x" % mask),
                                         (0x107, jump + " 0x200")])["disassembly"])
            self.assertIn(op, rules.branch_info(dis, 0x107)["acc"], (mask, jump))

    def test_other_gives_way_to_the_operator_the_float_compare_states(self):
        for a, b in ((">", "other"), ("other", ">")):
            dis, A, B, notes = at(AIMWAIT, "0x00000113", a, b)
            self.assertEqual(dis, [])
            self.assertEqual(A["branches"][0]["operator"], ">")
            self.assertEqual(B["branches"][0]["operator"], ">")
            self.assertTrue(notes)

    def test_sse_compare_and_sahf(self):
        self.assertEqual(at(SSE, "0x00000105", "<=", "other", ("+0x10", "xmm0"))[0], [])  # JBE: below or equal
        self.assertEqual(at(SAHF, "0x00000106", "other", ">=", ("+0x10", "st0"))[0], [])

    def test_integer_compare_other_gives_way_too(self):
        dis, A, B, _ = at(INTCMP, "0x00000103", "other", "<", ("eax", "+0x20"))
        self.assertEqual(dis, [])
        self.assertEqual(A["branches"][0]["operator"], "<")

    def test_not_settled_when_the_instruction_says_otherwise(self):
        # JZ after TEST AH,0x41 is '>': '<=' is the inverse, '>=' the inverse mirrored, and '==' is neither
        self.assertTrue(at(AIMWAIT, "0x00000113", "<=", "other")[0])
        self.assertTrue(at(AIMWAIT, "0x00000113", "==", "other")[0])
        self.assertTrue(at(AIMWAIT, "0x00000113", "<=", ">")[0])
        # a call, or a write of AX, between the compare and the test, and the pattern is not read
        self.assertTrue(at(CALL_BETWEEN, "0x00000110", ">", "other")[0])
        self.assertTrue(at(AX_WRITTEN, "0x0000010D", ">", "other")[0])
        # different operands are still different, whatever the operator
        self.assertTrue(at(AIMWAIT, "0x00000113", ">", "other", OPS)[0] == [] and
                        rules.compare(answer([branch("0x00000113", ">", ["a", "b"])]),
                                      answer([branch("0x00000113", "other", ["c", "d"])]), AIMWAIT)[0])


# 0x00674C80 (SETAPPEARANCETYPE) 0x00674D53..0x00674D5C: the row's low word compared with the loaded appearance type.
SETAPP = facts([(0x674d3d, "CMP dword ptr [ESP + 0x1c], ESI"), (0x674d41, "JZ 0x00674d53"), (0x674d43, "MOV EAX, dword ptr [ESP + 0x14]"),
                (0x674d4e, "CALL 0x00747b40"), (0x674d53, "MOVZX EAX, word ptr [EDI + 0x58]"),
                (0x674d57, "CMP word ptr [ESP + 0x14], AX"), (0x674d5c, "JZ 0x00674e76")])
FLAGS_AFTER_MOVS = facts([(0x100, "CMP EAX, dword ptr [ESI + 0x20]"), (0x103, "MOV EBX, ECX"), (0x105, "LEA EDX, [ESI + 4]"),
                          (0x108, "PUSH EAX"), (0x109, "JZ 0x00000200")])
TEST_SELF = facts([(0x100, "TEST EAX, EAX"), (0x102, "MOV EBX, ECX"), (0x104, "JZ 0x00000200")])
OTHER_WRITER = facts([(0x100, "CMP EAX, ECX"), (0x102, "ADD EBX, 1"), (0x105, "JZ 0x00000200")])
TARGET_BETWEEN = facts([(0x100, "CMP EAX, ECX"), (0x102, "JG 0x00000106"), (0x104, "MOV EBX, ECX"),
                        (0x106, "MOV EDX, EBX"), (0x108, "JZ 0x00000200")])


class FlagWriterWalk(unittest.TestCase):
    def test_walks_back_over_moves_to_the_cmp(self):
        d = rules.parse_dis(FLAGS_AFTER_MOVS["disassembly"])
        self.assertEqual(d[rules.flag_writer_before(d, 0x109)][0], 0x100)

    def test_a_test_of_a_register_with_itself_is_found(self):
        d = rules.parse_dis(TEST_SELF["disassembly"])
        self.assertEqual(split(d[rules.flag_writer_before(d, 0x104)][1]), ("TEST", ["EAX", "EAX"]))

    def test_another_writer_or_a_branch_target_between_settles_nothing(self):
        d = rules.parse_dis(OTHER_WRITER["disassembly"])
        self.assertEqual(split(d[rules.flag_writer_before(d, 0x105)][1])[0], "ADD")  # the ADD is itself the flag writer
        d = rules.parse_dis(TARGET_BETWEEN["disassembly"])
        self.assertIsNone(rules.flag_writer_before(d, 0x108))

    def test_setappearancetype_compare_is_an_equality_not_a_zero_test(self):
        # one reader '==' over +0x58 and a const:0, the other '==' over +0x58: the CMP has no zero operand, one fact.
        d = rules.parse_dis(SETAPP["disassembly"])
        self.assertTrue(rules.compares_no_zero(d, 0x674d5c))
        a = answer([branch("0x00674D5C", "==", ["const:0", "+0x58"])])
        b = answer([branch("0x00674D5C", "==", ["+0x58"])])
        dis, A, B, notes = rules.compare(a, b, SETAPP)
        self.assertEqual(dis, [])
        self.assertTrue(notes)

    def test_a_real_zero_compare_keeps_its_zero(self):
        self.assertFalse(rules.compares_no_zero(rules.parse_dis(IMMZERO["disassembly"]), 0x107))
        self.assertFalse(rules.compares_no_zero(rules.parse_dis(ZEROREG["disassembly"]), 0x107))


def split(t):
    return rules.split_ins(t)


if __name__ == "__main__":
    unittest.main()
