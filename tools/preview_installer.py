#!/usr/bin/env python3
"""The Windows preview's installer: compile it, then try it.

The installer is the file a person downloads. Opened, it puts Xenon on
their computer for them alone, with an entry in the Start menu, an icon on
the desktop, and an entry among Windows' installed apps to remove it by.
It is an Inno Setup installer, compiled from
tools/preview-package/xenon-setup.iss with the compiler that GitHub's
Windows runner carries
(docs/decisions/release-002-windows-preview-installer.md). Like the zip it
is made by .github/workflows/preview.yml and by nothing else (SPEC-18
REL-REQ-1).

  python tools/preview_installer.py compile --files FOLDER --out-dir DIR
      FOLDER is what `preview_zip.py --installer-files` wrote, and DIR
      holds its names.txt. Adds the icon and Inno Setup's licence to
      FOLDER, compiles, and writes DIR/<setup>, DIR/<setup>.sha256 and
      DIR/release-notes.md.

  python tools/preview_installer.py try --files FOLDER --out-dir DIR WORK_DIR
      Runs the installer as a double-click does, only without its windows
      (SPEC-18 REL-REQ-7 asks for tests of the packaged artifact):
        1. install: where the files went, that they are FOLDER's byte for
           byte, the two shortcuts, the entry among the installed apps;
        2. start Xenon from its Start-menu entry; while it runs, ask the
           installer and the uninstaller to run (both should stop and
           change nothing: told on the run's page, and not a reason to
           fail);
        3. install over it, as the next preview will;
        4. the installed program passes the zip's trial (preview_smoke);
        5. remove it: what was installed is gone, and the folder with a
           person's own list and versions is left as it was.
      It installs for the account that runs it and removes it again. It
      refuses to start where Xenon is installed already, so it cannot
      touch a person's own Xenon. Windows only. WORK_DIR must not exist.
"""
import argparse
import collections
import hashlib
import os
import re
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import preview_build  # noqa: E402
import preview_smoke as smoke  # noqa: E402
import preview_test_report  # noqa: E402
import preview_zip  # noqa: E402
import protected_files  # noqa: E402

SCRIPT = "tools/preview-package/xenon-setup.iss"
ICON = "tools/preview-package/xenon.ico"
ICON_AS = "Xenon.ico"
COMPILER = "ISCC.exe"
COMPILER_FOLDER = "Inno Setup 6"
ITS_LICENCE = "license.txt"
LICENCE_AS = "licenses/Inno-Setup-LICENSE.txt"
DEFINES = ("Version", "Numbers", "What", "ProjectUrl", "Files", "OutputDir", "OutputName")
NOT_IN_A_VALUE = '"{};\r\n'

APP_ID = "{9793ABE4-591A-44F5-B548-CDA7BB4B8F98}"
UNINSTALL_KEY = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + APP_ID + "_is1"
LISTED_AS = "Xenon (preview)"
FOLDER = "Xenon"
SHORTCUT = "Xenon.lnk"
UNINSTALLER = "unins000.exe"
ITS_OWN = ("unins000.exe", "unins000.dat", "unins000.msg")
QUIET = ("/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART")
CANNOT_PROCEED = 7  # Inno Setup's exit code when "Preparing to Install" stops it (8: and asks for a restart)
PATIENCE = 120  # seconds for one run of the installer or the uninstaller

Places = collections.namedtuple("Places", "app start_menu desktop documents data")
asides = []


# ---------------------------------------------------------------- compile

def numbers_of(version):
    """`version` as the up to four numbers a Windows version resource takes."""
    found = re.match(r"\d+(\.\d+){0,3}", version)
    if not found:
        raise ValueError("no version number in %r" % version)
    return found.group(0)


