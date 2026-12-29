//! Running a command in a terminal of its own.
//!
//! pacman and paru only show their progress and ask their questions to a terminal. This gives them
//! one, tells the story line by line, answers what is routine and passes on what is not.

use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{Winsize, tcsetwinsize};

use super::prompts::{self, Answer, Kind, Question};
use super::sudo::{MARK, Secret, Sudo};
use super::term::Term;
use super::{Event, Phase, Progress, Status};
use crate::config::Config;
use crate::sys::{Cmd, Out, Sys};
use crate::t;

/// Wide enough for pacman not to cut any name.
const SIZE: Winsize = Winsize { ws_row: 50, ws_col: 180, ws_xpixel: 0, ws_ypixel: 0 };
/// How long a line has to stand still before it is taken for a question.
const STILL: Duration = Duration::from_millis(60);

/// How a command in a terminal ended, and everything it printed.
#[derive(Debug, Default)]
pub struct Ended {
    pub code: i32,
    pub lines: Vec<String>,
}

impl Ended {
    pub fn ok(&self) -> bool {
        self.code == 0
    }
}

/// What every part of a run shares.
pub struct Ctx {
    pub sys: Sys,
    pub cfg: Config,
    pub sudo: Sudo,
    /// Finish the current phase and do no more.
    pub stop: Arc<AtomicBool>,
    /// There is a person to answer.
    pub attended: bool,
    /// What the person decided, or nobody did: for the report.
    pub notes: Vec<String>,
    /// The package that is coming and the one it takes the place of, as the user has seen: that
    /// conflict is no question.
    pub change: Option<(String, String)>,
    tx: Sender<Event>,
    /// Lines logged so far.
    lines: usize,
    file: Option<File>,
}

impl Ctx {
    pub fn new(sys: Sys, cfg: Config, tx: Sender<Event>, stop: Arc<AtomicBool>, attended: bool) -> Ctx {
        Ctx { sys, cfg, sudo: Sudo::default(), stop, attended, notes: vec![], change: None, tx, lines: 0, file: None }
    }

    pub fn log_to(&mut self, file: File) {
        self.file = Some(file);
    }

    /// The reader may be gone, for instance when the terminal is closed. The work goes on.
    pub fn emit(&self, e: Event) {
        let _ = self.tx.send(e);
    }

    pub fn phase(&self, p: Phase, s: Status) {
        self.emit(Event::Phase(p, s));
    }

    pub fn step(&self, text: String) {
        self.emit(Event::Step(text));
    }

    pub fn package(&self, p: Phase, name: &str, what: Progress) {
        self.emit(Event::Package(p, name.into(), what));
    }

    /// A line of ours in the log.
    pub fn say(&mut self, text: &str) {
        let line = format!("▸ {text}");
        self.write(&line);
        self.emit(Event::Log(self.lines, line));
        self.lines += 1;
    }

