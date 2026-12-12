# release-003 — The Windows preview's toolchain, and a trial where Windows' antivirus is watching

Date: 2026-12-12. Requirements touched: SPEC-18 REL-REQ-1, REL-REQ-7,
REL-REQ-8; SPEC-02's Windows triple. No requirement's text changes.
Builds on release-001 and release-002.

## 1. Why the decision matters

The first preview was published on 2026-12-12 at 03:57 UTC (release-002).
Within the hour a person installed it on a Windows 11 computer. The
antivirus that comes with Windows (Microsoft Defender) reported the
installed program as `Trojan:Win32/Bearfoos.A!ml` some seconds after the
installer had started it, removed it, and removed both shortcuts. The
installer then said that it could not start the program. A name ending in
`!ml` is a verdict of a statistical model, not a match with known
malware; for the person in front of the screen that makes no difference.
The preview is for people who are not programmers. To them a virus
warning is the end of the trial, and the project must not ask anybody to
switch a protection off.

The run that built that installer had installed it, started it and put
it through 26 checks before publishing it (REL-REQ-7). None of them
could have seen this: on GitHub's Windows runner the antivirus is
installed and switched off, with the runner's drives excluded. The trial
was blind to the most likely obstacle on a person's computer.

### What was measured

A hosted Windows runner's antivirus can be switched on from a job: its
real-time protection, its cloud service and fresh signatures. That it
then reports at all is shown by the industry's standard harmless test
file (EICAR), which it reported within seconds in every job below. Each
job then did what a person does: took an installer as a file marked as
downloaded, ran it, started Xenon from its Start-menu entry, and watched
the antivirus' own log. The jobs ran on a scratch branch
(`ci/antivirus-rig`) that is not kept; the numbers are GitHub's run
numbers. All times are of 2026-12-12, UTC.

| Run, started about | What was installed | Watched | Stopped by the antivirus |
| --- | --- | --- | --- |
| 48933183230, 04:55 | a fresh build for `x86_64-pc-windows-gnu` | until reported | **yes**, 7 s after its first start, under the name above; removed, with its shortcuts |
| | a fresh build for `x86_64-pc-windows-msvc` | 28 s | no |
| | the published installer | 33 s | no |
| 48933663442, 04:58 | a fresh build for `x86_64-pc-windows-gnu` | 180 s | no |
| | a fresh build for `x86_64-pc-windows-msvc` | 180 s | no |
| | the published installer | 180 s | no |
| 48934565458, 05:08 | five fresh builds for `x86_64-pc-windows-gnu` | 180 s each | **four of five**: one by name, seconds after its first start, and removed; three in the second way described below |
| | five fresh builds for `x86_64-pc-windows-msvc` | 180 s each | none of five |
| | the published installer, on six runners | 180 s each | **three of six**, in the second way |

