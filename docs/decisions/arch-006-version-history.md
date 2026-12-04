# arch-006 — Which earlier versions of a file are kept, and how one is looked at, gone back to, or opened as a copy

Date: 2026-12-04. Requested by the repo owner ("Version history"
beside the title: a dated list with a picture of each version, and
"Restore" or "Open as a copy").

## 1. Why the decision matters

Xenon writes over the opened file two seconds after every change, and
Undo lasts only while the app is open. The file therefore holds the
newest state and nothing else. A mistake that is saved, and noticed
after the app was closed, could not be taken back.

One copy of the file was already kept before a session first wrote
over it, up to thirty copies in one folder for all files together.
Nothing in the app listed or restored them, a whole day's sitting gave
one copy, and they were told apart by file name alone.

Six things had to be decided.

- **Where a version lives and what it is.**
- **When one is kept.** Too rarely and the way back is a day long; too
  often and thirty versions cover one minute.
- **Which are let go** when there are too many.
- **Which file a version belongs to.**
- **How a version is shown.** VV-INV-1 says every slide picture is the
  engine's.
- **What going back does** to the file, to what is open, and to Undo,
  so that the step back loses nothing.

This record covers the version store, the rules for keeping and
letting go, the routes, and the History sheet. It does not cover a
backup off this computer, names or notes on versions, or showing what
differs between two versions.

## 2. Options

Where a version lives:

- **S1. A whole copy of the file in Xenon's data folder** (`backups`),
  where the copies already were.
- **S2. A whole copy beside the presentation**, in a folder next to it.
- **S3. Inside the .pptx**, as an extra part holding older states.
- **S4. A log of the edits**, replayed to reach an older state.

When one is kept:

- **K1. Once a session**, before the first write over the file (what
  there was).
- **K2. At every save.**
- **K3. Before the first write over a file in a session; before
  another program's work in that file is replaced; and at a save once
  ten minutes have passed since the last one was kept.**
- **K4. Only when asked** ("Keep a version").

Which are let go:

- **T1. The oldest first.**
- **T2. Evenly**: the one whose two neighbours are closest in time.
- **T3. By age**: the one whose two neighbours are closest in time
  *for how old it is*, never the oldest or the newest; with ceilings
  on bytes as well as on count.

Which file a version belongs to:

- **F1. The file's name.**
- **F2. The file's path** (a key made from the resolved path, in the
  version's name). The older name-only copies stay listed for a file of
  that name. Versions follow a rename made in Xenon.

How a version is shown:

- **V1. A picture saved with each version** when it is kept.
- **V2. An engine opened over the version's bytes** when it is looked
  at, and that engine's PNG sent as it is.

What going back does:

- **R1. Open the version in place of the deck, unsaved**; the file
  changes at the next save.
- **R2. Put the version's bytes in the file's place and open that**,
  after the file has been made to hold what is open and has itself
  been kept as a version.
- **R3. One step on the Undo stack.**

## 3. Pros and cons

| | For | Against |
| --- | --- | --- |
| S1 | Nothing appears among the person's files; a version is an ordinary .pptx that any program opens; the existing copies are already there | On the same disk as the presentation; a file moved outside Xenon is no longer joined to its versions |
| S2 | Moves with the folder | Puts files in the person's folders, including ones that sync or are shared; the folder may not be writable |
| S3 | Moves with the file | The file grows by its own size for each version; another program may drop the part on its next save; a damaged file takes its history with it |
| S4 | Small | Every later build must replay every edit to the same result; cannot hold what another program wrote; one failing step loses all that follows |
| K1 | One copy a sitting | A long sitting has one way back, to its start |
| K2 | Every saved state is reachable | A copy every two seconds; thirty versions are one minute of work |
| K3 | The start of each sitting, then a gap of ten minutes at most; another program's work is not replaced without a copy | States between two versions cannot be reached; one more copy of the file every ten minutes of editing |
| K4 | Only versions someone meant | Relies on remembering, which is what a safety net is for |
| T1 | Easy to predict | Thirty versions ten minutes apart are five hours: one sitting pushes out everything older |
| T2 | Covers the whole span | Treats the last hour and last year alike, so a sitting keeps few of its own while old ones stay close together |
| T3 | Close together near now, far apart further back; both ends stay | Harder to predict which one goes; checked on made-up times, not on months of use |
| F1 | Survives a move of the file | Two files called `talk.pptx` share one list, and one could be restored over the other |
| F2 | Each file has its own list | A move or rename made outside Xenon starts a new list |
| V1 | The list appears at once | Pictures to keep in step with files; only the slides that were saved; drawn by an older build than the one showing them |
| V2 | What is shown is what this engine draws of those bytes; any slide; nothing extra kept | Each version costs an open when first looked at (measured below) |
| R1 | The file is not touched by the step itself | The file changes anyway at the automatic save two seconds after the next edit, and what was there is kept only if a copy happens to be due then |
| R2 | File and screen agree at once; what was there is in the list | Undo's steps end there; one version is used up by the step |
| R3 | Undo would cross it | Undo steps are edits to one package; another file's bytes are not one, and a stack of whole packages was not built |

