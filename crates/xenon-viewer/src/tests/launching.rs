//! Starting the program: a double-click against a command, a second start
//! while Xenon is running, an address another program holds, and the words
//! the window says (`docs/decisions/arch-007-starting-as-an-application.md`).
//!
//! What is not tested here is the browser itself coming up: these tests
//! check that a start decides to show the page and on which port, and
//! stop short of asking the operating system to do it.

use super::*;
use crate::launch::{
    already_running_words, claim, claim_within, not_opened_words, parse, refused_words, start_app,
    started_words, windows_command_shell, Claim, How, Next, Options, Parsed, DEFAULT_PORT,
    OPEN_IN_THE_PAGE, USAGE,
};
use std::io::ErrorKind;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

fn args(line: &[&str]) -> Vec<String> {
    line.iter().map(|arg| (*arg).to_string()).collect()
}

fn options_of(line: &[&str]) -> Options {
    match parse(&args(line)) {
        Parsed::Run(options) => options,
        other => panic!("{line:?} should start the program, got {other:?}"),
    }
}

/// A program that is not Xenon, holding a loopback port. It reads each
/// request and answers it with `answer`, or (with `None`) accepts every
/// connection and says nothing. The count is of connections it accepted,
/// so a test can tell that it really was asked.
fn foreign_program(answer: Option<&'static str>) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))
        .expect("bind an ephemeral loopback port");
    let port = listener.local_addr().expect("local_addr").port();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            counter.fetch_add(1, Ordering::SeqCst);
            let Some(body) = answer else {
                held.push(stream);
                continue;
            };
            let mut request = Vec::new();
            let mut chunk = [0_u8; 512];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => request.extend_from_slice(&chunk[..n]),
                }
            }
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    (port, asked)
}

/// **A double-click starts an application.** Windows runs a
/// double-clicked program with no argument at all, and a presentation
/// dropped on it with that file's path and nothing else. Both are a
/// person asking for Xenon, and before this rule both got a bare console
/// window with one line of developer's shorthand in it and no browser:
/// found when the first person to try the preview double-clicked the
/// program and reported exactly that window.
#[test]
fn a_start_with_no_option_is_an_application() {
    assert_eq!(
        options_of(&[]),
        Options {
            port: DEFAULT_PORT,
            deck: None,
            data_dir: None,
            how: How::App,
        }
    );
    assert_eq!(DEFAULT_PORT, 7391);

    let dropped = options_of(&[r"C:\Users\someone\Desktop\Talk.pptx"]);
    assert_eq!(dropped.how, How::App, "a file alone is still no option");
    assert_eq!(
        dropped.deck.as_deref(),
        Some(r"C:\Users\someone\Desktop\Talk.pptx")
    );
    assert_eq!(dropped.port, DEFAULT_PORT);
}

/// **One option is enough to make it a command**, and a command gets what
/// it names: no browser unless `--open` asks. This is what keeps scripts,
/// `.claude/launch.json` and every test harness that starts the program
/// on a port of its own from opening a browser tab.
#[test]
fn any_option_makes_the_start_a_command_and_only_open_shows_the_browser() {
    let quiet = How::Command {
        open_browser: false,
    };
    let shown = How::Command { open_browser: true };

    let on_a_port = options_of(&["--port", "7800"]);
    assert_eq!((on_a_port.port, on_a_port.how), (7800, quiet));
    assert_eq!(options_of(&["-p", "7800"]).how, quiet);

    let elsewhere = options_of(&["--data-dir", "D:/xenon-data"]);
    assert_eq!(elsewhere.how, quiet);
    assert_eq!(elsewhere.data_dir, Some(PathBuf::from("D:/xenon-data")));
    assert_eq!(elsewhere.port, DEFAULT_PORT);

    assert_eq!(options_of(&["--open"]).how, shown);
    assert_eq!(options_of(&["-o"]).how, shown);

    // A file beside an option is a command's file, in either order.
    for line in [
        ["deck.pptx", "--port", "7800"],
        ["--port", "7800", "deck.pptx"],
    ] {
        let with_file = options_of(&line);
        assert_eq!(with_file.how, quiet, "{line:?}");
        assert_eq!(with_file.deck.as_deref(), Some("deck.pptx"), "{line:?}");
    }
    let opened = options_of(&["deck.pptx", "--open", "--port", "7800"]);
    assert_eq!((opened.port, opened.how), (7800, shown));
}

