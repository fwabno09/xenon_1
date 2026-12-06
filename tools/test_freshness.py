#!/usr/bin/env python3
"""Tests for tools/freshness.py.

Every case reads and writes real files under a temp directory, in binary,
so the line endings a test asserts are the bytes on disk.

Run: python tools/test_freshness.py
"""
import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import freshness  # noqa: E402
import protected_files  # noqa: E402

STORED = "tools/list.csv"
FRESH = "id,title\nA-REQ-1,first\nA-REQ-2,second\n"


class DifferenceTestCase(unittest.TestCase):
    def test_identical_bytes_do_not_differ(self):
        self.assertEqual(freshness.difference(b"a\nb\n", b"a\nb\n"), [])

    def test_a_missing_stored_file_differs(self):
        self.assertEqual(freshness.difference(None, b"a\n"), ["the stored file does not exist"])

    def test_crlf_against_lf_is_named_as_a_line_ending_difference(self):
        """The failure of the first hosted run: same lines, other endings."""
        (line,) = freshness.difference(b"a\r\nb\r\n", b"a\nb\n")
        self.assertIn("only the line endings differ", line)

    def test_changed_content_is_counted_and_located(self):
        lines = freshness.difference(b"h\nkeep\nold\n", b"h\nkeep\nnew 1\nnew 2\n")
        self.assertEqual(
            lines,
            [
                "3 lines stored, 4 generated: 1 stored line(s) are no longer generated, "
                "2 generated line(s) are not stored",
                "first difference at line 3:",
                "  stored:    old",
                "  generated: new 1",
            ],
        )

    def test_a_generated_file_that_only_grew_differs_at_the_stored_files_end(self):
        lines = freshness.difference(b"h\n", b"h\nmore\n")
        self.assertEqual(lines[1:], ["first difference at line 2:",
                                     "  stored:    (end of file)", "  generated: more"])


class RepoTestCase(unittest.TestCase):
    """A temp repository with one stored file and, optionally, a list."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.root = self._tmp.name
        self.path = Path(self.root, *STORED.split("/"))
        self.path.parent.mkdir(parents=True)

    def tearDown(self):
        self._tmp.cleanup()

    def store(self, data):
        self.path.write_bytes(data)

    def protect(self, *paths):
        path = Path(self.root, *protected_files.LIST_PATH.split("/"))
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("".join(p + "\n" for p in paths), encoding="utf-8", newline="\n")

    def run_quiet(self, fn, *args, **kwargs):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = fn(*args, root=self.root, **kwargs)
        return code, out.getvalue(), err.getvalue()


class CheckTestCase(RepoTestCase):
    def check(self, **kwargs):
        return self.run_quiet(freshness.check, STORED, FRESH, "tools/gen_list.py", **kwargs)

    def test_a_fresh_file_passes(self):
        self.store(FRESH.encode())
        code, out, err = self.check()
        self.assertEqual((code, err), (0, ""))
        self.assertIn("tools/list.csv: fresh", out)

    def test_a_stale_file_fails_and_says_how_to_fix_it(self):
        self.store(b"id,title\nA-REQ-1,first\n")
        code, _out, err = self.check()
        self.assertEqual(code, 1)
        self.assertIn("tools/list.csv is not what tools/gen_list.py generates", err)
        self.assertIn("fix: python tools/gen_list.py --write", err)

    def test_the_same_lines_with_crlf_are_stale(self):
        self.store(FRESH.replace("\n", "\r\n").encode())
        code, _out, err = self.check()
        self.assertEqual(code, 1)
        self.assertIn("only the line endings differ", err)

    def test_a_missing_file_is_stale(self):
        self.assertEqual(self.check()[0], 1)

    def test_a_stale_protected_file_is_excused_only_where_that_is_allowed(self):
        self.store(b"id,title\n")
        self.protect(STORED)
        code, out, err = self.check(excusable=True)
        self.assertEqual((code, err), (0, ""))
        self.assertIn("tools/list.csv is stale, excused until the fidelity line is integrated", out)
        self.assertEqual(self.check(excusable=False)[0], 1)

    def test_an_excusable_file_that_is_not_protected_is_held_to_its_generator(self):
        """The excuse ends by itself when the file leaves the list."""
        self.store(b"id,title\n")
        self.protect("tools/another.csv")
        self.assertEqual(self.check(excusable=True)[0], 1)

    def test_a_fresh_protected_file_is_simply_fresh(self):
        self.store(FRESH.encode())
        self.protect(STORED)
        code, out, _err = self.check(excusable=True)
        self.assertEqual(code, 0)
        self.assertNotIn("stale", out)


class WriteTestCase(RepoTestCase):
    def write(self, text=FRESH):
        return self.run_quiet(freshness.write, STORED, text)

    def test_it_writes_utf8_with_lf_whatever_the_platform(self):
        self.store(b"old\r\n")
        code, out, _err = self.write("id,title\nA-REQ-1,café\n")
        self.assertEqual(code, 0)
        self.assertIn("wrote tools/list.csv", out)
        self.assertEqual(self.path.read_bytes(), b"id,title\nA-REQ-1,caf\xc3\xa9\n")

    def test_a_fresh_file_is_not_written_again(self):
        self.store(FRESH.encode())
        self.path.chmod(0o444)  # a write would fail
        try:
            code, out, _err = self.write()
        finally:
            self.path.chmod(0o644)
        self.assertEqual(code, 0)
        self.assertIn("already fresh, nothing written", out)

    def test_a_protected_file_is_never_changed(self):
        self.store(b"stale\r\n")
        self.protect(STORED)
        code, _out, err = self.write()
        self.assertEqual(code, 1)
        self.assertIn("refused: tools/list.csv is protected", err)
        self.assertEqual(self.path.read_bytes(), b"stale\r\n")

    def test_a_protected_file_that_is_already_fresh_is_not_an_error(self):
        self.store(FRESH.encode())
        self.protect(STORED)
        self.assertEqual(self.write()[0], 0)


class EmitTestCase(unittest.TestCase):
    def test_it_writes_the_texts_own_line_endings_as_bytes(self):
        class Binary:
            def __init__(self):
                self.buffer = io.BytesIO()

            def flush(self):
                pass

        stand_in = Binary()
        with contextlib.redirect_stdout(stand_in):
            freshness.emit("a,b\nc,é\n")
        self.assertEqual(stand_in.buffer.getvalue(), b"a,b\nc,\xc3\xa9\n")

    def test_a_text_only_stream_gets_the_text(self):
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            freshness.emit("a,b\n")
        self.assertEqual(out.getvalue(), "a,b\n")


if __name__ == "__main__":
    unittest.main()
