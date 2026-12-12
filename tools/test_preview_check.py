#!/usr/bin/env python3
"""Tests for tools/preview_check.py: what the packaged program needs in
order to start, and whether the building computer left its paths in the
zip (SPEC-18 REL-REQ-7, tests of the packaged artifact).

The Windows program in these tests is made here, byte by byte: a PE file
with one section that holds an import table and a delay-import table and
nothing to run. The account and folder names are made up.

Run: python tools/test_preview_check.py
"""
import io
import os
import struct
import sys
import tempfile
import unittest
import zipfile
from contextlib import redirect_stdout
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import preview_check  # noqa: E402

SECTION_RVA, SECTION_AT = 0x1000, 0x200
HOME = "C:\\Users\\patricia"
CHECKOUT = "D:\\work\\xenon"
ENV = {"USERNAME": "patricia"}


def pe_file(imports, delayed=()):
    """A 64-bit PE file whose import table names `imports` and whose
    delay-import table names `delayed`."""
    table = len(imports) * 20 + 20
    delay_table = len(delayed) * 32 + 32
    names_at = table + delay_table
    body, name_rvas = b"", []
    for name in list(imports) + list(delayed):
        name_rvas.append(SECTION_RVA + names_at + len(body))
        body += name.encode("ascii") + b"\0"
    section = b""
    for i in range(len(imports)):
        section += struct.pack("<IIIII", 1, 0, 0, name_rvas[i], 1)
    section += b"\0" * 20
    for i in range(len(delayed)):
        section += struct.pack("<II", 1, name_rvas[len(imports) + i]) + b"\0" * 24
    section += b"\0" * 32
    section += body
    directories = [(0, 0)] * 16
    if imports:
        directories[1] = (SECTION_RVA, table)
    if delayed:
        directories[13] = (SECTION_RVA + table, delay_table)
    optional = struct.pack("<H", 0x20B) + b"\0" * 106 + struct.pack("<I", 16)
    optional += b"".join(struct.pack("<II", *d) for d in directories)
    header = b"MZ" + b"\0" * 58 + struct.pack("<I", 64)
    coff = b"PE\0\0" + struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, len(optional), 0x22)
    entry = struct.pack("<8sIIII", b".idata", len(section), SECTION_RVA, len(section), SECTION_AT) + b"\0" * 16
    head = header + coff + optional + entry
    return head + b"\0" * (SECTION_AT - len(head)) + section


def zip_of(path, files, top="Xenon-preview-x"):
    with zipfile.ZipFile(path, "w") as z:
        for name, body in files.items():
            z.writestr("%s/%s" % (top, name), body)
    return path


class Imports(unittest.TestCase):
    def test_the_dlls_of_both_tables_are_read_in_order(self):
        data = pe_file(["KERNEL32.dll", "msvcrt.dll", "ws2_32.dll"], delayed=["bcryptprimitives.dll"])
        self.assertEqual(preview_check.pe_imports(data),
                         ["KERNEL32.dll", "msvcrt.dll", "ws2_32.dll", "bcryptprimitives.dll"])

    def test_a_program_without_a_delay_table_is_read_too(self):
        self.assertEqual(preview_check.pe_imports(pe_file(["ntdll.dll"])), ["ntdll.dll"])

    def test_what_is_not_a_windows_program_is_refused(self):
        for data in (b"", b"PK\x03\x04 a zip", b"MZ" + b"\0" * 62 + b"XX\0\0"):
            with self.subTest(data=data[:6]), self.assertRaises((ValueError, struct.error)):
                preview_check.pe_imports(data)

    def test_parts_of_windows_are_told_from_what_would_have_to_be_shipped(self):
        for dll in ("kernel32.dll", "KERNEL32.DLL", "msvcrt.dll", "api-ms-win-core-synch-l1-2-0.dll", "USERENV.dll"):
            self.assertTrue(preview_check.is_part_of_windows(dll), dll)
        for dll in ("libgcc_s_seh-1.dll", "libwinpthread-1.dll", "vcruntime140.dll", "msvcp140.dll", "xenon.dll"):
            self.assertFalse(preview_check.is_part_of_windows(dll), dll)


