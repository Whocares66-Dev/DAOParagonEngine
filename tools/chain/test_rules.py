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


if __name__ == "__main__":
    unittest.main()
