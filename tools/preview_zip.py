#!/usr/bin/env python3
"""The Windows preview package: its names, its guides, the zip, and the
folder the installer is made from.

A preview is the app (`xenon-viewer`) for Windows with a guide and the
licences, for people who are not programmers to download and try: as an
installer (tools/preview_installer.py compiles it from the folder written
here) and as a zip of the same program. It is built by
`.github/workflows/preview.yml` and by nothing else: SPEC-18 REL-REQ-1
allows no hand-built release, and REL-REQ-8 has a channel for builds that
are not releases ("nightly": unsigned, clearly marked). The decisions are
docs/decisions/release-001-windows-preview-built-by-ci.md and
release-002-windows-preview-installer.md.

Layout inside the zip (one top folder, so that "Extract All" leaves one
folder, with one thing in it to click):

    <top>/Xenon.exe              the program (cargo builds xenon-viewer.exe)
    <top>/READ ME FIRST.txt      tools/preview-package/read-me-first.txt
    <top>/licenses/...           Xenon's own, the fonts', the crates', Rust's

The folder for the installer holds the same files without the top folder,
with the guide for an installed Xenon (read-me-first-installed.txt).

What the build is called comes from the git ref it was built for:

    refs/tags/preview-2026-12-12     "preview of 2026-12-12", published
    refs/tags/preview-2026-12-12.2   a second one on the same day
    anything else                    "a test build that was not published"

Text files are written with Windows line ends. Entries are stored in a
fixed order, with the date given by --source-date-epoch (REL-REQ-2), so
the same inputs give the same list of entries with the same contents. The
zip's own bytes also depend on the zlib that compresses them, and no claim
is made here that two computers produce the same zip.

Usage:
  python tools/preview_zip.py --program target/release/xenon-viewer.exe
      --notices NOTICES.txt --rust-copyright COPYRIGHT-library.html
      --ref refs/tags/preview-2026-12-12 --commit SHA
      --source-date-epoch SECONDS --project-url URL --sbom SBOM.json
      --out-dir DIR [--installer-files FOLDER]
It writes DIR/<zip>, DIR/<zip>.sha256, a copy of the SBOM under the
build's name and DIR/names.txt (what the build is called and what its
files are called, one `key=value` a line, for the steps that follow), and
prints what the zip holds. With --installer-files it also writes FOLDER,
which must not exist yet.
"""
import argparse
import datetime
import hashlib
import os
import re
import sys
import tomllib
import zipfile
from typing import NamedTuple

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import protected_files  # noqa: E402

PROGRAM = "Xenon.exe"
GUIDE = "READ ME FIRST.txt"
PACKAGE_DIR = "tools/preview-package"
GUIDE_IN_THE_ZIP = "read-me-first.txt"
GUIDE_WHEN_INSTALLED = "read-me-first-installed.txt"
FONTS_DIR = "crates/xenon-core/assets/fonts"
TAG = re.compile(r"^preview-(\d{4}-\d{2}-\d{2})(?:\.([1-9]\d?))?$")
GUIDE_MARKS = ("@VERSION@", "@WHAT@", "@COMMIT@", "@PROJECT@")
NOTES_MARKS = ("@WHAT@", "@SETUP@", "@SETUPSHA256@", "@ZIP@", "@SHA256@", "@COMMIT@", "@VERSION@", "@SBOM@")


class Label(NamedTuple):
    """What a build is called. `name` goes into file and folder names,
    `what` into sentences, and only a `published` build becomes a download."""

    name: str
    what: str
    published: bool


def label_for(ref, commit):
    """The label of a build of `commit` made for the git ref `ref`.

    A tag that begins with `preview-` and is not a date (with an optional
    `.N`) is refused rather than published under a name nobody chose."""
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("not a full commit id: %r" % commit)
    if ref.startswith("refs/tags/preview-"):
        tag = ref[len("refs/tags/"):]
        found = TAG.match(tag)
        if not found:
            raise ValueError("a preview tag is preview-YYYY-MM-DD or preview-YYYY-MM-DD.N, not %r" % tag)
        datetime.date.fromisoformat(found.group(1))
        what = "preview of %s" % found.group(1)
        if found.group(2):
            what += " (build %s)" % found.group(2)
        return Label(tag, what, True)
    return Label("preview-test-" + commit[:8], "a test build that was not published", False)