    fn write(&mut self, line: &str) {
        if let Some(f) = &mut self.file {
            let _ = writeln!(f, "{line}");
        }
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    pub fn root(&self, name: &str, args: &[&str]) -> Out {
        self.sudo.capture(&self.sys, name, args)
    }

    /// Makes sure sudo is going to work. False when it is not.
    pub fn unlock(&mut self) -> bool {
        if Sudo::is_free(&self.sys) {
            return true;
        }
        for retry in [false, true, true] {
            let Some(p) = self.ask_password(retry) else { return false };
            if Sudo::accepts(&self.sys, &p) {
                self.sudo.password = Some(Arc::new(p));
                return true;
            }
        }
        false
    }

    fn ask_password(&self, retry: bool) -> Option<Secret> {
        if !self.attended {
            return None;
        }
        let (tx, rx) = mpsc::channel();
        self.emit(Event::Password(retry, tx));
        rx.recv().ok().flatten()
    }

    /// The answer to a question: by itself when it is routine, from the person when it is not, and
    /// "no" when nobody answers in time.
    fn answer(&mut self, q: &Question, renames: &dyn Fn(&Sys, &Config, &str, &str) -> bool) -> Answer {
        if let Some(a) = q.routine() {
            return a;
        }
        if let Kind::Conflict { incoming, victim } = &q.kind
            && self.change.as_ref().is_some_and(|(new, old)| new == incoming && old == victim)
        {
            return Answer::Yes;
        }
        if let Kind::Conflict { incoming, victim } = &q.kind
            && renames(&self.sys, &self.cfg, incoming, victim)
        {
            self.notes
                .push(t!("{victim} was replaced by {incoming}, its new name", "{victim} se ha cambiado por {incoming}, su nombre nuevo"));
            return Answer::Yes;
        }
        if self.attended {
            let (tx, rx) = mpsc::channel();
            self.emit(Event::Ask(q.clone(), tx));
            if let Ok(a) = rx.recv_timeout(self.sys.patience) {
                return a;
            }
        }
        let a = q.alone();
        let text = &q.text;
        self.notes.push(match a {
            Answer::Option(n) => {
                let pick = q.options.get(n.wrapping_sub(1)).cloned().unwrap_or_else(|| n.to_string());
                t!(
                    "Nobody chose, so pacman's suggestion was taken: {pick}",
                    "Nadie ha elegido, así que se ha tomado lo que propone pacman: {pick}"
                )
            }
            _ => t!("Nobody answered, so it was a no: {text}", "Nadie ha contestado, así que se ha respondido que no: {text}"),
        });
        a
    }

    /// Runs a command in a terminal of its own. `on_line` gets every line as it changes.
    pub fn pty(&mut self, cmd: &Cmd, mut on_line: impl FnMut(&Ctx, &str)) -> Ended {
        let shown = std::iter::once(&cmd.program).chain(&cmd.args).map(|a| a.to_string_lossy()).collect::<Vec<_>>().join(" ");
        self.say(&shown);
        let (mut child, master) = match spawn(cmd) {
            Ok(x) => x,
            Err(e) => {
                self.say(&format!("{e}"));
                return Ended { code: -1, lines: vec![e.to_string()] };
            }
        };
        let master = File::from(master);
        let rx = read_all(&master);
        let mut term = Term::new();
        let base = self.lines;
        // The line already answered, so that a question is not answered twice.
        let mut answered = None;
        let mut passwords = 0;
        let mut status = None;
        let mut gone = Instant::now();
        loop {
            match rx.recv_timeout(STILL) {
                Ok(bytes) => {
                    term.feed(&bytes);
                    for l in term.left() {
                        if !l.contains(MARK) {
                            self.write(&tidy(&l));
                        }
                    }
                    for (n, l) in term.changes() {
                        if l.contains(MARK) {
                            continue;
                        }
                        on_line(self, &l);
                        self.emit(Event::Log(base + n, tidy(&l)));
                    }
                    self.lines = self.lines.max(base + term.len());
                    if status.is_some() {
                        gone = Instant::now();
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    // A daemon left behind, such as gpg-agent, can keep the terminal open for ever:
                    // once the command itself is gone, silence is the end.
                    if status.is_some() {
                        if gone.elapsed() > Duration::from_millis(200) {
                            break;
                        }
                        continue;
                    }
                    if let Ok(Some(s)) = child.try_wait() {
                        status = Some(s);
                        gone = Instant::now();
                        continue;
                    }
                    let (row, line) = term.cursor();
                    if answered == Some(row) {
                        continue;
                    }
                    if line.contains(MARK) {
                        answered = Some(row);
                        passwords += 1;
                        // Already checked, so it being refused means something else is wrong: an
                        // empty line lets sudo give up by itself.
                        let known = self.sudo.password.clone().filter(|_| passwords < 50);
                        let line = known.map(|p| p.line()).unwrap_or_else(|| Secret::new("\n".into()));
                        let _ = (&master).write_all(line.bytes());
                    } else if let Some(q) = prompts::read(&line, &term.above(30)) {
                        let a = self.answer(&q, &super::pacman::is_rename);
                        answered = Some(row);
                        let _ = (&master).write_all(a.keys().as_bytes());
                    }
                }
            }
        }
        for l in term.rest().iter().filter(|l| !l.contains(MARK)) {
            self.write(&tidy(l));
        }
        let (_, last) = term.cursor();
        self.lines = self.lines.max(base + term.len()) - usize::from(last.is_empty());
        let code = status.or_else(|| child.wait().ok()).and_then(|s| s.code()).unwrap_or(-1);
        Ended { code, lines: term.all() }
    }
}

pub fn spawn(cmd: &Cmd) -> std::io::Result<(Child, OwnedFd)> {
    let master = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC)?;
    grantpt(&master)?;
    unlockpt(&master)?;
    let name = ptsname(&master, Vec::new())?;
    let slave = File::options().read(true).write(true).open(name.to_str().map_err(std::io::Error::other)?)?;
    tcsetwinsize(&slave, SIZE)?;
    let mut c = cmd.std();
    c.env("TERM", "xterm-256color").env("SUDO_PROMPT", MARK).env_remove("COLUMNS").env_remove("LINES");
    c.stdin(Stdio::from(slave.try_clone()?)).stdout(Stdio::from(slave.try_clone()?)).stderr(Stdio::from(slave));
    // SAFETY: both calls are plain system calls, allowed between fork and exec.
    unsafe {
        c.pre_exec(|| {
            rustix::process::setsid()?;
            rustix::process::ioctl_tiocsctty(rustix::stdio::stdin())?;
            Ok(())
        });
    }
    Ok((c.spawn()?, master))
}

fn read_all(master: &File) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Ok(mut from) = master.try_clone() {
        std::thread::spawn(move || {
            let mut buf = [0; 16384];
            // The end comes as an error when the last user of the terminal closes it.
            while let Ok(n @ 1..) = from.read(&mut buf) {
                if tx.send(buf[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    rx
}

/// A progress line without its bar: the percentage already says it, and the interface draws its
/// own.
pub fn tidy(line: &str) -> String {
    let line = line.trim_end();
    if !line.ends_with('%') {
        return line.to_string();
    }
    match (line.rfind('['), line.rfind(']')) {
        (Some(a), Some(b)) if a < b => {
            let text = format!("{} {}", &line[..a], &line[b + 1..]);
            let lead = if text.starts_with(' ') { " " } else { "" };
            lead.to_string() + &text.split_whitespace().collect::<Vec<_>>().join(" ")
        }
        _ => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(attended: bool) -> (Ctx, Receiver<Event>) {
        let (tx, rx) = mpsc::channel();
        let sys = Sys { patience: Duration::from_millis(300), ..Sys::real() };
        (Ctx::new(sys, Config::default(), tx, Arc::default(), attended), rx)
    }

    fn sh(c: &Ctx, script: &str) -> Cmd {
        c.sys.cmd("sh").args(["-c", script])
    }

    #[test]
    fn runs_in_a_real_terminal_and_reports_the_end() {
        let (mut c, _rx) = ctx(false);
        let cmd = sh(&c, "test -t 0 && test -t 1 && stty size && exit 7");
        let e = c.pty(&cmd, |_, _| {});
        assert_eq!((e.code, e.lines[0].as_str()), (7, "50 180"));
        let missing = c.sys.cmd("no-such-command-ul");
        assert_eq!(c.pty(&missing, |_, _| {}).code, -1);
    }

    #[test]
    fn answers_what_is_routine_and_asks_the_rest() {
        let (mut c, rx) = ctx(true);
        let cmd = sh(
            &c,
            "printf ':: Proceed with installation? [Y/n] '; read a; printf ':: x-1-1 and y-1-1 are in conflict. Remove y? [y/N] '; read b; echo \"$a$b\"",
        );
        let person = std::thread::spawn(move || {
            for e in rx {
                if let Event::Ask(q, reply) = e {
                    assert_eq!(q.kind, Kind::Conflict { incoming: "x".into(), victim: "y".into() });
                    reply.send(Answer::Yes).unwrap();
                    return;
                }
            }
            panic!("nobody was asked");
        });
        assert!(c.pty(&cmd, |_, _| {}).lines.contains(&"yy".to_string()));
        person.join().unwrap();
        assert!(c.notes.is_empty());
    }

    #[test]
    fn silence_is_a_no() {
        for attended in [false, true] {
            let (mut c, _rx) = ctx(attended);
            let cmd = sh(&c, "printf ':: Import PGP key X? [Y/n] '; read a; echo \"<$a>\"");
            assert!(c.pty(&cmd, |_, _| {}).lines.contains(&"<n>".to_string()));
            assert_eq!(c.notes.len(), 1);
        }
    }

    #[test]
    fn hands_over_the_password_without_logging_it() {
        let (mut c, rx) = ctx(false);
        c.sudo.password = Some(Arc::new(Secret::new("hunter2".into())));
        let cmd = sh(&c, "stty -echo; printf '%s' \"$SUDO_PROMPT\"; read p; stty echo; echo; test \"$p\" = hunter2 && echo in");
        assert!(c.pty(&cmd, |_, _| {}).ok());
        drop(c);
        let log: Vec<String> = rx.iter().filter_map(|e| if let Event::Log(_, l) = e { Some(l) } else { None }).collect();
        assert!(log.contains(&"in".to_string()));
        // The first line is the command itself, which here spells out what it expects.
        assert!(!log[1..].iter().any(|l| l.contains("hunter2") || l.contains(MARK)), "{log:?}");
    }

    /// gpg-agent and others stay behind with the terminal open.
    #[test]
    fn does_not_wait_for_what_a_command_leaves_running() {
        let (mut c, _rx) = ctx(false);
        let cmd = sh(&c, "trap '' HUP; sleep 5 & echo done; exit 0");
        let start = Instant::now();
        assert!(c.pty(&cmd, |_, _| {}).ok());
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn progress_lines_lose_their_bar() {
        assert_eq!(tidy(" one-1-1-any     310,0   B  0,00   B/s 00:00 [----C o  o ] 100%"), " one-1-1-any 310,0 B 0,00 B/s 00:00 100%");
        assert_eq!(tidy("(2/5) upgrading alpha     [###---]  40%"), "(2/5) upgrading alpha 40%");
        assert_eq!(tidy("arr[1] = 3  "), "arr[1] = 3");
    }
}
