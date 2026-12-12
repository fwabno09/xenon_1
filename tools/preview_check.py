#!/usr/bin/env python3
"""Two checks of the Windows preview zip before anybody is given it.

1. What the program needs in order to start: the DLLs named in its import
   table. Each must be a part of Windows itself, or the program will not
   start on a computer that lacks the missing one.
2. Whether a path or the account name of the computer that built it is in
   any file of the zip (tools/preview_build.py rewrites them; this looks
   for what is left). The words looked for are taken from the building
   computer and are never printed: only what kind of word, how often and
   in which file. A word that is part of an address given with --public
   (the project's own page, say, when its owner's name begins like the
   account's) is not counted there.

Usage: python tools/preview_check.py THE.zip [--public WORD]...
Exit 0: both checks pass. Exit 1: one does not; the reasons are printed.
"""
import argparse
import os
import struct
import sys
import zipfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

PROGRAM = "Xenon.exe"
WINDOWS_DLLS = frozenset({
    "kernel32.dll", "kernelbase.dll", "ntdll.dll", "user32.dll", "advapi32.dll",
    "ws2_32.dll", "bcrypt.dll", "bcryptprimitives.dll", "userenv.dll",
    "shell32.dll", "ole32.dll", "oleaut32.dll", "msvcrt.dll", "ucrtbase.dll",
    "gdi32.dll", "crypt32.dll", "secur32.dll", "rpcrt4.dll", "shlwapi.dll",
    "dbghelp.dll", "psapi.dll", "iphlpapi.dll", "netapi32.dll", "powrprof.dll",
    "winmm.dll", "version.dll", "combase.dll", "synchronization.dll",
})
PE64 = 0x20B
IMPORT_DIRECTORY, DELAY_IMPORT_DIRECTORY = 1, 13
# Put where a public word was. No path or name in UTF-8 holds this byte.
MASK = b"\xff"


def pe_sections(data):
    """`(is 64-bit, data directories, sections)` of a PE file's headers."""
    if data[:2] != b"MZ":
        raise ValueError("not a Windows program: no MZ header")
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("not a Windows program: no PE header")
    coff = pe + 4
    _, count, _, _, _, optional_size, _ = struct.unpack_from("<HHIIIHH", data, coff)
    optional = coff + 20
    wide = struct.unpack_from("<H", data, optional)[0] == PE64
    first = optional + (112 if wide else 96)
    directories = [struct.unpack_from("<II", data, first + 8 * i)
                   for i in range(struct.unpack_from("<I", data, first - 4)[0])]
    sections = []
    for i in range(count):
        _, virtual_size, address, raw_size, raw = struct.unpack_from("<8sIIII", data, optional + optional_size + 40 * i)
        sections.append((address, max(virtual_size, raw_size), raw))
    return wide, directories, sections


def pe_imports(data):
    """The DLL names in a PE file's import table and delay-import table."""
    _, directories, sections = pe_sections(data)

    def offset(rva):
        for address, size, raw in sections:
            if address <= rva < address + size:
                return rva - address + raw
        raise ValueError("address outside every section: %#x" % rva)

    def name_at(rva):
        start = offset(rva)
        return data[start:data.index(b"\0", start)].decode("ascii", "replace")

    names = []
    if len(directories) > IMPORT_DIRECTORY and directories[IMPORT_DIRECTORY][0]:
        at = offset(directories[IMPORT_DIRECTORY][0])
        while True:
            lookup, _, _, name, thunk = struct.unpack_from("<IIIII", data, at)
            if not (lookup or name or thunk):
                break
            names.append(name_at(name))
            at += 20
    if len(directories) > DELAY_IMPORT_DIRECTORY and directories[DELAY_IMPORT_DIRECTORY][0]:
        at = offset(directories[DELAY_IMPORT_DIRECTORY][0])
        while True:
            name = struct.unpack_from("<II", data, at)[1]
            if not name:
                break
            names.append(name_at(name))
            at += 32
    return names


