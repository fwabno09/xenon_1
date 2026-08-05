#!/usr/bin/env python3
"""tools/stamp-version --- SPEC-18 "Version-stamping script (specification)".

Rewrites the engine version at every *registered* site, or (``--check``)
verifies every registered site already agrees. The set of sites lives in a
site registry file (default: tools/version-sites.toml, itself a TOML
[[site]] array) --- adding a version site means adding a registry row, full
stop. This script deliberately never greps the tree for version-shaped
strings: spec18.tex names that approach and rejects it, because false
positives in test fixtures (a fixture .toml/.json that happens to contain
"0.1.0" for unrelated reasons) would make grep-stamping a fixture-corruption
generator. Every edit here is anchored to a *named, registered* file plus an
explicit key/pattern, nothing else.

Each [[site]] row has:
  name   -- unique label, used only in output (not a file path)
  path   -- file path, relative to --root (default: repo root)
  kind   -- one of:
    "toml-line"   a TOML file; `key` is a dotted path (e.g.
                  "workspace.package.version") to a string value.
    "json-line"   a JSON file; `key` is a dotted path the same way.
    "line-regex"  any text file; `pattern` is a regex with exactly ONE
                  capture group spanning just the version substring (for
                  header comment banners, container LABEL lines, docs
                  conf.py, etc. --- anything with no structured parser).
  key     -- required for toml-line/json-line.
  pattern -- required for line-regex.

For "toml-line"/"json-line" sites the *read* path (used by --check) fully
parses the file with the stdlib parser and walks the dotted key path, so a
missing key or a non-string value is a hard error, not a silent skip. The
*write* path (stamping a new version) still edits the file textually rather
than round-tripping through a TOML/JSON writer (which would reformat the
file and could silently eat comments) --- it locates the site's leaf key by
name (e.g. the last segment of "workspace.package.version" is "version")
and requires that key to appear as a quoted string assignment EXACTLY ONCE
in the file; more than one match is refused as ambiguous rather than guessed
at (see e.g. a package.json with both a top-level "version" and a nested
dependency's own "version" --- a real collision this tool must not paper
over). After every textual edit, the resulting text is re-parsed and the
dotted key re-read to confirm it now equals the new version exactly ---
this is the safety net against ever splicing the right-looking text in the
wrong place.

Every site is validated *before* any file is written: `--check` never
writes at all, and a plain stamp run computes every site's new file content
in memory first and only starts writing once every single site has
succeeded. A mid-run failure therefore leaves zero files touched --- the
alternative (some sites stamped, one left stale because it errored) is
exactly the version-skew-across-artifacts failure mode spec18.tex calls out
as release day's worst blast-radius-to-cause ratio.

Usage:
  python tools/stamp_version.py NEW_SEMVER [--registry PATH] [--root PATH]
  python tools/stamp_version.py --check     [--registry PATH] [--root PATH]

Exit codes: 0 success; 1 site/verification failure; 2 usage error.
"""
import argparse
import json
import re
import sys
import tomllib
from pathlib import Path

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$")

DEFAULT_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_REGISTRY = Path(__file__).resolve().parent / "version-sites.toml"

_VALID_KINDS = ("toml-line", "json-line", "line-regex")


class SiteError(Exception):
    """A single site's read, write, or registry entry failed; message is
    already formatted for stderr."""


def load_registry(registry_path: Path):
    """Parse the [[site]] rows, in file order (that order is what every
    caller iterates in --- no sorting, no dict-keyed reordering: the
    registry file's own declaration order is the deterministic order)."""
    try:
        with registry_path.open("rb") as f:
            doc = tomllib.load(f)
    except FileNotFoundError:
        raise SiteError("registry file not found: %s" % registry_path)
    except tomllib.TOMLDecodeError as exc:
        raise SiteError("registry %s: TOML parse error: %s" % (registry_path, exc))

    sites = doc.get("site", [])
    if not sites:
        raise SiteError("registry %s declares no [[site]] rows" % registry_path)

    seen_names = set()
    for s in sites:
        name = s.get("name")
        if not name:
            raise SiteError("a [[site]] row is missing 'name'")
        if name in seen_names:
            raise SiteError("duplicate site name %r in registry" % name)
        seen_names.add(name)
        if not s.get("path"):
            raise SiteError("site %r: missing 'path'" % name)
        kind = s.get("kind")
        if kind not in _VALID_KINDS:
            raise SiteError(
                "site %r: kind must be one of %s, got %r" % (name, _VALID_KINDS, kind)
            )
        if kind in ("toml-line", "json-line") and not s.get("key"):
            raise SiteError("site %r: kind %r requires 'key'" % (name, kind))
        if kind == "line-regex" and not s.get("pattern"):
            raise SiteError("site %r: kind 'line-regex' requires 'pattern'" % name)
    return sites


