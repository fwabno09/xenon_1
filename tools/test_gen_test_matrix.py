#!/usr/bin/env python3
"""Tests for tools/gen_test_matrix.py --- verifies: DEV-REQ-3 (Appendix C).

Exercises `gen_test_matrix.extract()` (direct function call) against small,
synthetic, on-disk `.rs` fixtures (via a temp dir), so the real extraction
logic runs against real file I/O and real regex/lexer code, not a mock.

The `format_string_braces_do_not_break_function_span_detection` case is a
direct regression test for a real bug found during this script's own
development: an early version counted `{`/`}` characters without excluding
string-literal contents, so a test whose body contained an idiomatic
`assert!(..., "{stdout:?}")` format-string placeholder made the function-span
scan run past the real closing brace, silently swallowing (and
misattributing) requirement-id citations from unrelated, later tests in the
same file. This test fails against that pre-fix behavior and passes against
the fixed lexer-aware `_classify`/`_function_span_end` (see this repo's own
commit history / PROGRESS notes for the sabotage-then-revert proof run
during development).

Run: python tools/test_gen_test_matrix.py
     (or: python -m unittest tools.test_gen_test_matrix -v from the repo root)
"""
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import gen_test_matrix as g  # noqa: E402


class ExtractTestCase(unittest.TestCase):
    """Each test writes one small `.rs` file directly under a temp
    directory and calls `extract()` on it, monkeypatching `g.ROOT` to that
    temp directory so `path.relative_to(ROOT)` behaves like a real crate
    file (`extract()`'s only environment dependency)."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = Path(self._tmp.name)
        self._orig_root = g.ROOT
        g.ROOT = self.root

    def tearDown(self):
        g.ROOT = self._orig_root
        self._tmp.cleanup()

    def write(self, name: str, content: str) -> Path:
        p = self.root / name
        p.write_text(content, encoding="utf-8")
        return p

    def test_doc_comment_directly_above_test_attribute_is_a_citation(self):
        path = self.write(
            "a.rs",
            "/// DM-REQ-19: an element with more unknown children than the\n"
            "/// per-object bag ceiling stops the part's lift entirely.\n"
            "#[test]\n"
            "fn bag_ceiling_aborts_part_lift() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows, [("DM-REQ-19", "a.rs", "bag_ceiling_aborts_part_lift", 4)]
        )

    def test_trailing_same_line_comment_inside_the_test_body_is_a_citation(self):
        path = self.write(
            "b.rs",
            "#[test]\n"
            "fn node_ceiling_is_configurable() {\n"
            "    assert_eq!(XmlLimits::default().max_nodes, 1 << 22); // DM-REQ-19\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows, [("DM-REQ-19", "b.rs", "node_ceiling_is_configurable", 2)]
        )

    def test_standalone_comment_inside_the_test_body_is_a_citation(self):
        path = self.write(
            "c.rs",
            "#[test]\n"
            "fn output_is_byte_identical_across_repeated_runs() {\n"
            "    // CLI-INV-2: same input + flags => byte-identical stdout.\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows,
            [("CLI-INV-2", "c.rs", "output_is_byte_identical_across_repeated_runs", 2)],
        )

    def test_format_string_braces_do_not_break_function_span_detection(self):
        """Regression test for the real brace-counting bug found during
        this generator's own development (see module doc). The first
        test's own string content carries one MORE '{' than '}' (an
        unbalanced count, same shape as the real
        `crates/xenon-core/src/bundle.rs` `json_parser_rejects_trailing_
        garbage_and_truncated_objects` case this fixture is modeled on) --
        a naive brace count that does not exclude string-literal contents
        never returns to depth 0 at this function's real closing brace,
        and instead runs on and swallows the second test's citation into
        the first test's (wrong) span. A correct, string-aware scan must
        stop at line 4 and attribute SEC-REQ-3 to the second test only."""
        path = self.write(
            "d.rs",
            "#[test]\n"
            "fn first_test_has_an_unbalanced_brace_inside_a_string() {\n"
            '    assert!(parse_json("{").is_none());\n'
            "}\n"
            "\n"
            "/// SEC-REQ-3: quarantined members are preserved bytes-verbatim.\n"
            "#[test]\n"
            "fn second_test_is_not_swallowed_by_the_first() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows, [("SEC-REQ-3", "d.rs", "second_test_is_not_swallowed_by_the_first", 8)]
        )

    def test_raw_string_braces_do_not_break_function_span_detection(self):
        """Same shape as the module doc's `format_string_braces` case,
        but through a raw string literal (`r#"..."#`) -- the real
        production pattern this is modeled on
        (`crates/xenon-core/src/bundle.rs`'s
        `json_parser_rejects_trailing_garbage_and_truncated_objects`,
        whose `r#"{"a":1"#` truncated-JSON fixture carries an unmatched
        `{` by design)."""
        path = self.write(
            "e.rs",
            "#[test]\n"
            "fn json_parser_rejects_trailing_garbage() {\n"
            '    assert!(parse_json(r#"{"a":1"#).is_none());\n'
            "}\n"
            "\n"
            "/// DET-REQ-4: failure bundles round-trip too.\n"
            "#[test]\n"
            "fn round_trip_reproduces_a_failing_render() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows, [("DET-REQ-4", "e.rs", "round_trip_reproduces_a_failing_render", 8)]
        )

    def test_string_literal_content_alone_is_not_a_citation(self):
        """A requirement id inside an assert message *string* (not a
        comment) is deliberately not counted -- see module doc's citation
        rules. This guards against corpus/fixture string data producing
        false-positive citations."""
        path = self.write(
            "f.rs",
            "#[test]\n"
            "fn emits_one_document() {\n"
            '    assert_eq!(lines.len(), 1, "CLI-REQ-8: must be one document");\n'
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(rows, [])

    def test_section_header_comment_is_not_attributed_to_the_next_test(self):
        """A comment separated from the next `#[test]` by a blank line is
        a section header, not a per-test citation -- see module doc's
        citation rules. Deliberately conservative: no attribution rather
        than a guessed one."""
        path = self.write(
            "g.rs",
            "// ---- reproduce_render_debug_bundle round trip (OBS-REQ-8) ----\n"
            "\n"
            "#[test]\n"
            "fn round_trip_with_bundled_input_reproduces_identical_outcome() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(rows, [])

    def test_should_panic_attribute_between_test_and_fn_is_handled(self):
        path = self.write(
            "h.rs",
            "/// ARCH-REQ-17b: deny.toml carries all four sections.\n"
            "#[test]\n"
            '#[should_panic(expected = "missing")]\n'
            "fn deny_toml_is_missing_a_section() {\n"
            '    panic!("missing");\n'
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            rows, [("ARCH-REQ-17b", "h.rs", "deny_toml_is_missing_a_section", 4)]
        )

    def test_multiple_ids_in_one_doc_comment_each_produce_their_own_row(self):
        path = self.write(
            "i.rs",
            "/// API-REQ-4 and API-REQ-28: unrelated envelope fields ignored.\n"
            "#[test]\n"
            "fn ignores_unrelated_fields() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(
            sorted(rows),
            sorted(
                [
                    ("API-REQ-4", "i.rs", "ignores_unrelated_fields", 3),
                    ("API-REQ-28", "i.rs", "ignores_unrelated_fields", 3),
                ]
            ),
        )

    def test_non_test_helper_functions_are_never_scanned(self):
        path = self.write(
            "j.rs",
            "/// DM-REQ-2: a plain helper, not a test -- must not appear.\n"
            "fn build_fixture() -> u32 {\n"
            "    1\n"
            "}\n"
            "\n"
            "#[test]\n"
            "fn uses_the_helper() {\n"
            "    assert_eq!(build_fixture(), 1);\n"
            "}\n",
        )
        rows = g.extract(path)
        self.assertEqual(rows, [])

    def test_extraction_is_deterministic_across_repeated_calls(self):
        path = self.write(
            "k.rs",
            "/// DM-REQ-19: repeat-call determinism check.\n"
            "#[test]\n"
            "fn some_test() {\n"
            "    assert!(true);\n"
            "}\n",
        )
        self.assertEqual(g.extract(path), g.extract(path))


if __name__ == "__main__":
    unittest.main()
