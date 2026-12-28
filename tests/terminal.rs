//! The program itself, in a terminal of its own and in the fake system.

#[path = "common/world.rs"]
mod world;

use std::fs::File;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use updatelite::engine::pty::spawn;
use updatelite::history;
use updatelite::sys::Cmd;
use world::World;

fn command(w: &World, args: &[&str]) -> Cmd {
    let s = &w.sys;
    let mut c = s.cmd("sh");
    c.program = env!("CARGO_BIN_EXE_updatelite").into();
    c = c.args(args).env("UPDATELITE_ROOT", &s.root).env("LANG", "en_GB.UTF-8").env("TERM", "xterm-256color");
    for (k, d) in [("XDG_CACHE_HOME", ".cache"), ("XDG_STATE_HOME", ".local/state"), ("XDG_CONFIG_HOME", ".config")] {
        c = c.env(k, s.home.join(d));
    }
    c
}

fn plain(w: &World, args: &[&str]) -> (i32, String, String) {
    let mut c: Command = command(w, args).std();
    let o = c.stdin(Stdio::null()).output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap())
}

/// Somebody in front of a terminal.
struct Seat {
    child: Child,
    screen: Option<File>,
    reader: Option<std::thread::JoinHandle<()>>,
    closing: Arc<AtomicBool>,
    output: Receiver<Vec<u8>>,
    seen: String,
}

impl Seat {
    fn new(c: &Cmd) -> Seat {
        let (child, master) = spawn(c).unwrap();
        let screen = File::from(master);
        rustix::termios::tcsetwinsize(&screen, rustix::termios::Winsize { ws_row: 40, ws_col: 120, ws_xpixel: 0, ws_ypixel: 0 }).unwrap();
        let mut source = screen.try_clone().unwrap();
        let (tx, output) = channel();
        let closing = Arc::new(AtomicBool::new(false));
        let gone = closing.clone();
        let reader = std::thread::spawn(move || {
            let mut b = [0; 8192];
            let wait = Timespec { tv_sec: 0, tv_nsec: 20_000_000 };
            while !gone.load(Ordering::Relaxed) {
                if poll(&mut [PollFd::new(&source, PollFlags::IN)], Some(&wait)) == Ok(0) {
                    continue;
                }
                match source.read(&mut b) {
                    Ok(n @ 1..) if tx.send(b[..n].to_vec()).is_ok() => {}
                    _ => break,
                }
            }
        });
        Seat { child, screen: Some(screen), reader: Some(reader), closing, output, seen: String::new() }
    }

    /// Waits until this text has been on the screen. A frame only repaints what changes, so the
    /// text has to be new and in one piece.
    fn sees(&mut self, text: &str) {
        let until = Instant::now() + Duration::from_secs(8);
        while !strip(&self.seen).contains(text) {
            assert!(Instant::now() < until, "never saw {text:?} in:\n{}", strip(&self.seen));
            if let Ok(b) = self.output.recv_timeout(Duration::from_millis(100)) {
                self.seen += &String::from_utf8_lossy(&b);
            }
        }
        self.seen.clear();
    }

    fn types(&mut self, keys: &str) {
        self.screen.as_ref().unwrap().write_all(keys.as_bytes()).unwrap();
    }

    /// Closes the window. Nothing keeps the terminal open, so the system hangs it up.
    fn closes(&mut self) {
        self.closing.store(true, Ordering::Relaxed);
        self.reader.take().unwrap().join().unwrap();
        self.screen = None;
    }

