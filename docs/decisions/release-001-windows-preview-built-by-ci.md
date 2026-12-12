# release-001 — A Windows preview that GitHub builds, as a download on the project's page

Date: 2026-12-12. Requirements touched: SPEC-18 REL-REQ-1, REL-REQ-2,
REL-REQ-3, REL-REQ-4, REL-REQ-7, REL-REQ-8, REL-REQ-9; SPEC-02's target
matrix; VV-INV-2. No requirement's text changes.

## 1. Why the decision matters

The project's page showed what Xenon is and held its source, and nothing
on it could be started. Somebody who is not a programmer and was sent the
address could read about the app and not try it. The owner asked that
sending the address be enough.

A preview had been made before, by hand on the development machine, and
passed on privately as a zip. It was kept off the page on purpose:
SPEC-18 REL-REQ-1 says that what the project releases is produced by its
pipeline, "no hand-built releases". So the question is not whether to
attach that zip, but how the page comes to offer a program at all, what
that program is called, and what is promised about it.

Two things make the choice more than a convenience. A program offered on
the page is run by people who cannot judge it, so what is offered has to
have been tried as it is packaged. And SPEC-18 describes a release with
signing, provenance and a double build, none of which exists yet; a
download that looks like a release without being one would say more than
is true.

## 2. Options

**Where the download comes from**

- **A1. None.** The page stays something to read; a preview goes from
  hand to hand.
- **A2. The hand-built zip, attached to the page.**
- **A3. Built by a workflow, kept as a workflow artifact.** GitHub keeps
  such a file with the run; fetching it needs a GitHub account.
- **A4. Built by a workflow and published as a pre-release**, when a tag
  asks for it.
- **A5. The release pipeline of SPEC-18 first** (signing, provenance,
  double build, the gate list), and a download only then.

**Which Windows toolchain builds it**

- **B1. x86_64-pc-windows-gnu**, the pinned toolchain as the development
  machine has it (`rust-toolchain.toml`).
- **B2. x86_64-pc-windows-msvc**, the Windows triple of SPEC-02's row for
  the engine's native artifacts.

**What a preview is called, and when one is made**

- **C1. One preview, replaced in place** under a tag that moves.
- **C2. One tag a preview, never moved**: `preview-YYYY-MM-DD`, pushed by
  hand when a preview is wanted.
- **C3. Every push to `main` publishes one.**

**What the front page links to**

- **D1. The list of releases.**
- **D2. The zip of one named preview**, the link changed by a commit when
  a newer preview is out.
- **D3. GitHub's "latest release" address**, which needs no change.

## 3. Pros and cons

| Option | For | Against |
|---|---|---|
| A1 | Nothing to build or keep working | The address alone does not let anybody try the app, which is what was asked for |
| A2 | The zip exists and was tested | REL-REQ-1 forbids it; nobody else can tell what it was built from |
| A3 | Built by the pipeline; nothing published | A visitor without an account cannot fetch it; it is deleted after some days |
| A4 | Built by the pipeline from a named commit; anybody can fetch it; GitHub marks it as not a release | A program on the page that carries no signature; a tag pushed by mistake publishes |
| A5 | What SPEC-18 describes | Much work that nothing here has started; no download for a long time |
| B1 | The triple the suite and the app are run on, on Windows; the hand-built preview used it | Not the triple SPEC-02 names; a hosted runner has another MinGW on its PATH, which has to be kept out |
| B2 | SPEC-02's triple; the usual way to build for Windows | No build for it has been made or tested by this project; the development machine cannot make one (`rust-toolchain.toml`), so a fault would be chased through hosted runs only |
| C1 | One address that never changes | The file behind an address changes; no way back to an earlier preview; REL-REQ-9 wants tags that do not move |
| C2 | A file never changes under its address; each preview names its day and its commit | The page's link has to be changed for each new preview |
| C3 | Always current | Publishes what nobody chose to publish; many previews nobody tried |
| D1 | Never out of date | Each release lists two "Source code" archives beside the program, and a visitor has to pick the right file |
| D2 | One click from the page to the right file; the link says which preview it is | One commit a preview; an old link still works but is no longer the newest |
| D3 | Never out of date, one click | GitHub's "latest" leaves pre-releases out, so the preview would have to be marked as a release |

## 4. Evaluation criteria

1. Somebody who is not a programmer gets from the page to a running Xenon
   in a few steps, without choosing among files.
2. SPEC-18 is kept where it speaks: built by the pipeline (REL-REQ-1),
   and marked as what it is (REL-REQ-8).
3. What is published was tried as it is packaged (REL-REQ-7), on the
   platform it is for.
4. Nothing of the building computer is in it.
5. The fewest rights: only what publishes may write to the repository.
6. A published file does not change under its address.
7. What is not done is said where the download is.
8. The change stays small: no new third-party tool, no new secret.

## 5. Recommendation

**A4, B1, C2 and D2.** In detail:

- `.github/workflows/preview.yml` builds the app for Windows, zips it
  with a guide and the licences, checks the zip and tries what is inside.
  A second job runs the workspace's tests on Windows with the same
  toolchain. It runs when its recipe changes on `main` and on the "Run
  workflow" button; then nothing is published.
