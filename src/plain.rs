//! The same story without the interface: for a pipe, a log, a timer, or whoever asks for it.

use std::io::{BufRead, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ratatui::style::{Color, Modifier};
use ratatui::text::{Line, Span};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr};

use crate::config::Config;
use crate::engine::prompts::{Answer, Question};
use crate::engine::sudo::Secret;
use crate::engine::{Check, Event, Phase, Preview, Progress, Status, check, run};
use crate::i18n::{self, count, size};
use crate::sys::Sys;
use crate::t;
use crate::tui::theme::{self, ACCENT, CYAN, LAVENDER, MUTED, PINK, PINK_HI, TEXT};
use crate::tui::views::summary;
use crate::tui::{
    self,
    pieces::{self, versions},
};

/// Writes styled lines, with colour or without it. A reader that has gone is not a problem.
pub struct Paper {
    pub color: bool,
    pub width: usize,
}

impl Paper {
    pub fn new(cfg: &Config) -> Paper {
        let terminal = std::io::stdout().is_terminal();
        let width = crossterm::terminal::size().map_or(100, |s| s.0 as usize);
        Paper { color: terminal && cfg.interface.color, width: if terminal { width.clamp(40, 120) } else { 100 } }
    }

    pub fn line(&self, l: &Line) {
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", ansi(l, self.color)).and_then(|()| out.flush());
    }

    fn spans(&self, s: Vec<Span<'static>>) {
        self.line(&Line::from(s));
    }

    fn point(&self, color: Color, text: String) {
        self.spans(vec![pieces::t("● ", color), pieces::t(text, TEXT)]);
    }
}

pub fn ansi(l: &Line, color: bool) -> String {
    let mut s = String::new();
    for span in &l.spans {
        let codes: Vec<String> = match span.style.fg {
            _ if !color => vec![],
            Some(Color::Rgb(r, g, b)) => vec![format!("38;2;{r};{g};{b}")],
            _ => vec![],
        }
        .into_iter()
        .chain((color && span.style.add_modifier.contains(Modifier::BOLD)).then(|| "1".into()))
        .collect();
        if codes.is_empty() {
            s += &span.content;
        } else {
            s += &format!("\x1b[{}m{}\x1b[0m", codes.join(";"), span.content);
        }
    }
    s.trim_end().to_string()
}

/// Looks at the system and says what an update would do.
fn look(sys: &Sys, cfg: &Config, retry: bool, notices: &[String], paper: &Paper) -> Preview {
    let (tx, _) = mpsc::channel();
    let mut p = check::all(sys, cfg, retry, &tx);
    p.notices.splice(0..0, notices.iter().cloned());
    preview(&p, paper);
    p
}

fn preview(p: &Preview, paper: &Paper) {
    paper.spans(pieces::wordmark().into_iter().take(2).chain([pieces::t(format!(" v{}", env!("CARGO_PKG_VERSION")), MUTED)]).collect());
    p.locked.iter().for_each(|w| paper.point(PINK, w.clone()));
    p.unread_news().for_each(|n| paper.point(PINK_HI, t!("Unread news: {} {}", "Noticia sin leer: {} {}", n.title, n.link)));
    p.problems.iter().for_each(|(c, why)| paper.point(PINK, t!("Not checked, {}: {why}", "Sin comprobar, {}: {why}", c.name())));
    p.notices.iter().for_each(|n| paper.point(ACCENT, n.clone()));
    for phase in &p.phases {
        let items = p.items(*phase);
        if items.is_empty() {
            continue;
        }
        paper.spans(vec![]);
        paper.spans(vec![pieces::b(format!("{} ({})", phase.name(), items.len()), LAVENDER)]);
        let w = items.iter().map(|i| i.name.chars().count()).max().unwrap_or(0).min(40);
        for i in items {
            let mut l = vec![
                pieces::t(if i.selected { "● " } else { "○ " }, if i.selected { ACCENT } else { PINK }),
                pieces::t(pieces::fit(&i.name, w + 2), TEXT),
            ];
            l.extend(versions(&i.old, &i.new, 60));
            if let Some(n) = i.size {
                l.push(pieces::t(format!("  {}", size(n)), MUTED));
            }
            paper.spans(l);
            for why in i.hold.iter().chain(&i.note) {
                paper.spans(vec![pieces::t(format!("  {why}"), PINK_HI)]);
            }
        }
    }
    if p.phases.contains(&Phase::Cleanup) && (!p.orphans.is_empty() || p.waste.cache > 0 || p.waste.user.iter().any(|w| w.1 > 0)) {
        paper.spans(vec![]);
        paper.spans(vec![pieces::b(Phase::Cleanup.name(), LAVENDER)]);
        for o in &p.orphans {
            paper.spans(vec![
                pieces::t(if o.selected { "● " } else { "○ " }, ACCENT),
                pieces::t(t!("orphan {} {}  {}", "huérfano {} {}  {}", o.name, o.version, size(o.size)), TEXT),
            ]);
        }
        let waste = std::iter::once((t!("pacman's cache", "caché de pacman"), p.waste.cache)).chain(p.waste.user.iter().cloned());
        for (name, n) in waste.filter(|w| w.1 > 0) {
            paper.spans(vec![pieces::t("● ", ACCENT), pieces::t(format!("{name}  {}", size(n)), TEXT)]);
        }
    }
    paper.spans(vec![]);
    paper.spans(vec![pieces::t("● ", CYAN), pieces::b(plan(p), TEXT)]);
}

