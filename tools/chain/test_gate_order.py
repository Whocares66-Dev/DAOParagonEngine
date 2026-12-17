"""gate.sh's workspace step, cheapest first: clippy (no code generated), and the tests built only when it compiled; a
warning of ours fails the gate but does not stop the tests. gate.sh's own functions are run with a fake `build`.
Run: python -m unittest discover tools/chain"""
import os
import re
import shutil
import subprocess
import tempfile
import unittest

HERE = os.path.dirname(os.path.abspath(__file__))
FUNCTIONS = ("failures", "own_warnings", "clippy_step", "workspace_step")


def gate_functions():
    """say() and the step's functions, cut from gate.sh as written."""
    with open(os.path.join(HERE, "gate.sh"), encoding="utf-8") as f:
        text = f.read()
    parts = [re.search(r"^say\(\) \{.*?^\}$", text, re.M | re.S).group(0)]
    for name in FUNCTIONS:
        parts.append(re.search(r"^%s\(\) \{.*?^\}$" % name, text, re.M | re.S).group(0))
    return "\n".join(parts)


def run_step(clippy_rc, clippy_out):
    """The calls the step made of `build`, and what it printed, with `fail` after it."""
    with tempfile.TemporaryDirectory() as d:
        unix = d.replace("\\", "/")
        script = "\n".join([
            "fail=0",
            gate_functions(),
            "build() { echo \"$1\" >> '%s/calls'; if [ \"$1\" = clippy ]; then printf '%%s' \"$CLIPPY_OUT\"; return $CLIPPY_RC; fi; return 0; }" % unix,
            "workspace_step '%s'" % unix,
            "echo \"fail=$fail\"",
            "cat '%s/calls'" % unix,
        ])
        env = dict(os.environ, CLIPPY_RC=str(clippy_rc), CLIPPY_OUT=clippy_out)
        # shutil.which: Windows' own bash.exe (WSL) comes first for a bare "bash".
        out = subprocess.run([shutil.which("bash"), "-c", script], capture_output=True, text=True, env=env).stdout
    return out


class WorkspaceStep(unittest.TestCase):
    def test_code_that_does_not_compile_builds_no_tests(self):
        out = run_step(101, "error[E0425]: cannot find value `x`\n  --> crates/core/src/x.rs:1:1\n")
        self.assertIn("does not compile", out)
        self.assertIn("crates/core/src/x.rs:1:1", out)
        self.assertIn("fail=1", out)
        self.assertIn("\nclippy\n", out)
        self.assertNotIn("\ntest\n", out)

    def test_workspace_warnings_fail_the_gate_and_the_tests_still_run(self):
        # #48: built-in mods under mods/ are workspace members too.
        cases = [
            ("crates/core/src/x.rs:2:9", "paragon-core", "y"),
            ("mods/turn_based/src/core/machine.rs:42:5", "turn-based", "z"),
            ("mods/photo_cam/src/plugin.rs:10:3", "turn-based", "z"),
        ]
        for path, package, variable in cases:
            with self.subTest(path=path):
                out = run_step(0, f"warning: unused variable: `{variable}`\n  --> {path}\n"
                                  f"warning: `{package}` (lib) generated 1 warning\n")
                self.assertIn("1 warnings", out)
                self.assertIn("unused variable", out)
                self.assertIn(path, out)
                self.assertIn("fail=1", out)
                self.assertIn("\nclippy\ntest\n", out)

    def test_a_clean_workspace_passes_even_with_dependency_warnings(self):
        for warning in ("", "warning: unused variable: `dep`\n  --> /cargo/registry/src/foo/src/lib.rs:1:1\n"):
            with self.subTest(warning=warning):
                out = run_step(0, warning)
                self.assertIn("compiles, 0 warnings", out)
                self.assertIn("fail=0", out)
                self.assertIn("\nclippy\ntest\n", out)


if __name__ == "__main__":
    unittest.main()