- A tag `preview-YYYY-MM-DD` (or `.N` for a further one that day) makes
  the same run and, when both jobs are green, a GitHub pre-release under
  that tag holding the zip, its SHA-256 and the project's SBOM. Another
  `preview-` tag fails the run. The job only creates a release; it
  changes and deletes none.
- The zip holds one thing to click (`Xenon.exe`, arch-007), a guide in
  plain words and the licence texts of everything inside the program. The
  guide and the release's own text both say: a preview, built by the
  project's workflow from the named commit, no publisher's signature, not
  an official release.
- The five steps are tools with tests beside them (`tools/preview_*.py`),
  so the same commands run on the development machine.
- The front page links to the zip of the newest preview by name. That
  link is added by a commit after the first preview is out, and changed
  by a commit for each later one.

## 6. Why it is recommended

- **Criterion 1** decides A4 over A1 and A3, and D2 over D1: one link on
  the page leads to the file itself.
- **Criterion 2** rules out A2. A4 uses the channel REL-REQ-8 has for
  builds that are not releases, and GitHub's pre-release mark is the
  "clearly marked" it asks for. A5 is what a release needs; it is not
  needed to say truthfully "this is a preview".
- **Criterion 3**: the zip is unpacked into an empty folder on the runner
  and the program in it is started as a command and with no option, which
  is what a double-click does, and opens, changes and saves a
  presentation. The suite runs on Windows in the same workflow. This is
  why B1 is chosen for now: it is the configuration that had been
  exercised before this workflow existed. B2 would publish the first
  program of its kind this project ever started.
- **Criterion 4**: the build rewrites the runner's paths, and a check
  fails the run if one is left in any file of the zip. An ordinary release
  build on the development machine had held its account name several
  hundred times.
- **Criterion 5**: the workflow's token reads only. The publishing job
  alone may write; it runs no code of the project's, compares the zip
  with its SHA-256 and hands the files to `gh`, which the runner has.
- **Criterion 6** decides C2 over C1 and C3.
- **Criterion 8**: the two added actions are GitHub's own
  (`actions/upload-artifact`, `actions/download-artifact`); no secret is
  added beyond the token every run has.

Measured on the development machine (Windows 11) before the first hosted
run, with the same tools: the notices cover 52 crates, each stating a
licence; the SBOM lists 88 packages; the program names 7 DLLs, each a
part of Windows; no path of that machine was found in the 11 files of the
zip; the trial passed 27 of 27 checks.

## 7. Main risks and disadvantages

- **The program carries no publisher's signature.** Windows may show its
  warning for a downloaded program, and an antivirus may object: one
  hand-made build of the same source was reported once, a report that did
  not repeat and whose cause was not found (arch-007, section 7). A
  program built on a runner is a different file, and how it is judged on
  somebody else's computer is not known in advance. The guide says what to
  do, and says not to switch an antivirus off.
- **No provenance and no signature on the files** (REL-REQ-3 in part,
  REL-REQ-4), an unsigned tag (REL-REQ-9), no second build to compare
  (REL-REQ-2). The SHA-256 beside the zip shows that a copy is the file
  GitHub published; it does not show who built it. Two builds of one
  commit on the development machine, in different folders, were different
  files of the same size, so a comparison would not pass as things are.
- **The triple is not SPEC-02's.** A preview for windows-msvc is a later
  step, with a Windows job that builds and tests it regularly first.
- **What a hosted runner has changes.** The image is named
  (`windows-2025`), but GitHub updates it, and the actions are named by
  their major version, as in the `ci` workflow. The build prints which
  folders it left out of PATH and which toolchain it used; a preview made
  months apart is not promised to be the same file.
- **The Windows test job is new.** The suite had run on Windows on the
  development machine only. A test that fails on a hosted runner for a
  reason of the runner would stop a preview until it is understood.
- **A tag publishes.** Whoever may push a tag to the repository can
  publish a preview of any commit. The workflow does not replace a
  published preview: a newer one follows it under a newer tag, or it is
  removed by hand. That a second run for a published tag fails, as
  GitHub's one release a tag implies, has not been tried.
- **The page's link is kept by hand.** After a newer preview the front
  page offers the older one until a commit changes the link. The old file
  stays where it was.
- **The release lists two "Source code" archives** that GitHub adds to
  every release. The release's text names the right file first.
- **The SBOM's document namespace** is an address under `xenon.dev` that
  `tools/sbom-gen` writes. Nothing is served there, and whether the
  project holds that name was not looked into. The SBOM lists the whole
  workspace's dependencies and assets, not only what is inside the
  program; the notices file in the zip is the list for the program.
- **Only Windows on x86_64.** Nothing here builds for another system.

## 8. Status

Accepted on 2026-12-11 by the project's owner, who asked for a download
on the page. Implemented with this record. When it was written the
workflow had not run on GitHub; its header's STATUS block is where the
first runs are to be recorded.

2026-12-12: the choice of B1 is replaced by B2 in release-003. The
antivirus that comes with Windows took the first preview's program, built
for windows-gnu, for a threat on a person's computer and then on hosted
runners, and did not report builds of the same source for windows-msvc.
A4, C2 and D2 stand.