def top_folder(label):
    return "Xenon-" + label.name


def zip_name(label):
    return top_folder(label) + "-windows.zip"


def setup_name(label):
    return top_folder(label) + "-setup.exe"


def sbom_name(label):
    return top_folder(label) + ".spdx.json"


def title(label):
    return "Xenon for Windows: " + label.what


def names_file(label, version, commit, project_url):
    """What the steps after this one read: one `key=value` a line."""
    pairs = [("label", label.name), ("what", label.what), ("version", version), ("commit", commit[:8]),
             ("project", project_url), ("setup", setup_name(label)), ("zip", zip_name(label)),
             ("sbom", sbom_name(label)), ("title", title(label)), ("publish", "yes" if label.published else "no")]
    for key, value in pairs:
        if not value or "\n" in value or "\r" in value:
            raise ValueError("not a value for one line: %s=%r" % (key, value))
    return "".join("%s=%s\n" % pair for pair in pairs)


def read_names(text):
    """The pairs of a names file, as a dict."""
    return dict(line.split("=", 1) for line in text.splitlines() if "=" in line)


def workspace_version(root):
    with open(os.path.join(root, "Cargo.toml"), "rb") as f:
        return tomllib.load(f)["workspace"]["package"]["version"]


def fill(template, values, marks):
    """`template` with every mark replaced. Every mark must be there, and
    none may be left, so a template and its caller cannot drift apart."""
    text = template
    for mark in marks:
        if mark not in text:
            raise ValueError("the template has no %s" % mark)
        text = text.replace(mark, values[mark])
    left = sorted(set(re.findall(r"@[A-Z0-9]+@", text)))
    if left:
        raise ValueError("left in the template: %s" % ", ".join(left))
    return text


def fill_guide(template, version, label, commit, project_url):
    """The guide for one build. It must name the one thing to click."""
    text = fill(template, {"@VERSION@": version, "@WHAT@": label.what,
                           "@COMMIT@": commit[:8], "@PROJECT@": project_url}, GUIDE_MARKS)
    if 'double-click "%s"' % PROGRAM[:-4] not in text:
        raise ValueError("the guide does not name the one thing to click")
    return text


def release_notes(template, names, setup_digest, zip_digest):
    """The text of the release's page. `names` is a names file as a dict."""
    return fill(template, {"@WHAT@": names["what"], "@SETUP@": names["setup"], "@SETUPSHA256@": setup_digest,
                           "@ZIP@": names["zip"], "@SHA256@": zip_digest, "@COMMIT@": names["commit"],
                           "@VERSION@": names["version"], "@SBOM@": names["sbom"]}, NOTES_MARKS)


def crlf(raw):
    text = raw.decode("utf-8").replace("\r\n", "\n").replace("\r", "\n")
    return text.replace("\n", "\r\n").encode("utf-8")


def read(path):
    with open(path, "rb") as f:
        return f.read()


def font_licences(root):
    """`(family, licence text)` for every bundled font family. A family
    without its licence file stops the build: its font is in the program."""
    fonts = os.path.join(root, FONTS_DIR)
    found = []
    for family in sorted(os.listdir(fonts)):
        if not os.path.isdir(os.path.join(fonts, family)):
            continue
        licence = os.path.join(fonts, family, "OFL.txt")
        if not os.path.isfile(licence):
            raise ValueError("font family without its licence file: %s" % family)
        found.append((family, read(licence)))
    if not found:
        raise ValueError("no font family under %s" % FONTS_DIR)
    return found