    fn ends(&mut self) -> i32 {
        let until = Instant::now() + Duration::from_secs(8);
        loop {
            while let Ok(b) = self.output.try_recv() {
                self.seen += &String::from_utf8_lossy(&b);
            }
            if let Some(s) = self.child.try_wait().unwrap() {
                return s.code().unwrap_or(-1);
            }
            assert!(Instant::now() < until, "it does not end:\n{}", strip(&self.seen));
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// The text without colours or cursor moves. A jump becomes a space.
fn strip(s: &str) -> String {
    let mut out = String::new();
    let mut c = s.chars().peekable();
    while let Some(x) = c.next() {
        if x != '\x1b' {
            out.push(x);
            continue;
        }
        if c.peek() == Some(&'[') {
            c.next();
            let end = c.by_ref().find(|x| x.is_ascii_alphabetic() || *x == '~');
            if end == Some('H') {
                out.push(' ');
            }
        }
    }
    out
}

fn system() -> World {
    let w = World::new();
    w.package("alpha", "1.0-1", Some("2.0-1")).package("beta", "1.0-1", Some("1.1-1"));
    w.aur("tool-git", &["tool"], "good");
    w
}

// ── Without a terminal ─────────────────────────────────────────────────────

#[test]
fn a_dry_run_lists_and_changes_nothing() {
    let w = system();
    w.write("etc/thing.conf.pacnew", "new\n");
    let (code, out, _) = plain(&w, &["--dry-run"]);
    assert_eq!(code, 0, "{out}");
    for what in ["Repositories (2)", "alpha", "1.0-1 → 2.0-1", "AUR (1)", "3 updates · 2.0 MiB to download", "1 .pacnew file to review"]
    {
        assert!(out.contains(what), "{what}\n{out}");
    }
    assert!(!out.contains('\x1b'), "no colours in a pipe");
    assert_eq!(w.version("alpha").unwrap(), "1.0-1");
    assert!(!w.calls().contains("-Syu"));
    assert!(!out.contains("Cleanup"), "there is nothing to clean: {out}");
    w.write("offline", "");
    assert_eq!(plain(&w, &["--dry-run"]).0, 1);
}

#[test]
fn a_run_without_a_terminal_tells_it_and_its_code() {
    let w = system();
    let (code, out, _) = plain(&w, &[]);
    assert_eq!(code, 0, "{out}");
    assert!(out.contains("▸ Repositories") && out.contains("Done: 3 updates"), "{out}");
    assert_eq!(w.version("tool").unwrap(), "2.0-1");

    let w = system();
    w.write("trouble", "echo 'error: boom'; exit 1\n");
    let (code, out, _) = plain(&w, &[]);
    assert_eq!(code, 1, "{out}");
    assert!(out.contains("Ended with failures: Repositories") && out.contains("pacman: boom"), "{out}");
}

#[test]
fn what_cannot_start_ends_with_two() {
    let w = system();
    let (code, _, err) = plain(&w, &["--nope"]);
    assert!(code == 2 && err.contains("--nope is not an option"), "{err}");
    w.write("home/.config/updatelite/config.toml", "[cleanup\norphans = yes");
    let (code, _, err) = plain(&w, &["--dry-run"]);
    assert!(code == 2 && err.contains("config.toml"), "{err}");
    let w = system();
    w.write("password", "sesame");
    assert_eq!(plain(&w, &[]).0, 2, "there is nobody to ask for the password");
    let w = system();
    w.write("var/lib/pacman/db.lck", "");
    assert_eq!(plain(&w, &[]).0, 2);
}

#[test]
fn the_small_options_work() {
    let w = system();
    assert_eq!(plain(&w, &["--version"]).1.trim(), concat!("updateLITE v", env!("CARGO_PKG_VERSION")));
    let help = plain(&w, &["--help"]).1;
    for o in ["--dry-run", "--now", "--plain", "--no-cleanup", "--no-services", "--retry-failed", "--create-config", "--version"] {
        assert!(help.contains(o), "{help}");
    }
    assert!(!help.contains("completions"));
    for shell in ["fish", "bash", "zsh"] {
        assert!(plain(&w, &["completions", shell]).1.contains("retry-failed"), "{shell}");
    }
    assert!(plain(&w, &["--create-config"]).1.contains("~/.config/updatelite/config.toml"));
    assert!(w.at("home/.config/updatelite/config.toml").exists());
    assert!(plain(&w, &["--create-config"]).1.contains("already"));
}

// ── With one ───────────────────────────────────────────────────────────────

#[test]
fn from_the_countdown_to_the_farewell() {
    let w = system();
    w.write("home/.config/updatelite/config.toml", "[interface]\ncountdown = 1\n");
    let mut s = Seat::new(&command(&w, &[]));
    s.sees("Starting in 1");
    s.sees("Summary");
    s.types("q");
    assert_eq!(s.ends(), 0);
    let left = strip(&s.seen);
    assert!(left.contains("Done: 3 updates") && left.contains("Repositories 2 · AUR 1"), "{left}");
    assert!(s.seen.contains("\x1b[?1049l"), "the terminal is left as it was");
    assert_eq!((w.version("alpha").unwrap(), w.version("tool").unwrap()), ("2.0-1".into(), "2.0-1".into()));
}

#[test]
fn a_question_and_a_password_in_their_windows() {
    let w = system();
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n").write("password", "open sesame");
    let mut s = Seat::new(&command(&w, &["--now"]));
    s.sees("sudo needs your password");
    s.types("open sesame\r");
    s.sees("cannot be installed next to old-jack");
    // Up, from the safe answer to the other one.
    s.types("\x1b[A\r");
    s.sees("Summary");
    s.types("q");
    assert_eq!(s.ends(), 0);
    assert!(w.version("old-jack").is_none() && w.version("new-jack").is_some());
}

#[test]
fn quitting_from_the_preview_changes_nothing() {
    let w = system();
    let mut s = Seat::new(&command(&w, &[]));
    s.sees("any key stops it");
    s.types("q");
    assert_eq!(s.ends(), 0);
    assert_eq!(w.version("alpha").unwrap(), "1.0-1");
    assert!(!w.calls().contains("sudo"));
}

/// The one that matters: pacman is halfway and the window goes away.
#[test]
fn closing_the_terminal_does_not_cut_pacman_short() {
    for plain in [false, true] {
        let w = system();
        // Between one package and the next there is time to close the window.
        w.write("trouble", "touch \"$W/halfway\"; sleep 1\n");
        let mut s = Seat::new(&command(&w, if plain { &["--plain"] } else { &["--now"] }));
        let until = Instant::now() + Duration::from_secs(8);
        while !w.at("halfway").exists() {
            assert!(Instant::now() < until, "it did not start");
            std::thread::sleep(Duration::from_millis(20));
        }
        s.closes();
        s.ends();
        assert_eq!((w.version("alpha").unwrap(), w.version("beta").unwrap()), ("2.0-1".into(), "1.1-1".into()), "plain: {plain}");
        let r = &history::runs(&w.sys)[0];
        assert!(r.stopped && r.repos.len() == 2, "plain: {plain} {r:?}");
        assert_eq!(w.version("tool").unwrap(), "1.0-1", "nothing else is started");
    }
}

/// It stayed behind for ever, with a processor for itself.
#[test]
fn closing_the_terminal_ends_it_wherever_it_is() {
    let w = system();
    for (args, seen) in [(&["--dry-run"][..], "nothing is going to change"), (&["--now"], "Done: 3 updates")] {
        let mut s = Seat::new(&command(&w, args));
        s.sees(seen);
        s.closes();
        s.ends();
    }
}

#[test]
fn the_screen_is_a_whole_frame() {
    let w = system();
    let mut s = Seat::new(&command(&w, &["--dry-run"]));
    s.sees("nothing is going to change");
    s.types("q");
    assert_eq!(s.ends(), 0);
    assert!(strip(&s.seen).contains("3 updates · 2.0 MiB to download"), "{}", strip(&s.seen));
}