class Words(unittest.TestCase):
    def test_every_place_is_looked_for_with_both_kinds_of_slash(self):
        words = dict(preview_check.builder_words(ENV, HOME, CHECKOUT))
        self.assertEqual(words["the account name"], "patricia")
        self.assertEqual(words["the home folder, backslashes"], "C:\\Users\\patricia")
        self.assertEqual(words["the home folder, forward slashes"], "C:/Users/patricia")
        self.assertEqual(words["cargo's home, backslashes"], "C:\\Users\\patricia\\.cargo")
        self.assertEqual(words["rustup's home, forward slashes"], "C:/Users/patricia/.rustup")
        self.assertEqual(words["the checkout, backslashes"], "D:\\work\\xenon")

    def test_homes_set_by_the_environment_are_the_ones_looked_for(self):
        env = dict(ENV, CARGO_HOME="E:\\cargo-home", RUSTUP_HOME="E:\\rustup-home")
        words = dict(preview_check.builder_words(env, HOME, CHECKOUT))
        self.assertEqual(words["cargo's home, backslashes"], "E:\\cargo-home")
        self.assertEqual(words["rustup's home, forward slashes"], "E:/rustup-home")

    def test_an_unknown_or_very_short_word_is_not_looked_for(self):
        kinds = [kind for kind, _ in preview_check.builder_words({"USERNAME": "al"}, HOME, CHECKOUT)]
        self.assertNotIn("the account name", kinds)
        kinds = [kind for kind, _ in preview_check.builder_words({}, HOME, CHECKOUT)]
        self.assertNotIn("the account name", kinds)

    def test_a_word_is_found_in_any_letter_case_as_utf8_and_as_utf16(self):
        data = b"x C:\\USERS\\Patricia\\src y " + "c:\\users\\patricia".encode("utf-16-le")
        self.assertEqual(preview_check.occurrences(data.lower(), "C:\\Users\\patricia"), 2)
        self.assertEqual(preview_check.occurrences(b"nothing here", "C:\\Users\\patricia"), 0)

    def test_a_word_inside_a_public_address_is_not_counted_there(self):
        data = b"see https://example.test/patriciadev/xenon and https://example.test/patriciadev/xenon/issues"
        self.assertEqual(preview_check.occurrences(data, "patricia"), 2)
        self.assertEqual(preview_check.occurrences(data, "patricia", public=["patriciadev"]), 0)
        data += b" built by patricia"
        self.assertEqual(preview_check.occurrences(data, "patricia", public=["patriciadev"]), 1)

    def test_a_public_address_is_known_in_any_letter_case_and_as_utf16(self):
        address = "https://example.test/patriciadev/xenon"
        self.assertEqual(preview_check.occurrences(address.encode("utf-8"), "patricia", public=["PatriciaDev"]), 0)
        self.assertEqual(preview_check.occurrences(address.encode("utf-16-le"), "patricia", public=["patriciadev"]), 0)

    def test_public_addresses_that_overlap_do_not_hide_a_word_beside_them(self):
        public = ["patriciadev", "example.test/patriciadev"]
        address = b"https://example.test/patriciadev/xenon"
        self.assertEqual(preview_check.occurrences(address, "patricia", public), 0)
        self.assertEqual(preview_check.occurrences(address + b" built in c:\\users\\patricia", "patricia", public), 1)
        wide = address + " built in c:\\users\\patricia".encode("utf-16-le")
        self.assertEqual(preview_check.occurrences(wide, "patricia", public), 1)

    def test_a_folder_named_like_a_public_word_is_still_a_folder_of_the_builder(self):
        data = b"https://example.test/patriciadev/xenon c:\\users\\patriciadev\\.cargo"
        self.assertEqual(preview_check.occurrences(data, "C:\\Users\\patriciadev", public=["patriciadev"]), 1)
        self.assertEqual(preview_check.occurrences(data, "patriciadev", public=["patriciadev"]), 0)