The antivirus stopped the program in two ways. In the first it wrote a
report with the name above into its log some seconds after the first
start, ended Xenon, and removed the program and its shortcuts; that is
what the person saw. In the second it wrote nothing that the trial
found, Xenon went on running, and at the end of the watch the antivirus
refused to let the installed program be read ("the file contains a
virus or potentially unwanted software"), which is the state in which
Windows refuses to start it again. The trial counts both.

(The short watches of the first run were a mistake in the script, since
corrected: it took the antivirus' later record about its own test file
for a report about Xenon. A watch that short could not have seen the
second way.) "A fresh build" is the same source built in that job, so
that its bytes are ones Microsoft's service has not met. In the third
run the five builds for each triple were given build dates one second
apart; the ten installers all differ in their SHA-256, and so do the
five `windows-msvc` programs (a program that the antivirus had stopped
could not be read to take its SHA-256).

What this shows, and what it does not:

- The report is not a property of one computer. Runners reproduced it,
  with the same name and the same course of events.
- It is not a steady property of a file either. In the third run the
  same published installer, on the same image, with the same signatures
  (1.465.53.0), in the same minutes, was stopped on three runners and
  left alone on three. What decides it was not found.
- Of fresh builds, seven for `windows-gnu` were tried and five were
  stopped; seven for `windows-msvc` were tried, six of them watched for
  the three minutes, and none was stopped. The published installer, a
  `windows-gnu` build, was stopped on three of the seven runners that
  watched it for three minutes. These are small numbers about a
  statistical verdict that Microsoft can change on any day.

## 2. Options

- **A. Change nothing and tell people what to click.** The program is
  not malware, and Windows lets a person allow a reported file.
- **B. Keep `x86_64-pc-windows-gnu` and add the trial as a gate.** No
  preview is published that the antivirus reports in the run that builds
  it.
- **C. Build for `x86_64-pc-windows-msvc`, with Microsoft's C runtime
  inside the program, and add the same gate.**
- **D. A publisher's signature.** A certificate that names the
  publisher, bought from a certificate authority or obtained through a
  programme that signs open-source projects' builds.
- **E. Report the file to Microsoft as wrongly detected** and wait for
  its analysts.
- **F. Take the download away** until one of the others is in place.

## 3. Pros and cons

| Option | For | Against |
| --- | --- | --- |
| A | no work | asks people to overrule their antivirus on the project's word; the people it is for cannot judge that word, and should not have to |
| B | the gate turns an unknown into a measured fact for each preview; nothing else changes | fresh `windows-gnu` builds were stopped in five of seven tries, so the gate would stop most previews, and one it lets through may still be stopped on the next computer, as the published one was |
| C | none of seven fresh `windows-msvc` builds was stopped in the runs above; it is SPEC-02's Windows triple; the gate as in B | the development machine cannot build it, so the recipe and the workspace's tests for it run on GitHub alone; Microsoft's C runtime inside the program is updated only with the program |
| D | the remedy Windows itself is built around: trust attaches to the publisher, not to each file | costs money every year or takes days of checks by others; a new certificate has no standing at first; the owner's decision and identity, not the repository's |
| E | Microsoft's own route for a wrong verdict | needs the owner's Microsoft account; concerns one file, and the next build is a new file; no time is promised |
| F | nobody is misled meanwhile | the people waiting for the preview get nothing |

## 4. Evaluation criteria

1. Whether a person gets a working Xenon without touching their
   antivirus.
2. Whether that is measured on the very files that are published, before
   they are published (REL-REQ-7), not hoped for.
3. Who has to act, and how long it takes.
4. Whether what stays uncertain is said plainly, in the place where a
   person or a maintainer will read it.
5. What the repository gives up.

## 5. Recommendation

**C now. D and E put to the owner, who alone can do them.** In
particular:

- `tools/preview_build.py` builds for `x86_64-pc-windows-msvc` and
  refuses another host. The C runtime is linked into the program
  (`-Ctarget-feature=+crt-static`), so that it starts on a Windows where
  no runtime package was installed; `tools/preview_check.py` fails the
  build if the program still asks for one. Both jobs of
  `.github/workflows/preview.yml` install that toolchain, so the
  workspace's tests run on the triple that is shipped.
- The `package` job ends with the trial (`tools/preview_antivirus.ps1`).
  It runs on a hosted runner only and refuses elsewhere, because it
  changes the antivirus' settings. It switches protection on and nothing
  off. It fails when the antivirus does not report the standard test
  file (a trial that could not have seen anything), when the antivirus
  reports Xenon within three minutes of its first start, when the
  installed program is gone or cannot be read, and when Xenon does not
  answer at the end. `publish` needs `package`, so a preview that fails
  is not published.
- Its account is a notice on the run's page: the antivirus' versions,
  the installer's and the program's SHA-256, and every report with its
  time.
- The page's download link moves to a preview built this way. The first
  preview stays what it is; what happens to it is the owner's decision.

## 6. Why it is recommended

C is the option that meets criteria 1 to 3 tonight with what the
repository controls: it changes how the program is built, to the way
that was not reported, and it measures each preview before publication.
B has the same gate and the builds that were seen to fail it. A fails
criterion 1 by its own terms. D is the lasting answer and stays open: it
needs the owner's money or identity and some days, and it can be added
on top of C without undoing anything. E is worth doing and cannot be
relied on for timing. F is what the page's notice did for the hours this
took.

The gate matters more than the triple. The triple is a choice between
two samples of a verdict nobody outside Microsoft can inspect; the gate
is what keeps the next surprise from reaching a person first.

## 7. Main risks and disadvantages

- **One runner, three minutes, that day's signatures.** A pass says
  that Microsoft's antivirus, as it was on that runner in that run, left
  that program alone. The same file was seen to pass on one runner and
  to be stopped on the next, so one pass is weak evidence about the file
  that is published; trying it on several runners would be stronger and
  is not built into the workflow. A pass does not speak for another
  day, another antivirus product, or for the "Windows protected your PC"
  notice that an unsigned download may still get. The texts in the
  preview go on saying so.
- **The second way of stopping is seen only at the end of the watch.**
  When it happened within the three minutes is not known, nor whether a
  longer watch would find more.
- **A `windows-msvc` build was not seen to repeat byte for byte.** The
  five of the third run have one size and five SHA-256 values, with
  build dates one second apart; whether the linker would give the same
  bytes for the same date was not examined. A preview is identified by
  the SHA-256 that its run publishes.
- **The verdict can change for a file that passed**, in either
  direction, without any change here.
- **The trial stands on GitHub's image.** If an image comes without the
  antivirus, or does not let a job switch it on, the self-check fails
  and with it the build: no preview until somebody looks. That is the
  intended direction of failure, and it is a way for releases to stop
  for a reason outside the repository.
- **The trial sends to Microsoft what a home computer sends.** It sets
  cloud protection and automatic sample submission as Windows has them
  by default, so the program under trial may be uploaded to Microsoft's
  service. It is this repository's own public program, on a machine that
  holds nobody's data.
- **The development machine cannot rehearse the build.** It has none of
  Microsoft's build tools (rust-toolchain.toml). A mistake in the recipe
  shows only on GitHub; the other preview tools still run locally on any
  program they are handed.
- **Tests on a triple nobody develops on.** The workspace's tests for
  `windows-msvc` run only in this workflow. A test that passes on the
  development machine and fails there blocks publication until it is
  understood.
- **A C runtime that is not updated by Windows.** Linked in, it gets
  Microsoft's corrections only when a new preview is built. Microsoft
  names that as the drawback of this way of linking.
- **Why `windows-gnu` is reported was not found.** Nothing in the
  program was identified as the cause, so nothing was "fixed" in it; a
  later change to the program or to Microsoft's model may bring the
  report back for either triple. Adding to the program what Windows
  programs usually carry (version information, a manifest, an icon) was
  not tried.

## 8. Status

Taken on 2026-12-12 under the owner's instruction of 2026-12-11 to put a
working download on the page, and reported to the owner the same night
in plain words, with options D and E. Implemented in the commit that
adds this record. At that commit the recipe had run only in the scratch
runs above, which stop before the zip's and the installer's own trials
and do not run the workspace's tests. What the first runs of the
workflow itself showed is in the header of
`.github/workflows/preview.yml`.

2026-12-12, after the commit: the first runs of the workflow in this
form passed in every job (48935781553 for the tag `preview-2026-12-12.2`,
which published the second preview at 05:28 UTC, and 48935777471 for
`main`). The workspace's tests passed for `windows-msvc`, and the
antivirus, switched on, left both runs' programs alone for the three
minutes, as it did in the next run for `main` (48938100030). That makes
ten fresh `windows-msvc` builds, none stopped.
The published installer was then fetched and tried on ten more fresh
runners (scratch run 48936456890), eight watching for three minutes and
two for ten. Nine left it alone, one of the long watches among them.
The tenth, the other long watch, never ended: GitHub stopped the job at
its limit of thirty minutes, and what it had seen was not kept. One
thing that holds such a step for ever is a box: Windows shows one, and
waits for an answer, when it will not start a program, and the trial
clicked the Start-menu entry as a person does. The trial's click then
got a limit of its own (it is ended after 30 seconds and counted as a
failure), and a further scratch run (48939571725) tried the same
installer on eighteen more runners with that script: all eighteen left
it alone. In all, the published installer was left alone on 28 runners,
and one runner's trial did not end, for a reason that was not found.
Not done: a trial on a person's own computer, and a trial of what
Windows shows when a person opens the downloaded file from a browser
(the trial starts the installer directly).
