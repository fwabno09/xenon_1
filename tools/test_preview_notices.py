#!/usr/bin/env python3
"""Tests for tools/preview_notices.py: which crates the Windows preview
names, and the notices file it carries for them (ARCH-REQ-9, SPEC-18
REL-REQ-3).

cargo is not run here. The dependency graph is a made-up one in the shape
`cargo metadata --format-version 1` prints, and the crates' sources are
folders in a temp directory.

Run: python tools/test_preview_notices.py
"""
import os
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_notices  # noqa: E402

REGISTRY = "registry+https://example.test/index"


def package(name, version="1.0.0", source=REGISTRY, folder="", licence="MIT"):
    return {"id": "%s %s" % (name, version), "name": name, "version": version, "source": source,
            "license": licence, "repository": "https://example.test/" + name, "authors": ["A. Author"],
            "manifest_path": os.path.join(folder, name, "Cargo.toml")}


def node(package_id, *deps):
    """`deps` are `(package id, kind)`: kind None is a normal dependency."""
    return {"id": package_id, "deps": [{"pkg": dep, "dep_kinds": [{"kind": kind}]} for dep, kind in deps]}


def graph():
    packages = [package("xenon-viewer", source=None), package("xenon-core", source=None), package("zlib-thing"),
                package("Alpha"), package("alpha", "2.0.0"), package("only-for-tests"), package("only-for-build"),
                package("unused")]
    nodes = [
        node("xenon-viewer 1.0.0", ("xenon-core 1.0.0", None), ("only-for-tests 1.0.0", "dev"),
             ("only-for-build 1.0.0", "build")),
        node("xenon-core 1.0.0", ("zlib-thing 1.0.0", None), ("Alpha 1.0.0", None)),
        node("zlib-thing 1.0.0", ("alpha 2.0.0", None)),
        node("Alpha 1.0.0"), node("alpha 2.0.0"), node("only-for-tests 1.0.0"), node("only-for-build 1.0.0"),
        node("unused 1.0.0"),
    ]
    return {"packages": packages, "resolve": {"nodes": nodes}}


class Closure(unittest.TestCase):
    def test_only_normal_dependencies_are_followed_all_the_way_down(self):
        names = sorted(p["name"] for p in preview_notices.closure(graph()))
        self.assertEqual(names, ["Alpha", "alpha", "xenon-core", "xenon-viewer", "zlib-thing"])

    def test_the_program_s_own_crates_are_not_third_party_and_the_order_is_fixed(self):
        third = preview_notices.third_party(preview_notices.closure(graph()))
        self.assertEqual([(p["name"], p["version"]) for p in third],
                         [("Alpha", "1.0.0"), ("alpha", "2.0.0"), ("zlib-thing", "1.0.0")])

    def test_the_order_follows_neither_letter_case_nor_the_order_given(self):
        given = [package("Beta"), package("alpha", "2.0.0"), package("alpha", "1.0.0"), package("Alpha", "1.5.0")]
        wanted = [("alpha", "1.0.0"), ("Alpha", "1.5.0"), ("alpha", "2.0.0"), ("Beta", "1.0.0")]
        for packages in (given, given[::-1]):
            self.assertEqual([(p["name"], p["version"]) for p in preview_notices.third_party(packages)], wanted)

    def test_a_registry_crate_of_the_same_name_is_not_taken_for_the_program(self):
        meta = graph()
        meta["packages"].append(package("xenon-viewer", "0.0.1"))
        meta["resolve"]["nodes"].append(node("xenon-viewer 0.0.1"))
        names = sorted(p["name"] for p in preview_notices.closure(meta))
        self.assertEqual(names, ["Alpha", "alpha", "xenon-core", "xenon-viewer", "zlib-thing"])

    def test_a_graph_without_the_program_is_refused(self):
        meta = graph()
        meta["packages"] = [p for p in meta["packages"] if p["name"] != "xenon-viewer"]
        with self.assertRaises(ValueError):
            preview_notices.closure(meta)


class Files(unittest.TestCase):
    def test_which_file_names_are_licences_or_notices(self):
        names = ["Cargo.toml", "LICENSE", "LICENSE-MIT", "license-apache.md", "COPYING", "NOTICE.txt", "README.md",
                 "UNLICENSE", "COPYRIGHT", "LICENCE", "src", "licenses.rs", "PATENTS"]
        self.assertEqual(preview_notices.licence_names(names),
                         ["COPYING", "COPYRIGHT", "LICENCE", "LICENSE", "LICENSE-MIT", "NOTICE.txt", "PATENTS",
                          "UNLICENSE", "license-apache.md"])

    def test_the_texts_are_read_word_for_word_with_plain_line_ends(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp, "alpha")
            folder.mkdir()
            (folder / "LICENSE-MIT").write_bytes(b"\r\nPermission is granted\r\nto anyone.\r\n\r\n")
            (folder / "README.md").write_bytes(b"not a licence")
            (folder / "COPYING").mkdir()
            texts = preview_notices.licence_texts(package("alpha", folder=tmp))
        self.assertEqual(texts, [("LICENSE-MIT", "Permission is granted\nto anyone.")])


class Render(unittest.TestCase):
    def test_the_file_names_each_crate_with_its_licence_source_and_texts(self):
        crates = [(package("alpha", "2.0.0", licence="MIT OR Apache-2.0"), [("LICENSE-MIT", "Permission is granted.")]),
                  (package("zlib-thing", licence="Zlib"), [])]
        text = preview_notices.render(crates)
        self.assertNotIn("\r", text)
        self.assertTrue(text.endswith("\n") and not text.endswith("\n\n"))
        self.assertIn("built from the 2 crates below", text)
        self.assertIn("alpha 2.0.0\nLicence: MIT OR Apache-2.0\nSource:  https://example.test/alpha\n"
                      "Authors: A. Author\n", text)
        self.assertIn("----- LICENSE-MIT -----\n\nPermission is granted.\n", text)
        self.assertIn("zlib-thing 1.0.0\nLicence: Zlib\n", text)
        self.assertIn("carries no licence file of its own", text)
        self.assertLess(text.index("alpha 2.0.0"), text.index("zlib-thing 1.0.0"))

    def test_the_file_ends_with_one_line_end_whatever_the_last_text_ends_with(self):
        text = preview_notices.render([(package("alpha"), [("LICENSE", "Permission is granted.\n\n\n")])])
        self.assertTrue(text.endswith("Permission is granted.\n"))

    def test_a_crate_that_states_nothing_is_said_to_state_nothing(self):
        bare = package("bare", licence=None)
        bare["repository"], bare["authors"] = None, []
        text = preview_notices.render([(bare, [])])
        self.assertIn("Licence: (not stated)", text)
        self.assertIn("Source:  https://crates.io/crates/bare", text)
        self.assertIn("Authors: (not stated)", text)


if __name__ == "__main__":
    unittest.main()
