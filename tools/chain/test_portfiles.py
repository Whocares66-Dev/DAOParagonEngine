"""Tests for portfiles.py: where a function is located (cited vs the reading's fallback), the fn's span, the grouping take
uses, and the disassembly window. Run: python -m unittest test_portfiles (in tools/chain)."""
import unittest

import portfiles as pf

SRC = """use x;

/// What `SetWeaponState` (0x007A4F90) is asked.
#[inline]
pub fn weapon_state_wanted(mode: i32) -> Option<bool> {
    // body
    (mode != 0).then_some(mode != 2)
}

fn other(a: i32) -> i32 {
    // calls it: 0x007A4F90
    if a > 0 {
        a
    } else {
        0
    }
}

fn one_liner() -> i32 { 1 }
""".splitlines()


def reader(files):
    return lambda path: files.get(path, [])


class Locate(unittest.TestCase):
    def test_doc_citation_wins_over_a_call_site(self):
        cites = {0x007A4F90: [("crates/core/src/performing.rs", 11), ("crates/core/src/performing.rs", 3)]}
        loc = pf.locate(0x007A4F90, cites, reader({"crates/core/src/performing.rs": SRC}))
        self.assertEqual(loc["how"], pf.CITED)
        self.assertEqual(loc["name"], "weapon_state_wanted")
        self.assertEqual((loc["start"], loc["end"]), (3, 8))  # the doc and attribute above, to the closing brace

    def test_a_line_inside_the_fn_finds_its_fn(self):
        cites = {0x007A4F90: [("a.rs", 11)]}
        loc = pf.locate(0x007A4F90, cites, reader({"a.rs": SRC}))
        self.assertEqual(loc["name"], "other")
        self.assertEqual((loc["start"], loc["end"]), (10, 17))

    def test_nothing_cites_it(self):
        self.assertIsNone(pf.locate(0x00123456, {}, reader({})))

    def test_fallback_is_the_readings_paragon_file_and_says_so(self):
        loc = pf.from_reading({"paragon": [{"file": "NOTES.md", "line": 1}, {"file": "crates/core/src/x.rs", "line": 9}]})
        self.assertEqual(loc["how"], pf.FROM_READING)
        self.assertEqual((loc["path"], loc["line"]), ("crates/core/src/x.rs", 9))
        self.assertIsNone(pf.from_reading({"paragon": []}))

    def test_one_line_fn_span(self):
        self.assertEqual(pf.fn_span(SRC, SRC.index("fn one_liner() -> i32 { 1 }")), (18, 18))

    def test_render_says_which_location(self):
        ans = {"paragon": [{"file": "crates/core/src/x.rs", "line": 9}], "differences": [], "callees": []}
        text = pf.render("0x00123456", "X::Y", ans, None, None, ".", ".", {}, reader({}), "spec.md", "run")
        self.assertIn(pf.FROM_READING, text)
        self.assertNotIn(pf.CITED, text)

    def test_unread_callees_are_named_with_both_exits(self):
        ans = {"differences": [], "callees": [{"address": "0x00500000"}, {"address": "0x00600000"}]}
        text = pf.render("0x00123456", "X::Y", ans, None, None, ".", ".", {0x500000: [("a.rs", 1)], 0x600000: [("a.rs", 2)]},
                         reader({}), "spec.md", "run", tag="t1", has_reading=lambda a: a == "0x00500000")
        done = text[text.index("## 4."):]
        self.assertIn("- 0x00600000", done)
        self.assertNotIn("- 0x00500000", done)
        self.assertIn("read them before you port (`chain.py read 0x00600000`)", done)
        self.assertIn("`chain.py release t1 --fn 0x00600000 --reason ...`", done)

    def test_an_uncited_unread_callee_is_named_too(self):
        ans = {"differences": [], "callees": [{"address": "0x0069FE50"}, {"address": "0x00500000"}]}
        text = pf.render("0x00123456", "X::Y", ans, None, None, ".", ".", {}, reader({}), "spec.md", "run", tag="t1",
                         has_reading=lambda a: a == "0x00500000")
        done = text[text.index("## 4."):]
        self.assertIn("- 0x0069FE50", done)
        self.assertNotIn("- 0x00500000", done)
        self.assertIn("`chain.py read 0x0069FE50`", done)
        self.assertIn("`chain.py release t1 --fn 0x0069FE50 --reason ...`", done)

    def test_no_unread_callee_no_warning(self):
        ans = {"differences": [], "callees": [{"address": "0x00500000"}]}
        text = pf.render("0x00123456", "X::Y", ans, None, None, ".", ".", {0x500000: [("a.rs", 1)]}, reader({}), "spec.md",
                         "run", has_reading=lambda a: True)
        self.assertNotIn("These are unread", text)


class Grouping(unittest.TestCase):
    def locs(self, m):
        return {f: ({"path": p} if p else None) for f, p in m.items()}

    def test_whole_groups_first_by_shared_file(self):
        m = {"a1": "crates/core/src/a.rs", "b1": "crates/core/src/b.rs", "a2": "crates/core/src/a.rs", "b2": "crates/core/src/b.rs",
             "b3": "crates/core/src/b.rs", "n1": None}
        free = ["a1", "b1", "a2", "b2", "b3", "n1"]
        got = pf.order_for_take(free, self.locs(m), 5)
        self.assertEqual(got, ["b1", "b2", "b3", "a1", "a2"])  # b's three, then a's two; the unlocated last

    def test_a_group_too_big_is_cut_after_whole_groups(self):
        m = {"a1": "a.rs", "a2": "a.rs", "a3": "a.rs", "b1": "b.rs", "b2": "b.rs"}
        got = pf.order_for_take(list(m), self.locs(m), 4)
        self.assertEqual(got, ["a1", "a2", "a3", "b1"])  # the largest group whole, then the next one cut to fit

    def test_refused_functions_and_held_count(self):
        m = {"a1": "a.rs", "a2": "a.rs", "a3": "a.rs"}
        got = pf.order_for_take(list(m), self.locs(m), 3, held=1, ok=lambda f: f != "a2")
        self.assertEqual(got, ["a1", "a3"])

    def test_unlocated_fill_the_rest(self):
        got = pf.order_for_take(["x", "y"], self.locs({"x": None, "y": None}), 1)
        self.assertEqual(got, ["x"])


class Window(unittest.TestCase):
    def test_window_marks_the_instruction(self):
        dis = "\n".join("%08x: NOP" % (0x1000 + k) for k in range(40))
        w = pf.disasm_window(dis, 0x1014, window=2)
        self.assertEqual(len(w), 5)
        self.assertTrue(w[2].startswith(">> 00001014"))
        self.assertIsNone(pf.disasm_window(dis, 0x9999))


if __name__ == "__main__":
    unittest.main()