/// "21 updates · 345 MiB to download"
pub fn plan(p: &Preview) -> String {
    let waiting = Phase::ALL.iter().any(|x| !p.items(*x).is_empty());
    let mut parts = vec![match p.updates() {
        0 if waiting => t!("nothing is ticked", "no hay nada marcado"),
        0 => t!("everything is up to date", "todo está al día"),
        n => count(n, &t!("update", "actualización"), &t!("updates", "actualizaciones")),
    }];
    if p.download() > 0 {
        parts.push(t!("{} to download", "{} por descargar", size(p.download())));
    }
    parts.join(" · ")
}

/// `--dry-run`: 1 when something could not be checked.
pub fn dry_run(sys: &Sys, cfg: &Config, retry: bool, notices: &[String]) -> u8 {
    let paper = Paper::new(cfg);
    let p = look(sys, cfg, retry, notices, &paper);
    if !p.pacnew.is_empty() {
        paper.point(PINK_HI, summary::to_review(p.pacnew.len()));
    }
    u8::from(p.problems.iter().any(|(c, _)| matches!(c, Check::Repos | Check::Aur | Check::Flatpak | Check::Firmware)))
}

/// A whole run, told line by line. Without a terminal there is nobody to ask.
pub fn update(sys: &Sys, cfg: &Config, retry: bool, services: bool, notices: &[String]) -> u8 {
    let paper = Paper::new(cfg);
    let p = look(sys, cfg, retry, notices, &paper);
    if p.locked.is_some() {
        return 2;
    }
    // From here on, a signal means "stop when this phase ends": pacman is never cut short.
    let stop = Arc::new(AtomicBool::new(false));
    for s in [signal_hook::consts::SIGINT, signal_hook::consts::SIGTERM, signal_hook::consts::SIGHUP] {
        let _ = signal_hook::flag::register(s, stop.clone());
    }
    let attended = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let (tx, rx) = mpsc::channel();
    let engine = {
        let (sys, cfg, p, stop, lang) = (sys.clone(), cfg.clone(), p.clone(), stop.clone(), i18n::lang());
        std::thread::spawn(move || {
            i18n::set_here(lang);
            run::all(sys, cfg, &p, services, tx, stop, attended)
        })
    };
    let mut told = false;
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(e) => tell(&paper, e, sys.patience),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        if stop.load(Ordering::Relaxed) && !told {
            told = true;
            paper.point(PINK_HI, t!("It will stop when this phase ends", "Parará cuando acabe esta fase"));
        }
    }
    match engine.join() {
        Ok(Some(r)) => {
            paper.spans(vec![]);
            summary::lines(sys, &r, paper.width).iter().for_each(|l| paper.line(l));
            u8::from(!r.ok())
        }
        Ok(None) => 2,
        Err(_) => 1,
    }
}

