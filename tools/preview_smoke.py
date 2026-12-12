#!/usr/bin/env python3
"""Try the Windows preview zip the way the person who downloads it would:
unpack it into an empty folder and start what is inside (SPEC-18 REL-REQ-7
asks for tests of the packaged artifact, not of the build tree).

1. Unpack, with Windows' own Expand-Archive, into a folder whose name has
   a space in it; look at what came out.
2. Start the program as a command on a test port: its one line, its home
   page, /api/about, and that the page names no address off this computer
   (VV-INV-2).
3. Open a copy of a small presentation, draw a slide, type a note, save:
   the copy changes, the file as it was is kept, and the program opens
   what it saved.
4. Start the program bare, with no option, which is what a double-click
   does (docs/decisions/arch-007-starting-as-an-application.md): it comes
   up on its usual address, on 127.0.0.1 only, and says so in plain words;
   a second bare start finds it, says so and ends by itself. Each bare
   start asks the computer to open a browser tab. This part is left out,
   and said to be, when another program holds the usual address.

Every process started here uses a data folder inside WORK_DIR, so nobody's
own Xenon folder is read or written. Windows only. On GitHub a failed
check is also told as an error on the run's own page.

Usage: python tools/preview_smoke.py THE.zip WORK_DIR [--deck FILE.pptx]
WORK_DIR must not exist yet. Exit 0 if every check passed.
"""
import argparse
import hashlib
import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
import traceback
import urllib.error
import urllib.request

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import preview_test_report  # noqa: E402
import protected_files  # noqa: E402

USUAL_PORT = 7391
TEST_PORT = 7811
PROGRAM = "Xenon.exe"
GUIDE = "READ ME FIRST.txt"
APP_NAME = "Xenon Viewer"
DEFAULT_DECK = "corpus/00_smoke/three-slides.pptx"
NOTE = "Typed by the preview's own test."
OFF_MACHINE = (b"http://", b"https://", b"//cdn", b"//fonts.")

TOLD = 12
results = []
failed = []


def check(label, ok, detail=""):
    results.append(bool(ok))
    line = "%s%s" % (label, ("  [%s]" % detail) if detail else "")
    if not ok:
        failed.append(line)
    print("%s  %s" % ("ok  " if ok else "FAIL", line), flush=True)


def finish(what, environ=os.environ, out=sys.stdout):
    """Say how the checks went and return the exit code. On GitHub the
    failed ones are also an error on the run's own page."""
    print("RESULT: %d of %d checks passed" % (sum(results), len(results)), file=out)
    if failed and environ.get("GITHUB_ACTIONS") == "true":
        told = [line[:500] for line in failed[:TOLD]]
        if len(failed) > TOLD:
            told.append("... and %d more" % (len(failed) - TOLD))
        title = "%s: %d of %d checks failed" % (what, len(failed), len(results))
        print(preview_test_report.annotation(title, "\n".join(told)), file=out)
    out.flush()
    return 0 if all(results) else 1


def loudly(what, run, environ=os.environ, out=sys.stdout):
    """`run()`. On GitHub, whatever stops it is also told on the run's own
    page, where it can be read without the job's log."""
    try:
        return run()
    except (Exception, SystemExit) as error:
        said = not isinstance(error, SystemExit) or isinstance(error.code, str)
        if said and environ.get("GITHUB_ACTIONS") == "true":
            words = "".join(traceback.format_exception(type(error), error, error.__traceback__))
            print(preview_test_report.annotation("%s stopped" % what, words[-1800:]), file=out)
            out.flush()
        raise


def port_free(port):
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        try:
            s.bind(("127.0.0.1", port))
            return True
        except OSError:
            return False


def wait_for(port, seconds=30):
    end = time.time() + seconds
    while time.time() < end:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.5):
                return True
        except OSError:
            time.sleep(0.2)
    return False


def call(port, method, path, body=None):
    data = body.encode("utf-8") if isinstance(body, str) else body
    request = urllib.request.Request("http://127.0.0.1:%d%s" % (port, path), data=data, method=method)
    try:
        with urllib.request.urlopen(request, timeout=60) as r:
            return r.status, r.read()
    except urllib.error.HTTPError as e:
        return e.code, e.read()


