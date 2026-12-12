# release-002 — The Windows preview as an installer

Date: 2026-12-12. Requirements touched: SPEC-18 REL-REQ-1, REL-REQ-7,
REL-REQ-8, and SPEC-18's scope note on app-tier installers (D20). No
requirement's text changes. Builds on release-001.

## 1. Why the decision matters

release-001 put a zip on the project's page: download, extract, open the
folder, double-click. The owner asked for the form people expect of an
app instead: one file that is opened and installs Xenon on the computer,
so that it can be started like any other program afterwards. The people
it is for are not programmers; each step that is left out is one fewer
place to stop.

An installer also does things a zip does not. It writes into the person's
profile, adds shortcuts, and registers a way to remove what it put there.
Those are effects on somebody else's computer, so what exactly it does,
and that it undoes it, has to be decided and tried, not assumed.

SPEC-18's scope note leaves app-tier installers, stores and updaters to
D20, which is parked. This record does not settle D20. It decides one
thing inside the preview channel of REL-REQ-8: the form of the preview's
download.

## 2. Options

- **A. Keep the zip alone.** Nothing new to build or to trust.
- **B. An Inno Setup installer, for the person who runs it.** Compiled on
  GitHub's Windows runner, whose image carries Inno Setup 6 (6.7.1 when
  this was written, by the image's published list). Installs under
  `%LOCALAPPDATA%\Programs\Xenon` and asks for no administrator's rights.
- **C. An MSI made with the WiX Toolset** (3.14 is on the same image).
  Windows' own installer format, which administrators can deploy.
- **D. An NSIS installer.** NSIS is on the `windows-2022` image and not on
  `windows-2025`, on which the preview is built.
- **E. An MSIX package.** Windows' newer format. It installs only when it
  is signed with a certificate the computer trusts.
- **F. An installer written in this repository.** No outside tool.

## 3. Pros and cons

| Option | For | Against |
| --- | --- | --- |
| A | no new part | the steps the owner asked to remove stay |
| B | one file, two clicks; no administrator needed; removal through Windows' own list; the tool is on the runner already; its licence allows this use | a build tool that the repository does not pin: it changes when GitHub changes the image; its setup and uninstall programs go to people's computers with ours |
| C | the format administrators prefer | a per-user MSI is the harder case of that format; more to write and to get wrong for no gain to one person installing for themselves |
| D | small installers | not on the runner image in use: it would have to be downloaded during the build |
| E | clean install and removal by design | cannot be installed unsigned, and the project has no certificate |
| F | nothing from outside | an installer is its own body of work (removal, upgrades, shortcuts, the apps list), all of it to be made and tested here |

## 4. Evaluation criteria

1. What a person has to do, counted in steps, and whether any step needs
   an administrator.
2. Whether Windows can remove it again, completely, by its usual means.
3. Whether it can be built by the workflow alone (REL-REQ-1) from what
   the runner already has.
4. Whether it can be tried as packaged before it is published (REL-REQ-7).
5. How much new code the repository takes on.

## 5. Recommendation

**B, with the zip kept beside it.** In particular:

- The installer is compiled by `.github/workflows/preview.yml`
  (`tools/preview_installer.py`, from
  `tools/preview-package/xenon-setup.iss`), from the very files the zip is
  made of, with the guide of an installed Xenon in place of the zip's.
- It installs for the person who runs it: the program under
  `%LOCALAPPDATA%\Programs\Xenon`, "Xenon" in their Start menu and on
  their desktop, "Xenon (preview)" among their installed apps. It asks no
  question beyond "Install", and says on that page where it installs.
- It leaves `%LOCALAPPDATA%\Xenon` alone, where the program keeps a
  person's list of presentations and their earlier versions, and so does
  removing it.
- Every preview has one application id, so a newer one replaces an older
  one.
- Inno Setup's licence goes into the installed `licenses` folder.
- The same run tries it before anything is published: installed without
  its windows for the runner's account, the installed files held against
  the source files byte for byte, Xenon started from its Start-menu
  entry, installed again over itself, put through the zip's trial, and
  removed, with a check that nothing it installed is left and that the
  person's own folder is as it was.
- The page's download link names the installer. The zip stays in the
  release for anyone who prefers not to install.

## 6. Why it is recommended

B is the only option that meets all five criteria with what is there. It
removes the steps the owner named, needs no administrator, is removed
through Windows' own list, and is built from a tool the runner already
carries, so the build downloads nothing new. E fails on the missing
certificate, D on the runner image, F on the amount of new code; C would
work and costs more for the same result to this audience. Keeping the zip
costs nothing: it is already built and tried.

## 7. Main risks and disadvantages

- **No publisher's signature, as before.** Windows may show "Windows
  protected your PC" for the installer, and an antivirus may object to it
  or to the program (arch-007 section 7 records one such report for a
  test build). An installer is, if anything, more likely to be looked at
  closely than a zip. The texts say so and tell nobody to switch a
  protection off.
- **The compiler is not pinned.** It is whatever Inno Setup 6 the runner
  image holds. The run prints the version it used on its own page; an
  image that drops Inno Setup fails the build with a message that says
  where it looked.
- **Inno Setup's programs run on people's computers.** The setup and
  uninstall programs are Inno Setup's, unchanged. Their source is public,
  and they are not reviewed here.
- **Tried on one kind of computer.** The trial runs on GitHub's Windows
  Server runner, under an administrator's account. That the installer
  asks for no administrator's rights follows from its script
  (`PrivilegesRequired=lowest`) and from where it was seen to install;
  it has not been run under a standard account, on Windows 10, or by a
  person clicking through its pages.
- **What happens while Xenon is open.** The script stops the installer
  and the uninstaller with a plain message when Xenon is running. The
  trial reports whether that worked and does not yet fail the build on
  it: Inno Setup's exact behaviour there had not been seen when this was
  written.
- **A desktop icon without asking.** Chosen for people who would not find
  the Start menu entry. Removing Xenon removes it.
- **D20 stays open.** A later decision on app distribution may replace
  this installer, its id and its place on disk.

## 8. Status

Accepted on 2026-12-11 by the project's owner, who asked for the download
to be an installer. Implemented in the commit that adds this record. At
that commit the installer had been compiled and run nowhere: the
development machine has no Inno Setup. What the first runs on GitHub
showed is in the header of `.github/workflows/preview.yml`.

2026-12-12: the fourth run for the tag `preview-2026-12-12` (48927640784)
passed and published the first installer. Its trial passed 26 of 26
checks; with Xenon open, the installer stopped before changing anything
and the uninstaller removed nothing, each with the script's message.
Still not done: a run under a standard account, on Windows 10, or by a
person clicking through the pages.

2026-12-12, later: on a person's computer the antivirus that comes with
Windows reported the program that this installer had installed, removed
it, and the installer then said that it could not start it. The trial
above could not have seen that: the runner's antivirus is switched off.
release-003 records what was measured and what was changed (the
toolchain, and a trial with the antivirus switched on before anything is
published). The installer itself is unchanged.