fn tell(paper: &Paper, e: Event, patience: Duration) {
    match e {
        Event::Phase(p, Status::Running) => {
            paper.spans(vec![]);
            paper.spans(vec![pieces::t("▸ ", PINK), pieces::b(p.name(), LAVENDER)]);
        }
        Event::Phase(p, Status::Failed(why)) => paper.point(PINK, format!("{}: {why}", p.name())),
        Event::Phase(p, Status::Skipped(why)) => paper.point(MUTED, t!("{}: not done, {why}", "{}: sin hacer, {why}", p.name())),
        Event::Step(s) => paper.spans(vec![pieces::t(format!("  {s}"), MUTED)]),
        Event::Package(_, name, Progress::Done) => paper.spans(vec![pieces::t("  ● ", CYAN), pieces::t(name, TEXT)]),
        Event::Package(_, name, Progress::Failed(why) | Progress::Held(why)) => {
            paper.spans(vec![pieces::t("  ● ", PINK), pieces::t(format!("{name}: {why}"), TEXT)])
        }
        Event::Notice(s) => paper.point(ACCENT, s),
        Event::Refused(why) => paper.point(PINK, why),
        Event::Password(retry, reply) => {
            let _ = reply.send(password(retry));
        }
        Event::Ask(q, reply) => {
            let _ = reply.send(ask(paper, &q, patience));
        }
        _ => {}
    }
}

fn ask(paper: &Paper, q: &Question, patience: Duration) -> Answer {
    let numbered = !q.options.is_empty();
    paper.spans(vec![]);
    paper.spans(vec![pieces::t("● ", PINK), pieces::b(q.title(), PINK_HI)]);
    paper.spans(vec![pieces::t(format!("  {}", q.text), MUTED)]);
    let (yes, no) = q.choices();
    let options = if numbered { q.options.clone() } else { vec![yes, no] };
    options.iter().enumerate().for_each(|(i, o)| paper.spans(vec![pieces::t(format!("  {} ", i + 1), CYAN), pieces::t(o.clone(), TEXT)]));
    let until = Instant::now() + patience;
    loop {
        let _ = write!(std::io::stdout(), "› ").and_then(|()| std::io::stdout().flush());
        // Waits with a limit: the engine will not wait for ever either.
        let left = until.saturating_duration_since(Instant::now());
        let wait = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: 0 };
        let stdin = std::io::stdin();
        match poll(&mut [PollFd::new(&stdin, PollFlags::IN)], Some(&wait)) {
            Ok(0) | Err(_) => return q.alone(),
            Ok(_) => {}
        }
        let mut line = String::new();
        if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
            return q.alone();
        }
        match line.trim().parse::<usize>() {
            Ok(n) if (1..=options.len()).contains(&n) => {
                return match (numbered, n) {
                    (true, n) => Answer::Option(n),
                    (false, 1) => Answer::Yes,
                    _ => Answer::No,
                };
            }
            _ => {}
        }
    }
}

/// Reads the password with the echo off, and leaves the terminal as it was.
fn password(retry: bool) -> Option<Secret> {
    let stdin = std::io::stdin();
    let before = tcgetattr(&stdin).ok()?;
    if retry {
        let _ = writeln!(std::io::stderr(), "{}", t!("That was not it.", "No es esa."));
    }
    let _ = write!(std::io::stderr(), "{} ", t!("sudo needs your password:", "sudo necesita tu contraseña:"));
    let mut quiet = before.clone();
    quiet.local_modes.remove(LocalModes::ECHO);
    tcsetattr(&stdin, OptionalActions::Now, &quiet).ok()?;
    let mut line = String::with_capacity(256);
    let read = stdin.lock().read_line(&mut line);
    let _ = tcsetattr(&stdin, OptionalActions::Now, &before);
    let _ = writeln!(std::io::stderr());
    match read {
        Ok(n) if n > 0 => {
            line.truncate(line.trim_end_matches(['\n', '\r']).len());
            Some(Secret::new(line))
        }
        _ => None,
    }
}

/// What stays in the terminal when the interface closes: how the run went or, after looking and
/// nothing else, what there is to do.
pub fn farewell(sys: &Sys, cfg: &Config, end: &tui::Ended) {
    let paper = Paper::new(cfg);
    theme::set_clock(0);
    if let Some(r) = &end.report {
        summary::short(sys, r, paper.width).iter().for_each(|l| paper.line(l));
    } else if let Some(p) = &end.preview {
        paper.point(ACCENT, plan(p));
    }
}