def _dotted_get(obj, dotted_key: str, site_name: str) -> str:
    cur = obj
    parts = dotted_key.split(".")
    for i, part in enumerate(parts):
        if not isinstance(cur, dict) or part not in cur:
            raise SiteError(
                "site %r: key path %r not found (stopped at %r)"
                % (site_name, dotted_key, ".".join(parts[: i + 1]))
            )
        cur = cur[part]
    if not isinstance(cur, str):
        raise SiteError(
            "site %r: value at %r is not a string (got %r)"
            % (site_name, dotted_key, cur)
        )
    return cur


def read_current_value(site: dict, root: Path) -> str:
    """Structurally read (parse, don't grep) the current version string at
    `site`. Used by --check, which never writes anything."""
    path = root / site["path"]
    name = site["name"]
    if not path.is_file():
        raise SiteError("site %r: file not found: %s" % (name, path))
    text = path.read_text(encoding="utf-8")
    kind = site["kind"]

    if kind == "toml-line":
        try:
            doc = tomllib.loads(text)
        except tomllib.TOMLDecodeError as exc:
            raise SiteError("site %r: TOML parse error: %s" % (name, exc))
        return _dotted_get(doc, site["key"], name)

    if kind == "json-line":
        try:
            doc = json.loads(text)
        except json.JSONDecodeError as exc:
            raise SiteError("site %r: JSON parse error: %s" % (name, exc))
        return _dotted_get(doc, site["key"], name)

    # line-regex
    pattern = re.compile(site["pattern"], re.MULTILINE)
    matches = list(pattern.finditer(text))
    if not matches:
        raise SiteError("site %r: pattern matched nothing in %s" % (name, path))
    if len(matches) > 1:
        raise SiteError(
            "site %r: pattern matched %d places in %s (ambiguous)"
            % (name, len(matches), path)
        )
    return matches[0].group(1)


def _leaf_key_regex(dotted_key: str, kind: str) -> re.Pattern:
    """A regex whose group(2) spans exactly the quoted version value for the
    dotted key's LEAF segment (e.g. "version" out of
    "workspace.package.version") --- group(1) is everything up to and
    including the opening quote, group(3) is the closing quote, so a
    replacement can preserve indentation/comments/surrounding text on that
    line untouched."""
    leaf = dotted_key.rsplit(".", 1)[-1]
    if kind == "toml-line":
        # `  version = "1.2.3"` --- bare TOML key assigned a quoted string.
        return re.compile(r'^(\s*%s\s*=\s*")([^"]*)(")' % re.escape(leaf), re.MULTILINE)
    # json-line: `"version": "1.2.3"`
    return re.compile(r'("%s"\s*:\s*")([^"]*)(")' % re.escape(leaf), re.MULTILINE)


