#!/usr/bin/env python3
"""Tests for tools/check_code_size.py.

The measuring functions are exercised directly on small sources; the gate
itself (limits, baseline ratchet, exit codes) runs against real throwaway
git repositories under a temp dir, through both `check()` and the real
command line.

Run: python tools/test_check_code_size.py
"""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_code_size as gate  # noqa: E402

SCRIPT = Path(__file__).resolve().parent / "check_code_size.py"


def rust_fn(name, code_lines):
    body = "".join(f"    let v{k} = {k};\n" for k in range(code_lines))
    return f"fn {name}() {{\n{body}}}\n"


class TestRustMeasuring(unittest.TestCase):
    def test_blank_and_comment_lines_do_not_count(self):
        src = (
            "fn f() {\n"
            "    let a = 1;\n"
            "\n"
            "    // only a comment\n"
            "    /* a block\n"
            "       comment */\n"
            "    let b = 2; // code with a comment counts\n"
            "}\n"
        )
        self.assertEqual(gate.rust_functions(src), [("f", 1, 2)])

    def test_braces_in_strings_chars_and_comments_are_not_structure(self):
        src = (
            "fn f<'a>(x: &'a str) -> char {\n"
            '    let s = "} not a brace {";\n'
            '    let r = r#"raw } "quoted" { text"#;\n'
            "    let c = '}';\n"
            "    let e = '\\'';\n"
            "    // } neither is this\n"
            "    c\n"
            "}\n"
            "fn g() {\n"
            "    let z = 0;\n"
            "}\n"
        )
        self.assertEqual(gate.rust_functions(src), [("f", 1, 5), ("g", 9, 1)])

    def test_a_multi_line_string_counts_as_code(self):
        src = 'fn f() {\n    let s = "one\n two\n three";\n}\n'
        self.assertEqual(gate.rust_functions(src), [("f", 1, 3)])

    def test_declarations_without_a_body_are_skipped(self):
        src = "trait T {\n    fn declared(&self);\n    fn given(&self) {\n        work();\n    }\n}\n"
        self.assertEqual(gate.rust_functions(src), [("given", 3, 1)])

    def test_a_nested_function_is_measured_and_also_counts_in_its_parent(self):
        src = "fn outer() {\n    fn inner() {\n        a();\n    }\n    inner();\n}\n"
        self.assertEqual(gate.rust_functions(src), [("outer", 1, 4), ("inner", 2, 1)])

    def test_function_pointer_types_are_not_functions(self):
        src = "fn f(cb: fn(i32) -> i32, g: impl Fn() -> u8) {\n    cb(1);\n}\n"
        self.assertEqual(gate.rust_functions(src), [("f", 1, 1)])

    def test_mask_keeps_length_and_lines(self):
        src = 'let a = "x\ny"; // c\n/* b\n */ let b = \'q\';\n'
        masked = gate.mask_rust(src)
        self.assertEqual(len(masked), len(src))
        self.assertEqual(masked.count("\n"), src.count("\n"))


class TestOtherLanguages(unittest.TestCase):
    def test_javascript_top_level_blocks(self):
        src = (
            "// a comment\n"
            "function small() {\n"
            "  one();\n"
            "\n"
            "  // note\n"
            "  two();\n"
            "}\n"
            'el.addEventListener("click", (e) => {\n'
            "  go(e);\n"
            "});\n"
        )
        self.assertEqual(
            gate.js_functions(src),
            [("small", 2, 2), ('el.addEventListener("click", (e) => {', 8, 1)],
        )

    def test_python_defs_by_indentation(self):
        src = "def a():\n    x = 1\n\n    # note\n    return x\n\n\nclass C:\n    def b(self):\n        pass\n"
        self.assertEqual(gate.python_functions(src), [("a", 1, 2), ("b", 9, 1)])


class GateRepoTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.repo = self._tmp.name
        subprocess.run(["git", "init", "-q"], cwd=self.repo, check=True)
        os.makedirs(os.path.join(self.repo, "tools"))
        os.makedirs(os.path.join(self.repo, "src"))

    def tearDown(self):
        self._tmp.cleanup()

    def write(self, rel, text):
        path = os.path.join(self.repo, *rel.split("/"))
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(text)
        subprocess.run(
            ["git", "-c", "core.autocrlf=false", "add", rel],
            cwd=self.repo, check=True, capture_output=True,
        )

    def baseline(self, text):
        self.write(gate.BASELINE_PATH, text)