def defines(names, files, out_dir):
    """The compiler's /D options: every name the script leaves open."""
    setup = names["setup"]
    if not setup.endswith(".exe"):
        raise ValueError("the installer's name does not end in .exe: %s" % setup)
    values = {"Version": names["version"], "Numbers": numbers_of(names["version"]), "What": names["what"],
              "ProjectUrl": names["project"], "Files": os.path.abspath(files),
              "OutputDir": os.path.abspath(out_dir), "OutputName": setup[:-4]}
    for name in DEFINES:
        if not values[name] or any(c in values[name] for c in NOT_IN_A_VALUE):
            raise ValueError("not a value the installer's script can take: %s=%r" % (name, values[name]))
    return ["/D%s=%s" % (name, values[name]) for name in DEFINES]


def compiler_candidates(environ, which=shutil.which):
    """Where the compiler may be: where Inno Setup installs itself first,
    because its licence is there. An ISCC.exe on the PATH can be a stand-in
    in a folder of such stand-ins (a hosted runner has one)."""
    places = []
    for variable in ("ProgramFiles(x86)", "ProgramFiles"):
        if environ.get(variable):
            places.append(os.path.join(environ[variable], COMPILER_FOLDER, COMPILER))
    on_path = which("ISCC")
    if on_path:
        places.append(on_path)
    return places


def find_compiler(environ=os.environ, is_file=os.path.isfile, which=shutil.which):
    places = compiler_candidates(environ, which)
    for place in places:
        if is_file(place):
            return place
    raise SystemExit("Inno Setup's compiler (%s) was not found. Looked at: %s"
                     % (COMPILER, "; ".join(places) or "the PATH only"))


def engine_of(said):
    """The compiler's version, from what it printed."""
    for line in said:
        found = re.search(r"Compiler engine version: (.+)", line)
        if found:
            return found.group(1).strip()
    return "Inno Setup, version not printed"


def add_to_files(files, compiler, root):
    """Put the icon and Inno Setup's own licence among the files: its setup
    and uninstall programs go to every computer the installer runs on."""
    folder = os.path.dirname(compiler)
    licence = sorted(name for name in os.listdir(folder) if name.lower() == ITS_LICENCE)
    if not licence:
        raise SystemExit("no %s beside the compiler; the folder holds: %s"
                         % (ITS_LICENCE, ", ".join(sorted(os.listdir(folder))[:40])))
    shutil.copyfile(os.path.join(folder, licence[0]), os.path.join(files, *LICENCE_AS.split("/")))
    shutil.copyfile(os.path.join(root, *ICON.split("/")), os.path.join(files, ICON_AS))


def read_text(path):
    with open(path, encoding="utf-8") as f:
        return f.read()


def told_on_github(line, environ, out):
    if environ.get("GITHUB_ACTIONS") == "true":
        print(line, file=out)
    out.flush()


def compile_installer(files, out_dir, root, environ=os.environ, run=preview_build.run_and_keep, out=sys.stdout,
                      which=shutil.which):
    """Compile the installer and write what goes with it. The exit code."""
    names = preview_zip.read_names(read_text(os.path.join(out_dir, "names.txt")))
    compiler = find_compiler(environ, which=which)
    add_to_files(files, compiler, root)
    command = [compiler, *defines(names, files, out_dir), os.path.join(root, *SCRIPT.split("/"))]
    print("compiler: %s" % compiler, file=out)
    out.flush()
    code, said = run(command, root, dict(environ))
    setup = os.path.join(out_dir, names["setup"])
    if code != 0 or not os.path.isfile(setup):
        print("the installer did not compile: code %d" % code, file=out)
        last = "".join(said[-25:])[-2500:] or "(the compiler printed nothing)"
        told_on_github(preview_test_report.annotation("the installer did not compile (code %d)" % code, last),
                       environ, out)
        return 1
    digest = hashlib.sha256(preview_zip.read(setup)).hexdigest()
    with open(setup + ".sha256", "w", encoding="ascii", newline="\n") as f:
        f.write("%s  %s\n" % (digest, names["setup"]))
    zip_digest = read_text(os.path.join(out_dir, names["zip"] + ".sha256")).split()[0]
    template = read_text(os.path.join(root, preview_zip.PACKAGE_DIR, "release-notes.md"))
    with open(os.path.join(out_dir, "release-notes.md"), "w", encoding="utf-8", newline="\n") as f:
        f.write(preview_zip.release_notes(template, names, digest, zip_digest))
    facts = "%s, %d bytes, sha256 %s, compiled with %s" % (
        names["setup"], os.path.getsize(setup), digest, engine_of(said))
    print("installer: " + facts, file=out)
    told_on_github(preview_test_report.annotation("the installer", facts, level="notice"), environ, out)
    return 0


