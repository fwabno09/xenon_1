//! Starting Xenon: what the command line asked for, and what the program
//! does when a person starts it as an application.
//!
//! The same program is started in two ways, and they want different
//! things from it.
//!
//! - **By a person**, with a double-click or by dropping a presentation
//!   on the program. The operating system then runs it with no option at
//!   all, in a console window of its own. That person wants Xenon on the
//!   screen, so the program shows its page in the default browser and
//!   says in plain words what the window is for. A second start while
//!   Xenon is running shows the running one instead of failing, and a
//!   start that cannot succeed keeps the window open until its reason has
//!   been read: a console window made for a double-click closes the
//!   moment the program ends.
//! - **By a command**, with at least one option (`--port`, `--data-dir`,
//!   `--open`). It gets exactly what it names and one line saying where
//!   the page is; the browser opens only if `--open` asks.
//!
//! The rule that tells the two apart reads the command line and nothing
//! else ([`How`]), so it can be stated, tested and predicted.
//! `docs/decisions/arch-007-starting-as-an-application.md` has the
//! alternatives and what this one costs.
//!
//! SPEC-09 does not say how the viewer is started. What it does say holds
//! here as everywhere: the only address this module binds, asks or shows
//! is this computer's own loopback address (VV-INV-2).

use std::io::{BufRead, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use crate::recent;
use crate::server::{bind_loopback, serve_on, APP_NAME};
use crate::session::open_deck;

/// The port Xenon listens on unless `--port` names another.
pub(crate) const DEFAULT_PORT: u16 = 7391;

/// How long the program that already holds the port has to say that it
/// is Xenon.
const PROBE_PATIENCE: Duration = Duration::from_secs(2);

/// The most of an answer that is read while asking that.
const PROBE_ANSWER_CAP: usize = 4096;

/// How long the window of a second start stays, so that its few lines can
/// be read before it closes.
const READING_TIME: Duration = Duration::from_secs(4);

/// The two ways the program is started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum How {
    /// With no option at all: a double-click, or a presentation dropped
    /// on the program. Xenon shows itself in the browser and speaks in
    /// plain words.
    App,
    /// With at least one option: a command that says what it wants. The
    /// browser opens only if `--open` asks.
    Command {
        /// `--open` was given.
        open_browser: bool,
    },
}

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Options {
    /// The loopback port to listen on.
    pub(crate) port: u16,
    /// A presentation to open at the start.
    pub(crate) deck: Option<String>,
    /// Where the recent list, its pictures and the kept versions go,
    /// when the command line says.
    pub(crate) data_dir: Option<PathBuf>,
    /// Which of the two starts this is.
    pub(crate) how: How,
}

/// What reading the command line came to.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Parsed {
    /// Start, as these options say.
    Run(Options),
    /// `--help`: print [`USAGE`] and stop.
    Help,
    /// The command line cannot be followed; the text says why.
    Refused(String),
}

/// Read the arguments after the program's name.
///
/// An argument that begins with `-` is an option, and one option is
/// enough to make the start a [`How::Command`]. With none (no argument
/// at all, or only a presentation's path) it is [`How::App`].
pub(crate) fn parse(args: &[String]) -> Parsed {
    let mut options = Options {
        port: DEFAULT_PORT,
        deck: None,
        data_dir: None,
        how: How::App,
    };
    let mut open_browser = false;
    let mut any_option = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        any_option |= arg.starts_with('-');
        match arg.as_str() {
            "--port" | "-p" => {
                let Some(raw) = rest.next() else {
                    return Parsed::Refused("--port needs a value".to_string());
                };
                match raw.parse::<u16>() {
                    Ok(port) if port > 0 => options.port = port,
                    _ => return Parsed::Refused(format!("--port {raw:?} is not a valid port")),
                }
            }
            "--open" | "-o" => open_browser = true,
            "--data-dir" => {
                let Some(raw) = rest.next().filter(|v| !v.trim().is_empty()) else {
                    return Parsed::Refused("--data-dir needs a folder".to_string());
                };
                options.data_dir = Some(PathBuf::from(raw));
            }
            "--help" | "-h" => return Parsed::Help,
            other if other.starts_with('-') => {
                return Parsed::Refused(format!("unrecognized flag {other:?}\n{USAGE}"));
            }
            other => options.deck = Some(other.to_string()),
        }
    }
    if any_option {
        options.how = How::Command { open_browser };
    }
    Parsed::Run(options)
}