## 4. Evaluation criteria

1. Going back loses nothing: what was open, saved or not, can be
   reached again.
2. A file is not written over for the first time in a session, and
   another program's work is not replaced, unless the copy was made.
3. Both a long sitting and a history of months stay useful.
4. Disk use has a ceiling.
5. Two files of the same name do not share a history.
6. VV-INV-1 holds: every slide picture in the sheet is the engine's.
   VV-INV-2 holds: nothing leaves the machine.
7. The copies people already have stay reachable.
8. No new file format.
9. Saving does not become slower in a way a person would notice.

## 5. Recommendation

**S1, K3, T3, F2, V2 and R2**, with these rules:

- A version's name is a number (the second the file was last changed
  before the copy was made), the key of the file's path, and the file's
  own name. The page names a version by the number; the server looks
  it up among the versions of the file that is open, so no route takes
  a path.
- The copy before a session's first write, and the copy of another
  program's work, must succeed or the file is not written. The
  ten-minute copy is best effort: failing it does not stop the save.
- A file whose exact bytes are already kept is not kept again.
- Kept at most: 30 versions or 1 GiB of one file (size alone never
  leaves fewer than 3), and 200 versions or 4 GiB in all, the oldest
  versions of other files going first.
- **History** is a button beside the presentation's name. Its sheet
  lists "Now" and then the versions, newest first, each with the
  engine's picture of its first slide, the date, and how long ago; the
  one picked is shown large and can be paged through.
- **Restore this version** is asked first, with Xenon's own question.
  Then, with nothing able to happen in between: the version is read and
  opened (one the engine will not open changes nothing); what is open
  is written to the file if the file does not hold it; a file that
  another program has changed is refused; the file is kept as a
  version; the version's bytes go in whole or not at all; and it is
  opened on the slide that was being looked at.
- **Open as a copy** writes the version to a new file beside the
  presentation, named after it and the version's date, and opens it.
  It never replaces a file. Edits not yet saved are saved to the
  original first. The copy's own history starts with its first save.
- The page no longer says an opened file is never changed.

## 6. Why it is recommended

S2 puts files where the person did not ask for them. S3 and S4 fail
criterion 8, and S3 loses the history with the file. K1 fails
criterion 3 for a long sitting, K2 for anything older than a minute,
and K4 is not a safety net. T1 and T2 each fail one half of criterion
3. F1 fails criterion 5. R1 leaves criterion 1 to chance: the
automatic save that follows keeps what was there only when a copy
happens to be due. R3 needs an Undo that holds whole files. V2 is
VV-INV-1 applied to a different file's bytes.

Measured on 2026-12-03 and 2026-12-04, on this build, with a 7.5 MB,
13-slide presentation:

- The first picture of a version took 57 ms (open and draw), its slide
  count and size 24 ms, a slide at full size 74 ms, and the same slide
  again 1.6 ms.
- A save that kept a version took 27 ms; four that did not took 22 to
  35 ms.
- After a restore the file's SHA-256 equalled the version's, the deck
  had the version's 13 slides (it had 14), Undo was empty, and the
  state before the restore was in the list. Restoring that put the 14
  slides back and added no duplicate.
- "Open as a copy" made and opened a new file beside the original,
  which was left as it was.
- With one version removed from the folder after the list was read,
  picking it and restoring it each said it was no longer kept and read
  the list again. With the file changed by another program, restoring
  was refused and nothing was changed.
- Thirty versions of that presentation come to about 226 MB.
- 20 tests were added (9 of the routes, 4 of the store, 7 of the
  page); the workspace suite stands at 3,456 passed, 0 failed.

Restore and copy write a kept file's bytes unchanged, so this work
produces no new .pptx bytes.

Not checked: a history of real months (the thinning rule was tested on
made-up times, and once on forty versions made in a row), and any
system other than Windows.

## 7. Main risks and disadvantages

- **The versions are on this computer only**, and on the same disk as
  the presentation. Losing the disk loses both. Nothing here is a
  backup.
- **A file moved or renamed outside Xenon starts a new history.** Its
  earlier versions stay in the folder but are not listed for it.
- **Deleting a presentation does not delete its versions.** Whole
  copies of it stay in the data folder until the ceilings let them go.
- **Older, name-only copies are listed for any file of that name**,
  and follow that file when it is renamed in Xenon. One of them may
  have been a copy of a different file of the same name.
- **The ceiling for all files can let go of another file's oldest
  version**, which that file's own thinning would have kept.
- **Undo does not reach back across a restore.** The way back is the
  list.
- **Up to ten minutes of work lie between two versions**, and each
  version costs the file's full size; nothing is shared between them.
- **A ten-minute copy that fails is not reported.** The save goes on
  without it, so a gap in the list can be longer than ten minutes
  with nothing said.
- **A version the engine cannot open is listed but cannot be shown,
  restored or copied from the sheet.** The file is still in the folder.
- **Dates come from the file system.** A version made while the clock
  was wrong carries the wrong date; one from the future is dated at
  the moment it was kept.
- **What "dense near now" keeps over months is reasoned, not
  observed.**

## 8. Status

Accepted and implemented (2026-12-04).