# -------------------------------------------------------------------- try

def tree(folder):
    """Every file under `folder`: its name, with `/`, and its SHA-256."""
    found = {}
    for where, _, files in os.walk(folder):
        for name in files:
            path = os.path.join(where, name)
            found[os.path.relpath(path, folder).replace(os.sep, "/")] = smoke.digest(path)
    return found


def differences(installed, source):
    """What tells an installed folder from the folder it was made from, a
    line a file. The uninstaller's own files come from the installer."""
    lines = ["missing: " + name for name in sorted(set(source) - set(installed))]
    lines += ["changed: " + name for name in sorted(set(source) & set(installed)) if source[name] != installed[name]]
    lines += ["not from the folder: " + name for name in sorted(set(installed) - set(source)) if name not in ITS_OWN]
    return lines


def same_place(a, b):
    return bool(a) and bool(b) and os.path.normcase(os.path.normpath(a)) == os.path.normcase(os.path.normpath(b))


def powershell(script):
    """What a PowerShell script prints, as lines."""
    done = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", script],
                          capture_output=True, text=True, timeout=120)
    return [line.strip() for line in done.stdout.splitlines() if line.strip()]


def quoted(path):
    return "'%s'" % path.replace("'", "''")


def shortcut(path):
    """`(what it starts, the folder it starts it in)`, or None without one."""
    if not os.path.isfile(path):
        return None
    lines = powershell("$s = (New-Object -ComObject WScript.Shell).CreateShortcut(%s); "
                       "'target=' + $s.TargetPath; 'folder=' + $s.WorkingDirectory" % quoted(path))
    read = dict(line.split("=", 1) for line in lines if "=" in line)
    return read.get("target", ""), read.get("folder", "")


def program_of(pid):
    lines = powershell("(Get-Process -Id %d).Path" % int(pid))
    return lines[0] if lines else ""


def known_folder(number):
    """A folder of the account's, asked of Windows by its CSIDL number."""
    import ctypes
    buffer = ctypes.create_unicode_buffer(600)
    if ctypes.windll.shell32.SHGetFolderPathW(None, number, None, 0, buffer) != 0:
        raise OSError("Windows did not say where folder %d is" % number)
    return buffer.value


def places():
    local = known_folder(0x1C)
    return Places(app=os.path.join(local, "Programs", FOLDER),
                  start_menu=os.path.join(known_folder(0x02), SHORTCUT),
                  desktop=os.path.join(known_folder(0x10), SHORTCUT),
                  documents=known_folder(0x05), data=os.path.join(local, FOLDER))


def listed():
    """The entry among the account's installed apps, or None."""
    import winreg
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY) as key:
            values, index = {}, 0
            while True:
                try:
                    name, value, _ = winreg.EnumValue(key, index)
                except OSError:
                    return values
                values[name] = value
                index += 1
    except FileNotFoundError:
        return None


def last_of(log, lines=3):
    try:
        text = smoke.said(log)
    except OSError:
        return "no log"
    return " / ".join(line.strip()[-150:] for line in text.splitlines()[-lines:])


def run_quietly(command, seconds=PATIENCE):
    """The exit code of `command`, or None when it did not end in time: a
    box that nobody is there to click must not hold a trial for good. The
    uninstaller's working copy (`_iu*.tmp`) is stopped with it."""
    try:
        return subprocess.run(command, timeout=seconds).returncode
    except subprocess.TimeoutExpired:
        if os.name == "nt":
            powershell("Get-Process | Where-Object { $_.Path -like '*\\_iu*.tmp' } | Stop-Process -Force")
        return None