/// The program, from its arguments (those after its own name) to its
/// exit code: 0 when it ends well, 1 when it could not serve, 3 when the
/// command line cannot be followed.
pub(crate) fn run(args: &[String]) -> ExitCode {
    let options = match parse(args) {
        Parsed::Run(options) => options,
        Parsed::Help => {
            println!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Parsed::Refused(why) => {
            eprintln!("xenon-viewer: {why}");
            return ExitCode::from(3);
        }
    };
    if let Some(dir) = options.data_dir {
        recent::set_dir(Some(dir));
    }
    let deck = options.deck.as_deref();
    match options.how {
        How::App => run_app(options.port, deck),
        How::Command { open_browser } => run_command(options.port, deck, open_browser),
    }
}

/// Start for a command: open what it named, bind, say in one line where
/// the page is, and serve until the process is killed.
fn run_command(port: u16, deck: Option<&str>, open_browser: bool) -> ExitCode {
    // Opening the deck named on the command line is a convenience, not a
    // precondition: the page can open a file itself, so a failure here is
    // reported and the server still starts.
    if let Some(path) = deck {
        match open_deck(path) {
            Ok(count) => println!("xenon-viewer: opened {path} ({count} slide(s))"),
            Err(message) => eprintln!("xenon-viewer: {message}"),
        }
    }
    let listener = match bind_loopback(port) {
        Ok(listener) => listener,
        Err(e) => {
            eprintln!("xenon-viewer: {e}");
            return ExitCode::from(1);
        }
    };
    println!(
        "xenon-viewer: {}  (loopback only; ctrl-c to stop)",
        address(port)
    );
    let _ = std::io::stdout().flush();
    if open_browser {
        if let Err(e) = show_in_browser(port) {
            // The address is already printed above and the server is up
            // either way.
            eprintln!(
                "xenon-viewer: could not open a browser ({e}); visit {}/",
                address(port)
            );
        }
    }
    match serve_on(&listener) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xenon-viewer: {e}");
            ExitCode::from(1)
        }
    }
}

/// What became of asking for the port.
#[derive(Debug)]
pub(crate) enum Claim {
    /// The port is this program's: serve on it.
    Ours(TcpListener),
    /// Xenon is already running there.
    AlreadyRunning,
    /// The port could not be had, and whatever holds it did not say it
    /// is Xenon.
    Refused(std::io::Error),
}

/// Ask for `port` on this computer's loopback address. When it cannot be
/// had, find out whether that is because Xenon is already running.
pub(crate) fn claim(port: u16) -> Claim {
    claim_within(port, PROBE_PATIENCE)
}

/// [`claim`], with how long the holder of the port has to say that it is
/// Xenon.
pub(crate) fn claim_within(port: u16, patience: Duration) -> Claim {
    match bind_loopback(port) {
        Ok(listener) => Claim::Ours(listener),
        Err(_) if xenon_answers_at(port, patience) => Claim::AlreadyRunning,
        Err(e) => Claim::Refused(e),
    }
}