def is_part_of_windows(dll):
    low = dll.lower()
    return low in WINDOWS_DLLS or low.startswith("api-ms-win-") or low.startswith("ext-ms-")


def builder_words(environ, home, checkout):
    """`(kind, word)` for what must not be in the zip. Empty words are left
    out; so is a word of one or two letters, which would match by chance."""
    cargo_home = environ.get("CARGO_HOME") or os.path.join(home, ".cargo")
    rustup_home = environ.get("RUSTUP_HOME") or os.path.join(home, ".rustup")
    account = environ.get("USERNAME") or environ.get("USER") or ""
    places = [("the home folder", home), ("cargo's home", cargo_home),
              ("rustup's home", rustup_home), ("the checkout", checkout)]
    words = [("the account name", account)]
    for kind, place in places:
        words.append((kind + ", backslashes", place.replace("/", "\\")))
        words.append((kind + ", forward slashes", place.replace("\\", "/")))
    return [(kind, word) for kind, word in words if len(word) > 2]


def occurrences(lowered, word, public=()):
    """How often `word` is in `lowered` (bytes, already lower-cased), in any
    letter case, as UTF-8 or as UTF-16.

    A public word that contains `word` is taken out of the text first, so
    what is part of it is not counted and what stands beside it still is.
    A public word that `word` is longer than changes nothing: a folder
    named after the project's owner is still a folder of the building
    computer."""
    needle = word.lower()
    text = lowered
    for allowed in sorted({a.lower() for a in public if needle in a.lower()}):
        for coded in (allowed.encode("utf-8"), allowed.encode("utf-16-le")):
            text = text.replace(coded, MASK)
    return text.count(needle.encode("utf-8")) + text.count(needle.encode("utf-16-le"))


def leaks(files, words, public=()):
    """`(file name, kind, count)` for every builder word found in `files`,
    an iterable of `(name, bytes)`."""
    found = []
    for name, data in files:
        lowered = data.lower()
        for kind, word in words:
            count = occurrences(lowered, word, public)
            if count:
                found.append((name, kind, count))
    return found


def check(zip_path, words, public=()):
    """Run both checks. Returns the lines to print and whether all is well."""
    lines, fine = [], True
    with zipfile.ZipFile(zip_path) as z:
        files = [(info.filename, z.read(info)) for info in z.infolist()]
    programs = [data for name, data in files if name.split("/")[-1] == PROGRAM]
    if len(programs) != 1:
        return ["the zip holds %d files named %s, not one" % (len(programs), PROGRAM)], False
    dlls = pe_imports(programs[0])
    for dll in dlls:
        known = is_part_of_windows(dll)
        fine = fine and known
        lines.append("  needs %-34s %s" % (dll, "part of Windows" if known else "NOT A PART OF WINDOWS"))
    lines.append("the program needs %d DLLs" % len(dlls))
    if not dlls:
        lines.append("a program that names no DLL at all was not read correctly")
        fine = False
    found = leaks(files, words, public)
    for name, kind, count in found:
        lines.append("  FOUND %d x %s in %s" % (count, kind, name))
    lines.append("files looked through: %d; kinds of word looked for: %d; found: %d"
                 % (len(files), len(words), sum(count for _, _, count in found)))
    return lines, fine and not found


def main(argv=None, root=protected_files.ROOT):
    parser = argparse.ArgumentParser(description="Check the Windows preview zip.")
    parser.add_argument("zip")
    parser.add_argument("--public", action="append", default=[])
    args = parser.parse_args(argv)
    words = builder_words(os.environ, os.path.expanduser("~"), str(root))
    lines, fine = check(args.zip, words, args.public)
    print("\n".join(lines))
    print("the zip is fine to hand out" if fine else "THE ZIP MUST NOT BE HANDED OUT AS IT IS")
    return 0 if fine else 1


if __name__ == "__main__":
    sys.exit(main())