def run_setup(setup, log):
    return run_quietly([setup, *QUIET, "/SP-", "/LOG=" + log])


def run_uninstaller(app, log):
    """Run the uninstaller without its windows. It hands the work to a copy
    of itself, so the caller still waits for what it wants to see."""
    return run_quietly([os.path.join(app, UNINSTALLER), *QUIET, "/LOG=" + log])


def wait_until(holds, seconds):
    end = time.time() + seconds
    while time.time() < end:
        if holds():
            return True
        time.sleep(0.5)
    return holds()


def aside(label, ok, detail=""):
    """Something tried and told, which does not yet decide the result."""
    line = "%s: %s%s" % ("as hoped" if ok else "NOT as hoped", label, ("  [%s]" % detail) if detail else "")
    asides.append(line)
    print("note  " + line, flush=True)


def installed_right(where, source, version):
    files = tree(where.app)
    wrong = differences(files, source)
    smoke.check("what is installed is the checked folder, file for file and byte for byte",
                not wrong and UNINSTALLER in files, "; ".join(wrong[:6]) or "%d files" % len(files))
    for name, path in (("Start menu", where.start_menu), ("desktop", where.desktop)):
        found = shortcut(path)
        smoke.check("the %s has Xenon, starting the installed program in Documents" % name,
                    found is not None and same_place(found[0], os.path.join(where.app, smoke.PROGRAM))
                    and same_place(found[1], where.documents), str(found))
    entry = listed() or {}
    smoke.check("Windows lists it among this account's apps, with a way to remove it",
                entry.get("DisplayName") == LISTED_AS and entry.get("DisplayVersion") == version
                and UNINSTALLER in entry.get("UninstallString", ""),
                "%s, %s" % (entry.get("DisplayName"), entry.get("DisplayVersion")))


def while_it_runs(setup, where, source, base, data_dir):
    """Step 2. Xenon is started as a click on its Start-menu entry does."""
    os.environ["XENON_DATA_DIR"] = data_dir
    try:
        os.startfile(where.start_menu)
        up = smoke.wait_for(smoke.USUAL_PORT) and smoke.is_xenon(smoke.USUAL_PORT)
    finally:
        del os.environ["XENON_DATA_DIR"]
    heard = smoke.listeners(smoke.USUAL_PORT)
    smoke.check("started from the Start menu, Xenon comes up on its usual address, on 127.0.0.1 only",
                up and len(heard) == 1 and heard[0][0] == "127.0.0.1", str(heard))
    pid = heard[0][1] if heard else None
    try:
        smoke.check("... and it is the installed program",
                    pid is not None and same_place(program_of(pid), os.path.join(where.app, smoke.PROGRAM)),
                    program_of(pid) if pid else "nothing listens")
        log = os.path.join(base, "install while open.log")
        code = run_setup(setup, log)
        aside("the installer, run while Xenon is open, stops before it changes anything",
              code == CANNOT_PROCEED, "code %s; %s" % (code, last_of(log)))
        log = os.path.join(base, "remove while open.log")
        code = run_uninstaller(where.app, log)
        time.sleep(10)
        aside("the uninstaller, run while Xenon is open, ends by itself and removes nothing",
              code is not None and not differences(tree(where.app), source) and listed() is not None
              and os.path.isfile(where.start_menu), "code %s; %s" % (code, last_of(log)))
        smoke.check("... and Xenon went on answering through both", smoke.is_xenon(smoke.USUAL_PORT))
    finally:
        if pid is not None:
            subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)
    smoke.check("Xenon is closed and its address is free again",
                wait_until(lambda: smoke.port_free(smoke.USUAL_PORT), 30))


