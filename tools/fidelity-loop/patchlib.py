"""Tiny helpers for byte-exact, line-ending-preserving source patches (a pure-CRLF or pure-LF file is edited in LF space
and written back with its own endings; mixed endings are refused)."""
import os

# the checkout to patch: XENON_WT, else the repository this file lives in
WT = os.environ.get("XENON_WT") or os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def path(rel):
    return os.path.join(WT, *rel.split("/"))


def load(rel):
    d = open(path(rel), "rb").read()
    crlf = d.count(b"\r\n")
    bare = d.count(b"\n") - crlf
    assert crlf == 0 or bare == 0, f"{rel}: mixed line endings ({crlf} CRLF, {bare} LF)"
    s = d.decode("utf-8")
    if crlf:
        s = s.replace("\r\n", "\n")
    return s, crlf > 0


def save(rel, s, is_crlf):
    if is_crlf:
        s = s.replace("\n", "\r\n")
    open(path(rel), "wb").write(s.encode("utf-8"))


def sub(s, old, new, count=1):
    n = s.count(old)
    assert n == count, f"expected {count} match(es), found {n}: {old[:90]!r}"
    return s.replace(old, new)