def entries(root, program, guide, notices, rust_copyright):
    """The zip's entries, in the order they are stored: `(name, bytes)`."""
    package = os.path.join(root, PACKAGE_DIR)
    listed = [
        (PROGRAM, program),
        (GUIDE, crlf(guide.encode("utf-8"))),
        ("licenses/ABOUT THESE FILES.txt", crlf(read(os.path.join(package, "about-these-files.txt")))),
        ("licenses/Xenon-LICENSE.txt", crlf(read(os.path.join(root, "LICENSE")))),
        ("licenses/Xenon-NOTICE.txt", crlf(read(os.path.join(root, "NOTICE")))),
        ("licenses/Rust-crates.txt", crlf(notices)),
        ("licenses/Rust-standard-library.html", rust_copyright),
    ]
    for family, licence in font_licences(root):
        listed.append(("licenses/fonts/%s-OFL.txt" % family, crlf(licence)))
    for name, body in listed:
        if not body:
            raise ValueError("empty: %s" % name)
        if name.endswith(".txt") and (b"\r\n" not in body or body.replace(b"\r\n", b"").count(b"\n")):
            raise ValueError("line ends are not all CRLF in %s" % name)
    return listed


def write_zip(path, top, listed, epoch):
    """Store `listed` under the folder `top`, every entry dated `epoch`."""
    when = datetime.datetime.fromtimestamp(epoch, datetime.timezone.utc)
    stamp = (max(when.year, 1980), when.month, when.day, when.hour, when.minute, when.second - when.second % 2)
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, body in listed:
            info = zipfile.ZipInfo("%s/%s" % (top, name), date_time=stamp)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o644 << 16
            z.writestr(info, body, compresslevel=9)
    with zipfile.ZipFile(path) as z:
        bad = z.testzip()
        if bad:
            raise ValueError("the zip does not read back: %s" % bad)
        return [(info.filename, info.file_size) for info in z.infolist()]


def write_folder(path, listed):
    """Write `listed` as files under the new folder `path`."""
    os.makedirs(path)
    for name, body in listed:
        target = os.path.join(path, *name.split("/"))
        os.makedirs(os.path.dirname(target), exist_ok=True)
        with open(target, "wb") as f:
            f.write(body)


def arguments(argv):
    parser = argparse.ArgumentParser(description="Put the Windows preview together as one zip.")
    for name in ("program", "notices", "rust-copyright", "ref", "commit", "project-url", "sbom", "out-dir"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--source-date-epoch", required=True, type=int)
    parser.add_argument("--installer-files")
    return parser.parse_args(argv)


def main(argv=None, root=protected_files.ROOT):
    args = arguments(argv)
    root = str(root)
    label = label_for(args.ref, args.commit)
    version = workspace_version(root)
    package = os.path.join(root, PACKAGE_DIR)
    program, notices, rust_copyright = read(args.program), read(args.notices), read(args.rust_copyright)
    guides = {name: fill_guide(read(os.path.join(package, name)).decode("utf-8"),
                               version, label, args.commit, args.project_url)
              for name in (GUIDE_IN_THE_ZIP, GUIDE_WHEN_INSTALLED)}
    listed = entries(root, program, guides[GUIDE_IN_THE_ZIP], notices, rust_copyright)
    if args.installer_files:
        write_folder(args.installer_files, entries(root, program, guides[GUIDE_WHEN_INSTALLED], notices, rust_copyright))
    sbom = read(args.sbom)
    if not sbom.strip():
        raise ValueError("the SBOM is empty: %s" % args.sbom)
    os.makedirs(args.out_dir, exist_ok=True)
    with open(os.path.join(args.out_dir, sbom_name(label)), "wb") as f:
        f.write(sbom)
    out = os.path.join(args.out_dir, zip_name(label))
    for name, size in write_zip(out, top_folder(label), listed, args.source_date_epoch):
        print("  %10d  %s" % (size, name))
    digest = hashlib.sha256(read(out)).hexdigest()
    with open(out + ".sha256", "w", encoding="ascii", newline="\n") as f:
        f.write("%s  %s\n" % (digest, zip_name(label)))
    with open(os.path.join(args.out_dir, "names.txt"), "w", encoding="utf-8", newline="\n") as f:
        f.write(names_file(label, version, args.commit, args.project_url))
    print("build: Xenon %s, %s, commit %s" % (version, label.what, args.commit[:8]))
    print("zip: %s, %d bytes" % (zip_name(label), os.path.getsize(out)))
    print("zip sha256: %s" % digest)
    print("program sha256: %s" % hashlib.sha256(program).hexdigest())
    return 0


if __name__ == "__main__":
    sys.exit(main())