/// Whether the program listening on this computer's `port` is Xenon. It
/// is asked what it is (`/api/about`) and has `patience` to connect and
/// about as long again to answer; no answer, a late one or another one
/// all count as "no".
fn xenon_answers_at(port: u16, patience: Duration) -> bool {
    let addr = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, patience) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(patience));
    let _ = stream.set_write_timeout(Some(patience));
    let request =
        format!("GET /api/about HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(request.as_bytes()).is_err() {
        return false;
    }
    // One read can wait `patience`; the deadline keeps a holder that
    // sends a little at a time from being listened to for ever.
    let deadline = Instant::now() + patience;
    let mut answer = Vec::new();
    let mut chunk = [0_u8; 1024];
    while answer.len() < PROBE_ANSWER_CAP && Instant::now() < deadline {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => answer.extend_from_slice(&chunk[..n]),
        }
    }
    String::from_utf8_lossy(&answer).contains(&format!(r#""name":"{APP_NAME}""#))
}

/// The address a person types to reach Xenon on `port`.
fn address(port: u16) -> String {
    format!("http://127.0.0.1:{port}")
}

/// Ask the operating system to show this program's own page in the
/// person's default browser, so that starting Xenon is one action rather
/// than "run this, then go and type an address".
///
/// Only ever this computer's own loopback address: the URL is built here
/// from the port, never from input.
///
/// # Errors
/// The helper that opens the browser could not be started.
pub(crate) fn show_in_browser(port: u16) -> std::io::Result<()> {
    let url = format!("{}/", address(port));
    let spawned = if cfg!(windows) {
        // `start` is a cmd builtin; its first quoted argument is a window
        // title, hence the empty one.
        std::process::Command::new(windows_command_shell())
            .args(["/C", "start", "", &url])
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(&url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(&url).spawn()
    };
    spawned.map(drop)
}

/// Windows' own command shell, by its full path.
///
/// A bare `cmd` is looked for in the folder this program was started
/// from before Windows' own folders, and a program started by a
/// double-click sits wherever it was unpacked, often the Downloads
/// folder. Naming the shell by its path keeps a file called `cmd.exe`
/// that happens to lie beside Xenon from being run in its place. The
/// bare name is the fallback where that path does not hold a file.
pub(crate) fn windows_command_shell() -> PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join("System32").join("cmd.exe"))
        .filter(|shell| shell.is_file())
        .unwrap_or_else(|| PathBuf::from("cmd"))
}

/// What a start as an application comes to, decided before anything is
/// said or shown.
#[derive(Debug)]
pub(crate) struct Start {
    /// What the window says.
    pub(crate) words: String,
    /// The port whose page is shown in the browser, if one is.
    pub(crate) show: Option<u16>,
    /// What the program does after that.
    pub(crate) next: Next,
}

/// What the program does once its window has said its words.
#[derive(Debug)]
pub(crate) enum Next {
    /// Serve on this listener until the window is closed.
    Serve(TcpListener),
    /// Xenon was running already: leave the words up for a moment, then
    /// end.
    EndSoon,
    /// The start failed: hold the window until Enter is pressed, then
    /// end.
    EndOnEnter,
}

/// Decide what a start as an application does: ask for `port`, and open
/// `deck` (a presentation dropped on the program) if the port is ours.
pub(crate) fn start_app(port: u16, deck: Option<&str>) -> Start {
    match claim(port) {
        Claim::Ours(listener) => {
            // The words carry the port that was really bound.
            let port = listener.local_addr().map_or(port, |bound| bound.port());
            let mut words = String::new();
            if let Some(path) = deck {
                // As for a command: a file that will not open is said,
                // and Xenon starts on its home page.
                if let Err(reason) = open_deck(path) {
                    words.push_str(&not_opened_words(path, &reason));
                }
            }
            words.push_str(&started_words(port));
            Start {
                words,
                show: Some(port),
                next: Next::Serve(listener),
            }
        }
        Claim::AlreadyRunning => Start {
            words: already_running_words(port, deck),
            show: Some(port),
            next: Next::EndSoon,
        },
        Claim::Refused(why) => Start {
            words: refused_words(port, &why),
            show: None,
            next: Next::EndOnEnter,
        },
    }
}

/// Start as an application: say what the window is for, show the page in
/// the person's browser, and serve until the window is closed.
fn run_app(port: u16, deck: Option<&str>) -> ExitCode {
    let start = start_app(port, deck);
    say(&start.words);
    if let Some(port) = start.show {
        // If no browser opens, the words already give the address to
        // type.
        let _ = show_in_browser(port);
    }
    match start.next {
        Next::Serve(listener) => match serve_on(&listener) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                say(&stopped_words(&why));
                wait_for_enter();
                ExitCode::from(1)
            }
        },
        Next::EndSoon => {
            std::thread::sleep(READING_TIME);
            ExitCode::SUCCESS
        }
        Next::EndOnEnter => {
            wait_for_enter();
            ExitCode::from(1)
        }
    }
}

/// What the window says once Xenon is up.
pub(crate) fn started_words(port: u16) -> String {
    format!(
        "\n  Xenon is running. It opens in your web browser in a moment.\n\
         \n  If it does not, type this address into your browser:\n\
         \x20     {}\n\
         \n  Keep this window open while you use Xenon.\n\
         \x20 To quit Xenon, close this window.\n\n",
        address(port)
    )
}