/// The command line's refusals are what they were before starting moved
/// into a module of its own: the same reasons, and `--help`.
#[test]
fn a_command_line_that_cannot_be_followed_is_refused_with_its_reason() {
    let refused = |line: &[&str]| match parse(&args(line)) {
        Parsed::Refused(why) => why,
        other => panic!("{line:?} should be refused, got {other:?}"),
    };

    assert_eq!(refused(&["--port"]), "--port needs a value");
    for bad in ["0", "abc", "70000", "-1", ""] {
        assert_eq!(
            refused(&["--port", bad]),
            format!("--port {bad:?} is not a valid port")
        );
    }
    assert_eq!(refused(&["--data-dir"]), "--data-dir needs a folder");
    assert_eq!(refused(&["--data-dir", "  "]), "--data-dir needs a folder");

    let unknown = refused(&["--nope"]);
    assert!(
        unknown.starts_with("unrecognized flag \"--nope\"\n"),
        "{unknown}"
    );
    assert!(unknown.ends_with(USAGE), "the refusal shows the usage");
    // A refusal wins over whatever else the line holds.
    assert_eq!(
        refused(&["deck.pptx", "--open", "--port"]),
        "--port needs a value"
    );

    assert_eq!(parse(&args(&["--help"])), Parsed::Help);
    assert_eq!(parse(&args(&["-h"])), Parsed::Help);
    assert_eq!(parse(&args(&["deck.pptx", "-h"])), Parsed::Help);

    // The usage says what a start with no option does.
    assert!(USAGE.contains("Started with no option at all (a double-click"));
    assert!(USAGE.contains("opens the browser only if --open asks"));
}

/// **The window speaks to the person who double-clicked.** Its words
/// carry the address to type if no browser comes up, say what the window
/// is for and how to quit, and use none of the shorthand the command's
/// one line uses ("loopback only; ctrl-c to stop").
#[test]
fn the_windows_words_are_plain_and_carry_the_address() {
    let in_use = std::io::Error::from(ErrorKind::AddrInUse);
    let denied = std::io::Error::new(ErrorKind::PermissionDenied, "access was refused");
    let path = r"C:\Users\someone\Desktop\Talk.pptx";
    let every = [
        ("started", started_words(7391)),
        ("already running", already_running_words(7391, None)),
        (
            "already running, with a file",
            already_running_words(7391, Some(path)),
        ),
        ("refused, in use", refused_words(7391, &in_use)),
        ("refused, otherwise", refused_words(7391, &denied)),
    ];
    for (which, words) in &every {
        assert!(
            words.contains("\n      http://127.0.0.1:7391\n"),
            "{which}: the address on a line of its own\n{words}"
        );
        let lower = words.to_lowercase();
        for jargon in [
            "loopback",
            "ctrl",
            "port",
            "server",
            "localhost",
            "listener",
            "socket",
            "bind",
            "xenon-viewer",
        ] {
            assert!(!lower.contains(jargon), "{which} says {jargon:?}\n{words}");
        }
        for line in words.lines() {
            assert!(
                line.chars().count() <= 78,
                "{which}: this line is wider than a console window\n{line}"
            );
            assert!(
                line.is_empty() || line.starts_with("  "),
                "{which}: every line stands clear of the window's edge\n{line:?}"
            );
        }
        assert!(words.starts_with('\n') && words.ends_with('\n'), "{which}");
    }

    let started = started_words(7391);
    assert!(started.contains("Xenon is running. It opens in your web browser"));
    assert!(started.contains("Keep this window open while you use Xenon."));
    assert!(started.contains("To quit Xenon, close this window."));

    let again = already_running_words(7391, None);
    assert!(again.contains("Xenon is already running."));
    assert!(again.contains("This window closes by itself."));
    assert!(!again.contains("was not opened"));

    // A file dropped on a second start is not handed to the running
    // Xenon; the words say so, and say how to open it in words the page
    // itself uses.
    let with_file = already_running_words(7391, Some(path));
    assert!(with_file.contains(&format!("This file was not opened:\n      {path}\n")));
    assert!(with_file.contains(&format!("with \"{OPEN_IN_THE_PAGE}\"")));
    assert!(
        UI_HTML.contains(OPEN_IN_THE_PAGE),
        "the page still offers what the window tells the person to choose"
    );

    for (which, words) in [
        ("in use", refused_words(7391, &in_use)),
        ("otherwise", refused_words(7391, &denied)),
    ] {
        assert!(words.contains("Xenon could not start."), "{which}\n{words}");
        assert!(
            words.ends_with("\n  Press Enter to close this window.\n"),
            "{which}: the window stays until its reason has been read\n{words}"
        );
    }
    assert!(refused_words(7391, &in_use).contains("Another program on this computer"));
    assert!(refused_words(7391, &denied).contains("The reason it gave: access was refused"));

    let unopened = not_opened_words(path, "it is not a presentation");
    assert!(unopened.contains(&format!("Xenon could not open this file:\n      {path}\n")));
    assert!(unopened.contains("\n  it is not a presentation\n"));

    // The address is the port's, whatever the port.
    assert!(started_words(7800).contains("\n      http://127.0.0.1:7800\n"));
}