def compute_new_text(site: dict, root: Path, new_version: str):
    """Return (path, old_text, new_text) for `site` stamped to
    `new_version`. Writes nothing --- callers gather every site's result
    first and only write to disk once every site in the run has succeeded
    (see module docstring: all-or-nothing, no partial version skew)."""
    path = root / site["path"]
    name = site["name"]
    if not path.is_file():
        raise SiteError("site %r: file not found: %s" % (name, path))
    old_text = path.read_text(encoding="utf-8")
    kind = site["kind"]

    if kind == "line-regex":
        pattern = re.compile(site["pattern"], re.MULTILINE)
        matches = list(pattern.finditer(old_text))
        value_group = 1
    else:
        pattern = _leaf_key_regex(site["key"], kind)
        matches = list(pattern.finditer(old_text))
        value_group = 2

    if not matches:
        raise SiteError("site %r: pattern/key matched nothing in %s" % (name, path))
    if len(matches) > 1:
        raise SiteError(
            "site %r: pattern/key matched %d places in %s (ambiguous; refusing to guess)"
            % (name, len(matches), path)
        )
    start, end = matches[0].span(value_group)
    new_text = old_text[:start] + new_version + old_text[end:]

    # Structural re-validation: the edit must read back correctly through
    # the SAME read path --check uses, or it's rejected here rather than
    # written.
    if kind in ("toml-line", "json-line"):
        loader = tomllib.loads if kind == "toml-line" else json.loads
        try:
            reparsed = loader(new_text)
        except Exception as exc:
            raise SiteError(
                "site %r: edit produced invalid %s: %s"
                % (name, "TOML" if kind == "toml-line" else "JSON", exc)
            )
        got = _dotted_get(reparsed, site["key"], name)
        if got != new_version:
            raise SiteError(
                "site %r: post-edit re-parse read %r, expected %r "
                "(edit missed the real key)" % (name, got, new_version)
            )
    else:
        recheck = re.compile(site["pattern"], re.MULTILINE)
        rematches = list(recheck.finditer(new_text))
        if len(rematches) != 1 or rematches[0].group(1) != new_version:
            raise SiteError(
                "site %r: post-edit re-check did not read back %r" % (name, new_version)
            )

    return path, old_text, new_text


def cmd_check(sites, root: Path) -> int:
    values = []
    errors = []
    for s in sites:
        try:
            values.append((s["name"], read_current_value(s, root)))
        except SiteError as exc:
            errors.append(str(exc))
    if errors:
        for e in errors:
            print("stamp-version: FAIL: %s" % e, file=sys.stderr)
        return 1
    distinct = sorted(set(v for _, v in values))
    if len(distinct) > 1:
        print(
            "stamp-version: FAIL: version sites disagree (%d distinct values):"
            % len(distinct),
            file=sys.stderr,
        )
        for name, v in values:
            print("  %-28s %s" % (name, v), file=sys.stderr)
        return 1
    print(
        "stamp-version: OK: %d site(s) agree on version %s" % (len(values), distinct[0]),
        file=sys.stderr,
    )
    return 0


def cmd_stamp(sites, root: Path, new_version: str) -> int:
    if not SEMVER_RE.match(new_version):
        print(
            "stamp-version: FAIL: %r is not a valid semver (X.Y.Z[-pre][+build])"
            % new_version,
            file=sys.stderr,
        )
        return 2

    planned = []
    for s in sites:
        try:
            planned.append((s["name"],) + compute_new_text(s, root, new_version))
        except SiteError as exc:
            print("stamp-version: FAIL: %s" % exc, file=sys.stderr)
            print("stamp-version: no files were written (all-or-nothing)", file=sys.stderr)
            return 1

    for name, path, old_text, new_text in planned:
        if old_text == new_text:
            print(
                "stamp-version: %-28s unchanged (already %s)" % (name, new_version),
                file=sys.stderr,
            )
            continue
        path.write_text(new_text, encoding="utf-8")
        print("stamp-version: %-28s stamped -> %s" % (name, new_version), file=sys.stderr)
    return 0


def main(argv) -> int:
    parser = argparse.ArgumentParser(prog="stamp-version")
    parser.add_argument("new_version", nargs="?", help="new engine semver, e.g. 0.2.0")
    parser.add_argument(
        "--check", action="store_true", help="verify all sites agree; write nothing"
    )
    parser.add_argument("--registry", type=Path, default=DEFAULT_REGISTRY)
    parser.add_argument("--root", type=Path, default=DEFAULT_ROOT)
    args = parser.parse_args(argv)

    if args.check and args.new_version:
        print("stamp-version: --check takes no version argument", file=sys.stderr)
        return 2
    if not args.check and not args.new_version:
        print("stamp-version: usage: stamp-version NEW_SEMVER | --check", file=sys.stderr)
        return 2

    try:
        sites = load_registry(args.registry)
    except SiteError as exc:
        print("stamp-version: FAIL: %s" % exc, file=sys.stderr)
        return 2

    root = args.root.resolve()
    if args.check:
        return cmd_check(sites, root)
    return cmd_stamp(sites, root, args.new_version)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
