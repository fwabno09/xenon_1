#!/usr/bin/env python3
"""Turn a GitHub Actions pull_request event's `labels` array into the
plain-text, one-name-per-line file tools/check_pr_requirement_id.py's
optional labels-file argument expects --- SPEC-21 DEV-REQ-2 (spec-touch
label route).

GitHub hands a workflow the PR's current labels as
`github.event.pull_request.labels`: a JSON array of label *objects*
(`{"name": "spec-touch", "color": "...", ...}`, plus fields this tool does
not need). `check_pr_requirement_id.py` only wants the names, one per
line, matching the same plain-text convention its PR-body input already
uses. This script is that translation step, kept as its own small, byte-
in/byte-out file (rather than inlined into ci.yml's `run:` block) so it is
independently unit-testable the same way every other checker in this
directory is (see tools/test_extract_pr_labels.py) and so the YAML step
that invokes it stays a two-line `printf | python3` pipeline, matching the
sibling PR-body step's own injection-avoidance shape (write untrusted/
structured data to a file via `env:` indirection, then hand the *file
path* --- never the content itself --- to a `run:` command line).

Usage: python3 tools/extract_pr_labels.py <json-file> <out-file>
  e.g. python3 tools/extract_pr_labels.py "$RUNNER_TEMP/pr_labels.json" \\
                                           "$RUNNER_TEMP/pr_labels.txt"

Input: `json-file` holds the JSON text of the labels array (an empty file,
or a file containing `[]` or `null`, both mean "zero labels" --- a PR can
genuinely carry none, and that must not be treated as an error). Malformed
JSON, or JSON whose top level isn't an array, likewise degrades to "zero
labels" rather than failing the run --- a CI wiring bug in how this file
gets populated should not silently pass every PR through this checker's
`spec-touch` route (see check_pr_requirement_id.py: the checker's own
default posture when the label route contributes nothing is "diff must
still cite an id or attest", which is the safe failure direction), and it
also should not spin the whole job into an unrelated crash unrelated to
the actual requirement-id gate this machinery serves.

Output: `out-file` is (re)written from scratch (truncated, never
appended) with one label name per line, in the input array's own order,
skipping any array entry that isn't an object with a string `name` field.

Exit 0 always (best-effort translation, not itself a gate); exit 2 only on
usage or filesystem errors (can't read `json-file`'s directory, can't
write `out-file`'s directory) --- never on malformed *content*, which is
data, not a program error.
"""
import json
import sys
from pathlib import Path


def extract(json_text: str):
    """Return the list of label names found in `json_text`, preserving the
    JSON array's own order (this function does not sort or dedupe --- the
    checker's own `has_spec_touch_label` does membership-only matching, so
    order/duplicates never change its answer, but a caller inspecting this
    function's return value directly should not assume either property).
    Any input that is not a JSON array of objects-with-a-string-`name`
    (empty text, `null`, a bare object, malformed JSON, an array of
    non-objects, objects missing `name`) degrades to an empty list rather
    than raising --- see the module docstring's own reasoning for why a
    translation-layer bug must fail toward "no labels seen", not toward a
    crash or a false-positive label."""
    try:
        data = json.loads(json_text) if json_text.strip() else []
    except json.JSONDecodeError:
        return []
    if not isinstance(data, list):
        return []
    names = []
    for item in data:
        if isinstance(item, dict) and isinstance(item.get("name"), str):
            names.append(item["name"])
    return names


def main(argv):
    if len(argv) != 3:
        print("usage: extract_pr_labels.py <json-file> <out-file>", file=sys.stderr)
        return 2
    json_path, out_path = argv[1], argv[2]
    try:
        json_text = Path(json_path).read_text(encoding="utf-8", errors="replace")
    except OSError as exc:
        print(
            "extract_pr_labels: cannot read %r: %s" % (json_path, exc),
            file=sys.stderr,
        )
        return 2
    names = extract(json_text)
    try:
        # write_text truncates any pre-existing content -- a stale label
        # list left over from a prior run in the same $RUNNER_TEMP must
        # never leak into this run's output (see
        # tools/test_extract_pr_labels.py's own overwrite test).
        Path(out_path).write_text(
            "".join(name + "\n" for name in names), encoding="utf-8"
        )
    except OSError as exc:
        print(
            "extract_pr_labels: cannot write %r: %s" % (out_path, exc),
            file=sys.stderr,
        )
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