/// What a second start says: Xenon was running already, so this start
/// only shows it. A presentation dropped on the program is not handed
/// over to the running Xenon, and the words say so.
pub(crate) fn already_running_words(port: u16, deck: Option<&str>) -> String {
    let mut words = format!(
        "\n  Xenon is already running. It opens in your web browser in a moment.\n\
         \n  If it does not, type this address into your browser:\n\
         \x20     {}\n",
        address(port)
    );
    if let Some(path) = deck {
        words.push_str(&format!(
            "\n  This file was not opened:\n\
             \x20     {path}\n\
             \x20 Open it from inside Xenon, with \"{OPEN_IN_THE_PAGE}\".\n"
        ));
    }
    words.push_str("\n  This window closes by itself.\n\n");
    words
}

/// What the page calls opening a file, as [`already_running_words`]
/// quotes it. A test holds the two together.
pub(crate) const OPEN_IN_THE_PAGE: &str = "Open a presentation";

/// What the window says when the address Xenon needs cannot be had and
/// it is not Xenon that has it.
pub(crate) fn refused_words(port: u16, why: &std::io::Error) -> String {
    let (cause, advice) = if why.kind() == std::io::ErrorKind::AddrInUse {
        (
            "  Another program on this computer is using the address Xenon needs:\n".to_string(),
            "  If you know which program that is, close it and start Xenon again.\n\
             \x20 If you do not, restarting the computer may free the address.\n",
        )
    } else {
        (
            format!(
                "  This computer did not let Xenon use the address it needs.\n\
                 \x20 The reason it gave: {why}\n\
                 \x20 The address:\n"
            ),
            "  Restarting the computer may help.\n",
        )
    };
    format!(
        "\n  Xenon could not start.\n\
         \n{cause}\
         \x20     {}\n\
         \n{advice}\
         \n  Press Enter to close this window.\n",
        address(port)
    )
}

/// What the window says when a presentation dropped on the program does
/// not open. `reason` is what opening it reported.
pub(crate) fn not_opened_words(path: &str, reason: &str) -> String {
    format!(
        "\n  Xenon could not open this file:\n\
         \x20     {path}\n\
         \x20 {reason}\n"
    )
}

/// What the window says if serving ends, which the accept loop does not
/// do today.
fn stopped_words(why: &std::io::Error) -> String {
    format!(
        "\n  Xenon has stopped.\n\
         \x20 The reason it gave: {why}\n\
         \n  Press Enter to close this window.\n"
    )
}

/// Print for the person at the window, and let nothing sit in a buffer.
fn say(words: &str) {
    print!("{words}");
    let _ = std::io::stdout().flush();
}

/// Hold the window open until Enter is pressed. With no keyboard behind
/// standard input (a start from a script) this returns at once.
fn wait_for_enter() {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
}

/// The text `--help` prints.
pub(crate) const USAGE: &str = "\
usage: xenon-viewer [FILE.pptx] [--port N] [--open] [--data-dir DIR]

Opens a local, loopback-only review UI over the real Xenon engine.
Every slide image it shows is Engine::render_png output (VV-INV-1);
the listener binds 127.0.0.1 only and the page loads nothing off-machine
(VV-INV-2).

The page can browse this machine for a deck, step through slides, present
full screen, run the engine's verify, and apply the engine's twenty-three
mutation ops (text, style, bullets, links, transform, fill, outline,
shadow, z-order, grouping, paragraph and run insert/delete, shape
insert/duplicate/delete, titles, slide backgrounds, new slides, reset)
before saving -- over its own file (Ctrl+S, and automatically after each
change), backed up first, or as a copy.

With no FILE it starts on the home page: open a presentation, create a
new one, or pick up one opened before. That list of recent files (paths
and a small picture of each first slide) is kept in this user's own
application-data folder, unless --data-dir or XENON_DATA_DIR names another.

Started with no option at all (a double-click, or a FILE dropped on the
program) it is an application: it opens the page in the default browser
and says in plain words what its window is for; if Xenon is already
running, it shows that one and ends. With any option it does what the
options say, and opens the browser only if --open asks.

  FILE.pptx      deck to open at startup (optional; the page can browse)
  --port, -p N   port to bind on 127.0.0.1 (default 7391)
  --open, -o     open the page in the default browser once listening
  --data-dir DIR keep the recent-presentations list in DIR
  --help, -h     this message";