def removed(where, base):
    """Step 5."""
    ours = not os.path.exists(where.data)
    if ours:
        os.makedirs(where.data)
        with open(os.path.join(where.data, "kept by the test.txt"), "w", encoding="utf-8") as f:
            f.write("The installer's trial made this folder to see that removing Xenon leaves it.\n")
    before = sorted(os.listdir(where.data))
    log = os.path.join(base, "remove.log")
    run_uninstaller(where.app, log)
    installed = (where.app, where.start_menu, where.desktop)
    gone = wait_until(lambda: listed() is None and not any(os.path.exists(path) for path in installed), 120)
    left = [path for path in installed if os.path.exists(path)]
    smoke.check("removed: the program's folder, both shortcuts and the entry among the apps are gone",
                gone and not left and listed() is None, "; ".join(left) or last_of(log))
    smoke.check("... and the folder with a person's own list and versions is as it was",
                os.path.isdir(where.data) and sorted(os.listdir(where.data)) == before)
    if ours:
        os.remove(os.path.join(where.data, "kept by the test.txt"))
        os.rmdir(where.data)


def trial(setup, files, base, version, deck):
    if os.name != "nt":
        raise SystemExit("this test runs a Windows installer: run it on Windows")
    where = places()
    if os.path.exists(where.app) or listed() is not None:
        raise SystemExit("Xenon is installed for this account already (%s): the trial is not for "
                         "a computer on which a person uses Xenon" % where.app)
    if os.path.exists(base):
        raise SystemExit("the work folder exists already: choose a new one")
    if not smoke.port_free(smoke.USUAL_PORT):
        raise SystemExit("Xenon's usual address is taken: nothing was installed")
    os.makedirs(base)
    data_dir = os.path.join(base, "xenon data")
    source = tree(files)
    log = os.path.join(base, "install.log")
    code = run_setup(setup, log)
    try:
        smoke.check("the installer runs to its end without a question", code == 0,
                    "code %s; %s" % (code, last_of(log)))
        installed_right(where, source, version)
        while_it_runs(setup, where, source, base, data_dir)
        log = os.path.join(base, "install again.log")
        code = run_setup(setup, log)
        smoke.check("installed again over itself, as the next preview will be", code == 0 and
                    not differences(tree(where.app), source), "code %s; %s" % (code, last_of(log)))
        exe = os.path.join(where.app, smoke.PROGRAM)
        smoke.as_a_command(exe, base, data_dir)
        smoke.edit_and_save(exe, base, data_dir, deck)
        removed(where, base)
        return smoke.finish("the installer's trial")
    finally:
        # Told whatever happened, so that a trial that stopped half way
        # still says how far it came.
        if os.environ.get("GITHUB_ACTIONS") == "true":
            told = ["%d of %d checks passed" % (sum(smoke.results), len(smoke.results))]
            told += ["FAILED: " + line[:300] for line in smoke.failed] + asides
            print(preview_test_report.annotation("the installer's trial", "\n".join(told), level="notice"),
                  flush=True)


def main(argv=None, root=protected_files.ROOT):
    parser = argparse.ArgumentParser(description="Compile the Windows preview's installer, or try it.")
    parser.add_argument("what", choices=("compile", "try"))
    parser.add_argument("--files", required=True)
    parser.add_argument("--out-dir", required=True)
    parser.add_argument("work_dir", nargs="?")
    parser.add_argument("--deck", default=os.path.join(str(root), smoke.DEFAULT_DECK))
    args = parser.parse_args(argv)
    root = str(root)
    if args.what == "compile":
        return smoke.loudly("compiling the installer", lambda: compile_installer(args.files, args.out_dir, root))
    if not args.work_dir:
        parser.error("try needs a WORK_DIR")
    names = preview_zip.read_names(read_text(os.path.join(args.out_dir, "names.txt")))
    setup = os.path.abspath(os.path.join(args.out_dir, names["setup"]))
    return smoke.loudly("the installer's trial", lambda: trial(
        setup, os.path.abspath(args.files), os.path.abspath(args.work_dir), names["version"], args.deck))


if __name__ == "__main__":
    sys.exit(main())