def is_xenon(port):
    try:
        return json.loads(call(port, "GET", "/api/about")[1]).get("name") == APP_NAME
    except (OSError, ValueError):
        return False


def listeners(port):
    """`(address, process id)` of whatever listens on `port`."""
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         "Get-NetTCPConnection -LocalPort %d -State Listen | ForEach-Object "
         "{ $_.LocalAddress + ' ' + $_.OwningProcess }" % port],
        capture_output=True, text=True).stdout
    return [tuple(line.split()) for line in out.splitlines() if line.strip()]


def said(path):
    with open(path, "rb") as f:
        return f.read().decode("utf-8", "replace")


def digest(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


def start(exe, args, out_path, env):
    with open(out_path, "wb") as out:
        return subprocess.Popen([exe, *args], stdin=subprocess.DEVNULL, stdout=out,
                                stderr=subprocess.STDOUT, env=env, cwd=os.path.dirname(exe))


def stop(proc):
    proc.terminate()
    proc.wait(timeout=20)


def unpack(zip_path, base):
    """Step 1. Returns the unpacked folder."""
    home = os.path.join(base, "Jane Doe", "Downloads")
    os.makedirs(home)
    if "'" in zip_path + home:
        raise SystemExit("a path with an apostrophe would need other quoting")
    subprocess.run(["powershell", "-NoProfile", "-Command",
                    "Expand-Archive -LiteralPath '%s' -DestinationPath '%s'" % (zip_path, home)], check=True)
    tops = os.listdir(home)
    check("the zip unpacks to one folder", len(tops) == 1, ", ".join(tops))
    folder = os.path.join(home, tops[0])
    names = sorted(os.listdir(folder))
    check("that folder holds the guide, the program and the licences, and nothing else",
          names == sorted([GUIDE, PROGRAM, "licenses"]), ", ".join(names))
    raw = open(os.path.join(folder, GUIDE), "rb").read()
    bare = raw.replace(b"\r\n", b"")
    check("the guide has Windows line ends throughout", raw.count(b"\r\n") > 5 and b"\n" not in bare and b"\r" not in bare)
    guide = raw.decode("utf-8")
    check("the guide names the one thing to click, and no placeholder is left in it",
          'double-click "Xenon"' in guide and not re.search("@[A-Z0-9]+@", guide))
    licences = [n for _, _, files in os.walk(os.path.join(folder, "licenses")) for n in files]
    check("the licence files are there", len(licences) >= 6, "%d files" % len(licences))
    return folder


def as_a_command(exe, base, data_dir):
    """Step 2."""
    if not port_free(TEST_PORT):
        raise SystemExit("port %d is taken; nothing was started" % TEST_PORT)
    log = os.path.join(base, "command said.txt")
    proc = start(exe, ["--port", str(TEST_PORT), "--data-dir", data_dir], log, dict(os.environ))
    try:
        check("as a command, the packaged program starts and listens", wait_for(TEST_PORT), "pid %d" % proc.pid)
        status, body = call(TEST_PORT, "GET", "/")
        check("its home page answers", status == 200 and b"<html" in body.lower(), "%d, %d bytes" % (status, len(body)))
        check("the page names no address outside this computer (VV-INV-2)", not any(o in body for o in OFF_MACHINE))
        status, body = call(TEST_PORT, "GET", "/api/about")
        check("/api/about names the program", json.loads(body).get("name") == APP_NAME, body.decode("utf-8", "replace"))
    finally:
        stop(proc)
    check("the test port is free again", port_free(TEST_PORT))
    check("as a command it prints its one line",
          said(log) == "xenon-viewer: http://127.0.0.1:%d  (loopback only; ctrl-c to stop)\n" % TEST_PORT, said(log).strip()[:70])


def edit_and_save(exe, base, data_dir, deck):
    """Step 3."""
    docs = os.path.join(base, "Jane Doe", "Documents")
    os.makedirs(docs)
    copy = os.path.join(docs, "A copy to try.pptx")
    shutil.copyfile(deck, copy)
    before = digest(copy)
    proc = start(exe, ["--port", str(TEST_PORT), "--data-dir", data_dir],
                 os.path.join(base, "edit said.txt"), dict(os.environ))
    try:
        check("the program is up again for the edit", wait_for(TEST_PORT) and is_xenon(TEST_PORT))
        status, body = call(TEST_PORT, "POST", "/api/open", copy)
        state = json.loads(body)
        slides = state.get("slide_count", 0)
        check("it opens the copy", status == 200 and state.get("open") is True and slides > 0, "%d slides" % slides)
        status, png = call(TEST_PORT, "GET", "/api/slide?n=0")
        check("it draws the first slide", status == 200 and png[:8] == b"\x89PNG\r\n\x1a\n", "%d, %d bytes" % (status, len(png)))
        ops = json.dumps({"ops": [{"set_slide_notes": {"slide": 0, "text": NOTE}}]})
        status, body = call(TEST_PORT, "POST", "/api/edit", ops)
        check("it takes a typed note", status == 200, "%d %s" % (status, body[:80].decode("utf-8", "replace")))
        status, body = call(TEST_PORT, "POST", "/api/save/here", "")
        check("it saves over the copy it opened", status == 200, "%d %s" % (status, body[:80].decode("utf-8", "replace")))
        check("the copy on disk changed", digest(copy) != before)
        kept = os.path.join(data_dir, "backups")
        versions = sorted(os.listdir(kept)) if os.path.isdir(kept) else []
        as_it_was = [v for v in versions if digest(os.path.join(kept, v)) == before]
        check("the file as it was is kept among the versions", len(as_it_was) == 1,
              "%d kept, %d equal to the original" % (len(versions), len(as_it_was)))
        status, body = call(TEST_PORT, "POST", "/api/open", copy)
        state = json.loads(body)
        check("it opens what it saved, with as many slides",
              status == 200 and state.get("open") is True and state.get("slide_count") == slides)
    finally:
        stop(proc)


def bare_starts(exe, base, env):
    """Step 4."""
    if not port_free(USUAL_PORT):
        print("note  the usual address (port %d) is taken: the bare starts are NOT tried" % USUAL_PORT, flush=True)
        return
    first_said = os.path.join(base, "first start said.txt")
    first = start(exe, [], first_said, env)
    try:
        check("a bare start brings Xenon up on its usual address",
              wait_for(USUAL_PORT) and is_xenon(USUAL_PORT), "pid %d" % first.pid)
        check("... on 127.0.0.1 only, and it is this program",
              listeners(USUAL_PORT) == [("127.0.0.1", str(first.pid))], str(listeners(USUAL_PORT)))
        time.sleep(1.0)
        words = said(first_said)
        check("... its window says that Xenon is running, and gives the address",
              "Xenon is running." in words and "http://127.0.0.1:%d" % USUAL_PORT in words,
              (words.strip().splitlines() or [""])[0][:60])
        check("... and it keeps running", first.poll() is None)
        began = time.time()
        second_said = os.path.join(base, "second start said.txt")
        second = start(exe, [], second_said, env)
        code = second.wait(timeout=60)
        check("a second bare start ends by itself with code 0", code == 0,
              "code %d after %.1f s" % (code, time.time() - began))
        check("... having said that Xenon is already running", "Xenon is already running." in said(second_said))
        check("... and the first one still answers", is_xenon(USUAL_PORT))
    finally:
        stop(first)
    time.sleep(0.5)
    check("the usual address is free again afterwards", port_free(USUAL_PORT))


def trial(argv, root):
    parser = argparse.ArgumentParser(description="Try the Windows preview zip from an empty folder.")
    parser.add_argument("zip")
    parser.add_argument("work_dir")
    parser.add_argument("--deck", default=os.path.join(str(root), DEFAULT_DECK))
    args = parser.parse_args(argv)
    if os.name != "nt":
        raise SystemExit("this test starts a Windows program: run it on Windows")
    base = os.path.abspath(args.work_dir)
    if os.path.exists(base):
        raise SystemExit("the work folder exists already: choose a new one")
    data_dir = os.path.join(base, "xenon data")
    folder = unpack(os.path.abspath(args.zip), base)
    exe = os.path.join(folder, PROGRAM)
    as_a_command(exe, base, data_dir)
    edit_and_save(exe, base, data_dir, args.deck)
    bare_starts(exe, base, dict(os.environ, XENON_DATA_DIR=data_dir))
    return finish("the zip's trial")


def main(argv=None, root=protected_files.ROOT):
    return loudly("the zip's trial", lambda: trial(argv, root))


if __name__ == "__main__":
    sys.exit(main())