class TestLimits(GateRepoTestCase):
    def test_everything_within_the_limits_passes(self):
        self.write("src/ok.rs", rust_fn("f", gate.MAX_FUNCTION_LINES))
        self.assertEqual(gate.check(self.repo), [])

    def test_a_function_one_line_over_fails(self):
        self.write("src/long.rs", rust_fn("f", gate.MAX_FUNCTION_LINES + 1))
        problems = gate.check(self.repo)
        self.assertEqual(len(problems), 1)
        self.assertIn("src/long.rs::f (101)", problems[0])

    def test_a_file_one_line_over_fails_and_at_the_limit_passes(self):
        self.write("src/at.css", "a {}\n" * gate.MAX_FILE_LINES)
        self.assertEqual(gate.check(self.repo), [])
        self.write("src/over.css", "a {}\n" * (gate.MAX_FILE_LINES + 1))
        problems = gate.check(self.repo)
        self.assertEqual(len(problems), 1)
        self.assertIn("src/over.css (1001)", problems[0])

    def test_untracked_excluded_and_generated_files_are_not_files_over_the_limit(self):
        big = "a {}\n" * (gate.MAX_FILE_LINES + 50)
        with open(os.path.join(self.repo, "src", "untracked.css"), "w") as f:
            f.write(big)
        self.write("corpus/fixture.html", big)
        self.write("src/table.rs", "// @generated by a tool\n" + "const A: u8 = 1;\n" * 2000)
        self.assertEqual(gate.check(self.repo), [])


class TestBaselineRatchet(GateRepoTestCase):
    def test_a_listed_item_may_stay_or_shrink_but_not_grow(self):
        self.write("src/long.rs", rust_fn("f", 150))
        self.baseline("fn 150 src/long.rs::f\n")
        self.assertEqual(gate.check(self.repo), [])
        self.write("src/long.rs", rust_fn("f", 140))
        self.assertEqual(gate.check(self.repo), [])
        self.write("src/long.rs", rust_fn("f", 151))
        problems = gate.check(self.repo)
        self.assertEqual(len(problems), 1)
        self.assertIn("grew past its baseline", problems[0])

    def test_an_item_back_within_the_limit_must_leave_the_list(self):
        self.write("src/long.rs", rust_fn("f", 20))
        self.baseline("fn 150 src/long.rs::f\nfile 2000 src/gone.rs\n")
        problems = gate.check(self.repo)
        self.assertEqual(len(problems), 2)
        self.assertTrue(all("remove" in p for p in problems))

    def test_update_shrinks_freely_and_refuses_growth_unless_allowed(self):
        self.write("src/long.rs", rust_fn("f", 150))
        self.assertEqual(gate.update_baseline(self.repo, allow_growth=False), ["src/long.rs::f"])
        self.assertFalse(os.path.exists(os.path.join(self.repo, gate.BASELINE_PATH)))
        self.assertEqual(gate.update_baseline(self.repo, allow_growth=True), [])
        self.assertEqual(gate.check(self.repo), [])
        self.write("src/long.rs", rust_fn("f", 120))
        self.assertEqual(gate.update_baseline(self.repo, allow_growth=False), [])
        with open(os.path.join(self.repo, gate.BASELINE_PATH), encoding="utf-8") as f:
            self.assertIn("fn 120 src/long.rs::f\n", f.read())

    def test_a_malformed_baseline_is_an_error_not_a_pass(self):
        self.baseline("function 12 nowhere\n")
        with self.assertRaises(ValueError):
            gate.check(self.repo)


class TestCommandLine(GateRepoTestCase):
    def run_cli(self, *args):
        return subprocess.run(
            [sys.executable, str(SCRIPT), "--root", self.repo, *args],
            capture_output=True, text=True,
        )

    def test_exit_codes(self):
        self.write("src/ok.rs", rust_fn("f", 5))
        self.assertEqual(self.run_cli().returncode, 0)
        self.write("src/long.rs", rust_fn("g", 130))
        failed = self.run_cli()
        self.assertEqual(failed.returncode, 1)
        self.assertIn("src/long.rs::g (130)", failed.stderr)
        self.assertEqual(self.run_cli("--update-baseline").returncode, 1)
        self.assertEqual(self.run_cli("--update-baseline", "--allow-growth").returncode, 0)
        self.assertEqual(self.run_cli().returncode, 0)
        self.baseline("nonsense\n")
        self.assertEqual(self.run_cli().returncode, 2)


if __name__ == "__main__":
    unittest.main()