/// **A free address is claimed, and the start serves on it** (VV-INV-2:
/// the listener a start hands on is on this computer's loopback address
/// and nowhere else). The page is shown on the port that was really
/// bound, and the listener is a live one: the real accept loop over it
/// answers.
#[test]
fn a_free_address_is_claimed_and_the_start_serves_on_it() {
    let start = start_app(0, None);
    let Next::Serve(listener) = start.next else {
        panic!("a free port should be served on, got {:?}", start.next);
    };
    let bound = listener.local_addr().expect("local_addr");
    assert_eq!(
        bound.ip(),
        std::net::IpAddr::V4(Ipv4Addr::LOCALHOST),
        "loopback, and only loopback"
    );
    assert_ne!(bound.port(), 0);
    assert_eq!(start.show, Some(bound.port()), "the page is shown");
    assert_eq!(start.words, started_words(bound.port()));

    std::thread::spawn(move || {
        let _ = serve_on(&listener);
    });
    let (code, about) = http_call(bound.port(), "GET", "/api/about");
    assert_eq!(code, 200);
    assert!(String::from_utf8_lossy(&about).contains(&format!(r#""name":"{APP_NAME}""#)));

    assert!(
        matches!(claim(0), Claim::Ours(_)),
        "asking for any free port gets one"
    );
}

/// **A second start finds Xenon running and shows it.** Before this, the
/// second double-click printed "Only one usage of each socket address..."
/// into a window that closed at once. Now the start asks whoever holds
/// the address what it is; Xenon answers with its name, and the start
/// shows that one in the browser and ends. A file dropped on the second
/// start is left alone: the running Xenon's document is not swapped under
/// the person using it.
#[test]
fn a_second_start_finds_xenon_running_and_shows_it_instead() {
    let _guard = lock_globals();
    let port = start_test_server();

    assert!(matches!(claim(port), Claim::AlreadyRunning));

    let start = start_app(port, None);
    assert!(matches!(start.next, Next::EndSoon), "{:?}", start.next);
    assert_eq!(start.show, Some(port), "the running Xenon is shown");
    assert_eq!(start.words, already_running_words(port, None));

    close_session().expect("no deck is open");
    let before = deck_state_json();
    let file = corpus("one-title.pptx").to_string_lossy().into_owned();
    let start = start_app(port, Some(&file));
    assert!(matches!(start.next, Next::EndSoon), "{:?}", start.next);
    assert_eq!(start.show, Some(port));
    assert_eq!(start.words, already_running_words(port, Some(&file)));
    assert_eq!(
        deck_state_json(),
        before,
        "the running Xenon's document is not changed by a second start"
    );
}

/// **Another program on the address is not mistaken for Xenon**, whether
/// it answers something else or nothing at all, and asking it cannot hang
/// the start. The window then gives its reason and waits to be read; no
/// browser is sent to a page that is not Xenon's.
#[test]
fn another_program_on_the_address_is_not_mistaken_for_xenon() {
    let (port, asked) = foreign_program(Some(r#"{"name":"Something Else","version":"1"}"#));
    let Claim::Refused(why) = claim(port) else {
        panic!("another program's port is not Xenon's");
    };
    assert_eq!(why.kind(), ErrorKind::AddrInUse);
    assert!(
        asked.load(Ordering::SeqCst) >= 1,
        "the holder of the port was asked what it is"
    );

    let start = start_app(port, None);
    assert!(matches!(start.next, Next::EndOnEnter), "{:?}", start.next);
    assert_eq!(
        start.show, None,
        "no browser for a page that is not Xenon's"
    );
    assert_eq!(start.words, refused_words(port, &why));

    // One that calls itself something near, and one that only says the
    // words somewhere else in its answer, are not Xenon either.
    for near in [
        r#"{"name":"Xenon Viewer Two"}"#,
        r#"{"title":"Xenon Viewer","name":"x"}"#,
    ] {
        let (port, _) = foreign_program(Some(near));
        assert!(matches!(claim(port), Claim::Refused(_)), "{near}");
    }

    // A holder that accepts and never answers is given the patience it
    // is allowed and no more.
    let (silent, asked) = foreign_program(None);
    let began = Instant::now();
    let Claim::Refused(why) = claim_within(silent, Duration::from_millis(300)) else {
        panic!("a silent program is not Xenon");
    };
    assert_eq!(why.kind(), ErrorKind::AddrInUse);
    assert!(asked.load(Ordering::SeqCst) >= 1, "it was asked");
    assert!(
        began.elapsed() < Duration::from_secs(5),
        "asking took {:?}",
        began.elapsed()
    );
}

/// **A presentation dropped on the program is opened**, through the same
/// door as every other way of opening one, and one that will not open is
/// said in the window while Xenon still starts, on its home page.
#[test]
fn a_dropped_presentation_is_opened_and_one_that_will_not_open_is_said() {
    let _guard = lock_globals();
    close_session().expect("no deck is open");

    let file = corpus("one-title.pptx").to_string_lossy().into_owned();
    let start = start_app(0, Some(&file));
    let Next::Serve(listener) = start.next else {
        panic!("a free port should be served on, got {:?}", start.next);
    };
    let port = listener.local_addr().expect("local_addr").port();
    assert_eq!(start.words, started_words(port), "nothing went wrong");
    let state = deck_state_json();
    assert!(state.contains(r#""open":true"#), "{state}");
    assert!(state.contains("one-title.pptx"), "{state}");
    drop(listener);

    close_session().expect("the deck closes");
    let missing = corpus("no-such-presentation.pptx")
        .to_string_lossy()
        .into_owned();
    let start = start_app(0, Some(&missing));
    let Next::Serve(listener) = start.next else {
        panic!("Xenon still starts, got {:?}", start.next);
    };
    let port = listener.local_addr().expect("local_addr").port();
    assert_eq!(start.show, Some(port), "and still shows itself");
    assert!(
        start.words.starts_with(&format!(
            "\n  Xenon could not open this file:\n      {missing}\n"
        )),
        "{}",
        start.words
    );
    assert!(
        start.words.ends_with(&started_words(port)),
        "{}",
        start.words
    );
    assert!(deck_state_json().contains(r#""open":false"#));
}

/// **The helper that opens the browser is Windows' own, by its full
/// path.** A program started by a double-click runs from wherever it was
/// unpacked, and a bare `cmd` would be looked for in that folder first.
#[test]
fn the_browser_is_opened_through_windows_own_shell_by_its_full_path() {
    let shell = windows_command_shell();
    if cfg!(windows) {
        assert!(shell.is_absolute(), "{}", shell.display());
        assert!(shell.is_file(), "{}", shell.display());
        let lower = shell.to_string_lossy().to_lowercase();
        assert!(lower.ends_with(r"\system32\cmd.exe"), "{lower}");
    } else {
        // Not used off Windows; the fallback is the bare name.
        assert_eq!(shell, PathBuf::from("cmd"));
    }
}
