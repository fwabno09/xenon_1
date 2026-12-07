# arch-007 — What the program does when it is started by a double-click

Date: 2026-12-07. Found by the repo owner while trying the preview meant
for friends: they double-clicked the program file and got a black window
holding one line, `xenon-viewer: http://127.0.0.1:7391  (loopback only;
ctrl-c to stop)`, and no Xenon on the screen.

## 1. Why the decision matters

The application is a console program that serves a page to a browser.
Showing that page was the job of an option, `--open`, and the preview
carried a second file, `Start Xenon.cmd`, whose purpose was to pass it.
A person who clicked the program itself got a window that reads as a
failure, although Xenon was running behind it. Windows starts a
double-clicked program with no argument at all (seen on that start: the
command line was the quoted path and nothing more), so the program had
nothing that told it a person was waiting.

Five things had to be decided.

- **How the program knows a person started it.**
- **What it does then.**
- **What a second start does.** Before this, the second start printed
  `Only one usage of each socket address (protocol/network address/port)
  is normally permitted. (os error 10048)` and ended with code 1 after
  0.08 s (measured on the preview build). A console window opened for a
  double-click closes when its program ends, so the line was gone before
  it could be read.
- **What the window says**, when the start works and when it cannot.
- **Whether a package needs two files to click or one.**

Three rules of this repository bound the answers. `unsafe` is forbidden
in the whole workspace, so the program cannot call Windows itself (to
ask who owns its console window, to hide it, or to name it). The viewer
has no third-party dependency. And VV-INV-2: the listener is on this
computer's loopback address and the page loads nothing from elsewhere.

This record covers how a start is told apart, what each kind of start
does, and the words in the window. It does not cover an installer, a
Start-menu entry, an icon for the program, signing, or how a download is
built (SPEC-18).

## 2. Options

How the program knows a person started it:

- **A1. It does not; a second file passes `--open`** (what there was).
- **A2. By the command line alone: no option at all means a person
  started it.** An argument that begins with `-` is an option; a
  presentation's path is not.
- **A3. By asking the operating system** whether the console window was
  made for this program.
- **A4. Build it as a windowed program**, which has no console window.
- **A5. Open the browser on every start**, whatever the command line.

What a second start does:

- **B1. It fails** with the operating system's message (what there was).
- **B2. It asks whatever holds the address what it is. If that is Xenon,
  it shows the running one in the browser and ends.**
- **B3. It takes another port** and runs a second Xenon.
- **B4. As B2, and it also hands a dropped presentation to the running
  Xenon.**

What the window says:

- **C1. The command's one line.**
- **C2. Plain words**: Xenon is running, the address to type if no
  browser comes up, keep the window open, close it to quit. On a start
  that cannot work: the reason, and "Press Enter to close this window".

What a package holds:

- **P1. The program and a Start file.**
- **P2. The program, as the one thing to click.**

## 3. Pros and cons

| Option | For | Against |
|---|---|---|
| A1 | The program does one thing however it is started | Clicking the program itself looks like a failure; the package has a right file and a wrong file to click |
| A2 | A rule in one sentence; decided from the command line, so it is tested without an operating system; every start that names a port keeps what it had | A bare start from a terminal now opens a browser tab; a script that passes no option would too |
| A3 | Tells a double-click from a terminal exactly | Needs a call into Windows (`unsafe`) or a dependency; another answer on every other system |
| A4 | No black window | Nothing to close in order to quit: the page would need a Quit and the program a way to end; a start from a terminal says nothing |
| A5 | Nothing to tell apart | The tests, the development server and every scripted start would each open a tab |
| B1 | Nothing to build | The message cannot be read, and what it says is not what the person needs to hear |
| B2 | A second double-click does what the person meant; one Xenon, one data folder | The answer of a program on this computer is trusted (section 7); a holder that does not answer costs the start a few seconds |
| B3 | Always starts | Two programs writing one recent list and one folder of kept versions, perhaps one file |
| B4 | A dropped file opens | The running Xenon's document is replaced while a tab may be showing it |
| C1 | One wording | "loopback only; ctrl-c to stop" is shorthand for programmers |
| C2 | Says what the window is for and how to quit | Two wordings to keep true |
| P1 | The Start file can say "unzip first" when the program is missing | Two things to click |
| P2 | One thing to click; a start from inside a zip is a bare start as well, which is how the fault was found | The folder no longer explains itself when the program is missing |

## 4. Evaluation criteria

1. A person who double-clicks the program gets Xenon on the screen
   without typing anything.
2. A package can hold one thing to click.
3. A start that names what it wants (the tests, the development server,
   anything with a port of its own) opens no browser and prints what it
   printed.
4. The rule can be said in a sentence and tested without the operating
   system.
5. A second start does no harm: no second program writing the same
   data, and no document swapped under the person using it.
6. A start that cannot work can be read.
7. VV-INV-2 holds: nothing but this computer's loopback address is
   bound, asked or shown.
8. No `unsafe` and no new dependency.

## 5. Recommendation

**A2, B2, C2 and P2**, with these rules:

- **No option at all is a start as an application**: no argument, or
  only a presentation's path (what Windows passes when a file is dropped
  on the program). One option of any kind makes it a command.
- **A start as an application** asks for the usual port (7391).
  - *The port is free:* a dropped presentation is opened; the window
    says its words; the page is shown in the default browser; the
    program serves until the window is closed. A dropped file that does
    not open is said in the window, and Xenon starts on its home page.
  - *Xenon already holds it:* the window says so, the running one is
    shown in the browser, and the window closes by itself after four
    seconds, with code 0. A dropped presentation is not opened, and the
    words say that and how to open it.
  - *Something else holds it, or it cannot be had:* the window gives the
    reason and waits for Enter, then ends with code 1. No browser is
    opened.
- **"Is that Xenon" is one question**: `GET /api/about` to
  127.0.0.1 on that port, with two seconds to connect and about as long
  to answer, at most 4,096 bytes read, looking for `"name":"Xenon
  Viewer"` (the name `/api/about` gives, from one constant).
- **A command is unchanged**: it prints its one line, opens the browser
  only if `--open` asks, and ends with the codes it had (3 for a command
  line it cannot follow, 1 when it cannot bind).
- **The helper that opens the browser on Windows is named by its full
  path**, `%SystemRoot%\System32\cmd.exe`. A bare `cmd` is looked for
  first in the folder the program was started from, which for a
  double-clicked program is wherever it was unpacked.
- **Binding stays in one function** (`server::bind_loopback`), so
  VV-INV-2 is still enforced in one line.

## 6. Why it is recommended

- **Criterion 1** is the reported fault, and A2 meets it for the click
  that was actually made. The runs of 2026-12-07, on a build that
  differs from this one in its port number only: started through the
  shell with no argument, which gave the same command line as the
  double-click that showed the fault, the program's own console window
  showed its words and the page was served; a bare second start was
  answered by a stand-in for a running Xenon, and a browser then came
  to that stand-in and asked for the page.
- **Criterion 3**: every start in this repository that is not a person
  passes an option (`.claude/launch.json` passes `--port`; no tool or
  workflow starts the viewer), so none of them changes.
- **Criteria 4 and 8** rule out A3. A4 was set aside because it is a
  larger change with a new question of its own (how Xenon is quit); it
  stays open as a later step.
- **Criterion 5** separates B2 from B3 and B4. Not handing a dropped
  file over is the cautious half of B4: the person is told, and loses a
  click.
- **Criterion 6**: a console window made for a double-click closes when
  the program ends, so the failing start waits for Enter. Started with
  nothing behind standard input, it ends at once.
- **Criterion 7**: the question is put to 127.0.0.1, and the address
  shown in the browser is built from the port, never from input.

## 7. Main risks and disadvantages

- **A bare start from a terminal now opens a browser tab**, and a bare
  start that cannot work waits for Enter. Any option gives the old
  behaviour (`xenon-viewer --port 7391`). A script outside this
  repository that starts the program with no option would open a tab.
- **The black window stays**, and closing it is still the only way to
  quit. Its words now say so. If the window turns out to confuse people,
  A4 with a Quit in the page is the next step.
- **The answer to "is that Xenon" is trusted.** A program on this
  computer that holds the port and gives Xenon's name is taken for
  Xenon, and the browser is sent to its page. That program could already
  serve anything at that address, which a person typing the address
  would reach as well. An older Xenon gives the same name: a second
  start of a newer build shows the older one that is running, and does
  not say so.
- **The program does not learn whether a browser came up.** It starts
  the operating system's helper and does not wait for it; the words give
  the address to type. On macOS and Linux the helpers (`open`,
  `xdg-open`) are those `--open` already used, and they were not run for
  this change.
- **A start as an application cannot choose its port.** If another
  program holds 7391, the window says so and Xenon does not start; the
  way round is a command (`--port N --open`).
- **Dropping several files opens the last one**, as a command line
  naming several did before.
- **An antivirus may take the program for a threat.** One release build
  of this change was reported by the antivirus that comes with Windows
  (as `Trojan:Win32/Bearfoos.A!ml`) at its second start, seconds after
  its first start with no option from a freshly unzipped folder, and
  was removed. The report was not reproduced. A second build of the
  same commit, made in another folder (the two files differ, though the
  commit and the settings were the same), went through the same starts,
  and through a start as a file marked as downloaded from the internet
  with a watch of twelve minutes after it, and was left alone. So were
  three other builds: one of the code before this change, and two of
  this change with one constant altered. A build written afterwards to
  the path where the first had been reported was reported in turn,
  having only printed its usage, which points at the place rather than
  at the code. Why the one file was reported was not established, so it
  is not known whether a start that opens the browser unasked, through
  the command shell, weighs in such a verdict. The program carries no
  publisher's signature, and someone who is given a build may meet the
  same report on their own computer.
- **What was not run:** a double-click in File Explorer itself (the
  start through the shell stands in for it). On a first start the
  browser coming up was not seen from the browser's side; on a second
  start it was, by the request that arrived. Windows' warning for a
  program that came from another computer was not looked at.

## 8. Status

Accepted and implemented (2026-12-07).
