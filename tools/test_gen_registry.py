#!/usr/bin/env python3
"""Tests for tools/gen_registry.py and tools/gen_registry_table.py ---
verifies: DEV-REQ-2 (the registry projections, review item F7a).

Both generators run for real against small enumeration and registry files
written under a temp directory, and once each through their command line,
where the bytes that reach standard output or the stored file are what is
asserted: the line endings were the defect (see tools/freshness.py).

Run: python tools/test_gen_registry.py
"""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
sys.path.insert(0, str(TOOLS))
import gen_registry  # noqa: E402
import gen_registry_table  # noqa: E402


def enumeration(rows):
    """An appendix with the enumeration longtable gen_registry.py reads."""
    body = "".join(" & ".join(cells) + r" \\" + "\n" for cells in rows)
    return (
        "\\section{Something before}\nprose \\\\\n"
        "\\section{Full enumeration (v1.9)}\n"
        "\\begin{longtable}{llllll}\n\\toprule\n"
        "\\textbf{ID} & \\textbf{Title} & \\textbf{Src} & \\textbf{Family} & \\textbf{Ph} & \\textbf{G} \\\\\n"
        "\\midrule\n\\endhead\n" + body + "\\bottomrule\n\\end{longtable}\n"
        "IO-REQ-99 & after the table & D1 & none & 0 & H \\\\\n"
    )


ROWS = [
    ["IO-REQ-1", r"ZIP reader, \texttt{EOCD} scan", "D5", "opc-read", "0", "H"],
    ["IO-REQ-2a", r"budget $\geq$ 50\% of \S 4 limit", "D5", "opc\\_bomb", "0", "H"],
    ["% IO-REQ-3", "commented out", "D5", "none", "0", "H"],
    ["not an id", "wrong first cell", "D5", "none", "0", "H"],
    ["DM-INV-1", "five cells only", "D2", "model", "1"],
    ["DM-INV-2", "ids are stable", "D2", "model", "1", "T"],
]


class GenerateRegistryTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.appendix = Path(self._tmp.name) / "appB.tex"
        self.appendix.write_text(enumeration(ROWS), encoding="utf-8", newline="\n")

    def tearDown(self):
        self._tmp.cleanup()

    def test_the_csv_has_a_header_and_one_line_per_well_formed_row(self):
        text, n = gen_registry.generate(str(self.appendix))
        self.assertEqual(n, 3)
        self.assertEqual(
            text,
            "id,title,source,test_family,phase,gate\n"
            'IO-REQ-1,"ZIP reader, EOCD scan",D5,opc-read,0,H\n'
            "IO-REQ-2a,budget >= 50% of sec 4 limit,D5,opc_bomb,0,H\n"
            "DM-INV-2,ids are stable,D2,model,1,T\n",
        )

    def test_the_csv_ends_its_lines_with_lf_only(self):
        """csv.writer ends lines with CR LF unless told otherwise."""
        text, _n = gen_registry.generate(str(self.appendix))
        self.assertNotIn("\r", text)

    def test_an_appendix_without_the_enumeration_yields_nothing(self):
        self.appendix.write_text("\\section{Other}\n", encoding="utf-8")
        self.assertEqual(gen_registry.generate(str(self.appendix)), (None, 0))

    def test_too_few_rows_is_a_failure_and_prints_no_csv(self):
        """Fewer than 201 rows means the enumeration was not read whole."""
        done = subprocess.run(
            [sys.executable, str(TOOLS / "gen_registry.py"), str(self.appendix)],
            capture_output=True,
        )
        self.assertEqual(done.returncode, 1)
        self.assertEqual(done.stdout, b"")
        self.assertIn(b"rows: 3", done.stderr)


class RegistryCommandLineTestCase(unittest.TestCase):
    """The real command, on an enumeration long enough to be accepted."""

    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.appendix = Path(self._tmp.name) / "appB.tex"
        rows = [[f"IO-REQ-{i}", f"title {i}", "D5", "opc-read", "0", "H"] for i in range(1, 206)]
        self.appendix.write_text(enumeration(rows), encoding="utf-8", newline="\n")

    def tearDown(self):
        self._tmp.cleanup()

    def test_standard_output_carries_lf_bytes_on_every_platform(self):
        done = subprocess.run(
            [sys.executable, str(TOOLS / "gen_registry.py"), str(self.appendix)],
            capture_output=True,
        )
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertNotIn(b"\r", done.stdout)
        lines = done.stdout.split(b"\n")
        self.assertEqual(lines[0], b"id,title,source,test_family,phase,gate")
        self.assertEqual(lines[205], b"IO-REQ-205,title 205,D5,opc-read,0,H")
        self.assertEqual(lines[206:], [b""])


class GenerateTableTestCase(unittest.TestCase):
    def setUp(self):
        self._tmp = tempfile.TemporaryDirectory()
        self.registry = Path(self._tmp.name) / "registry.csv"
        self.registry.write_bytes(
            b"id,title,source,test_family,phase,gate\n"
            b"IO-REQ-1,\"ZIP reader, 50% & more\",D5,opc_read,0,H\n"
            b"IO-REQ-2,second,D5,opc-read,0,H\n"
            b"DM-INV-1,ids are stable,D2,model,1,T\n"
        )

    def tearDown(self):
        self._tmp.cleanup()

    def test_one_row_per_registry_line_with_a_rule_between_id_families(self):
        text, n = gen_registry_table.generate(self.registry)
        self.assertEqual(n, 3)
        lines = text.split("\n")
        first = lines.index("IO-REQ-1 & ZIP reader, 50\\% \\& more & D5 & opc\\_read & 0 & H \\\\")
        self.assertEqual(
            lines[first + 1:first + 5],
            [
                "IO-REQ-2 & second & D5 & opc-read & 0 & H \\\\",
                "\\midrule",
                "DM-INV-1 & ids are stable & D2 & model & 1 & T \\\\",
                "\\end{longtable}}",
            ],
        )
        self.assertTrue(text.startswith("% AUTO-GENERATED from tools/registry.csv"))

    def test_the_table_ends_its_lines_with_lf_only(self):
        text, _n = gen_registry_table.generate(self.registry)
        self.assertNotIn("\r", text)
        self.assertTrue(text.endswith("\\end{longtable}}\n"))

    def test_a_registry_stored_with_crlf_renders_the_same_table(self):
        lf, _ = gen_registry_table.generate(self.registry)
        self.registry.write_bytes(self.registry.read_bytes().replace(b"\n", b"\r\n"))
        crlf, _ = gen_registry_table.generate(self.registry)
        self.assertEqual(crlf, lf)


if __name__ == "__main__":
    unittest.main()