class WholeCheck(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.words = preview_check.builder_words(ENV, HOME, CHECKOUT)
        self.program = pe_file(["KERNEL32.dll", "msvcrt.dll"]) + b"/cargo/registry/src/x/lib.rs"

    def run_check(self, files, public=()):
        path = zip_of(os.path.join(self.tmp.name, "a.zip"), files)
        return preview_check.check(path, self.words, public)

    def test_a_clean_zip_passes_and_lists_what_the_program_needs(self):
        lines, fine = self.run_check({"Xenon.exe": self.program, "READ ME FIRST.txt": b"hello\r\n"})
        self.assertTrue(fine, lines)
        self.assertIn("the program needs 2 DLLs", lines)
        self.assertTrue(any("KERNEL32.dll" in line and "part of Windows" in line for line in lines))

    def test_a_dll_that_is_not_part_of_windows_fails(self):
        program = pe_file(["KERNEL32.dll", "libgcc_s_seh-1.dll"])
        lines, fine = self.run_check({"Xenon.exe": program})
        self.assertFalse(fine)
        self.assertTrue(any("libgcc_s_seh-1.dll" in line and "NOT A PART OF WINDOWS" in line for line in lines))

    def test_a_path_of_the_builder_inside_the_program_fails_without_being_printed(self):
        program = self.program + b"C:\\Users\\patricia\\.cargo\\registry\\src\\a\\b.rs"
        lines, fine = self.run_check({"Xenon.exe": program})
        self.assertFalse(fine)
        text = "\n".join(lines)
        self.assertIn("the home folder, backslashes", text)
        self.assertNotIn("patricia", text)

    def test_a_path_of_the_builder_in_any_other_file_fails_too(self):
        lines, fine = self.run_check({"Xenon.exe": self.program,
                                      "licenses/Rust-crates.txt": b"from D:/work/xenon/target\r\n"})
        self.assertFalse(fine)
        self.assertTrue(any("the checkout, forward slashes" in line and "Rust-crates.txt" in line for line in lines))

    def test_the_account_name_inside_the_project_s_public_address_is_allowed(self):
        guide = b"The project's page is https://example.test/patriciadev/xenon\r\n"
        lines, fine = self.run_check({"Xenon.exe": self.program, "READ ME FIRST.txt": guide})
        self.assertFalse(fine)
        lines, fine = self.run_check({"Xenon.exe": self.program, "READ ME FIRST.txt": guide}, public=["patriciadev"])
        self.assertTrue(fine, lines)

    def test_a_zip_without_exactly_one_program_fails(self):
        lines, fine = self.run_check({"READ ME FIRST.txt": b"hello\r\n"})
        self.assertFalse(fine)
        self.assertIn("0 files named Xenon.exe", lines[0])

    def test_a_program_under_another_name_is_not_the_one_the_guide_names(self):
        lines, fine = self.run_check({"Other.exe": self.program, "READ ME FIRST.txt": b"hello\r\n"})
        self.assertFalse(fine)
        self.assertIn("0 files named Xenon.exe", lines[0])

    def test_a_program_that_names_no_dll_was_not_read_correctly(self):
        lines, fine = self.run_check({"Xenon.exe": pe_file([])})
        self.assertFalse(fine)
        self.assertIn("the program needs 0 DLLs", lines)
        self.assertTrue(any("was not read correctly" in line for line in lines))

    def test_the_tool_s_exit_code_follows_the_result(self):
        good = zip_of(os.path.join(self.tmp.name, "good.zip"), {"Xenon.exe": self.program})
        bad = zip_of(os.path.join(self.tmp.name, "bad.zip"), {"Xenon.exe": pe_file(["evil.dll"])})
        with redirect_stdout(io.StringIO()) as out:
            self.assertEqual(preview_check.main([good], root=self.tmp.name), 0)
            self.assertEqual(preview_check.main([bad], root=self.tmp.name), 1)
        self.assertIn("THE ZIP MUST NOT BE HANDED OUT AS IT IS", out.getvalue())


if __name__ == "__main__":
    unittest.main()
