//! The state of the interface, and what each key does with it.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

use crate::config::Config;
use crate::engine::localdb::{self, Entry};
use crate::engine::prompts::{Answer, Question};
use crate::engine::sudo::{Secret, Sudo};
use crate::engine::{Check, Event, Phase, Preview, Progress, Report, Status, check, news, pacnew, run};
use crate::sys::{Cmd, Sys};
use crate::{history, i18n, t};

/// What was asked for on the command line.
#[derive(Clone, Debug, Default)]
pub struct Options {
    pub dry: bool,
    /// Start without the countdown.
    pub now: bool,
    pub retry: bool,
    pub no_services: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Update,
    Pacnew,
    News,
    History,
}

impl View {
    pub const ALL: [View; 4] = [View::Update, View::Pacnew, View::News, View::History];

    pub fn name(self) -> String {
        match self {
            View::Update => t!("Update", "Actualizar"),
            View::Pacnew => ".pacnew".into(),
            View::News => t!("News", "Noticias"),
            View::History => t!("History", "Historial"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Checking,
    Preview,
    Running,
    Done,
}

/// What a `.pacnew` file can come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Keep,
    Replace,
    Edit,
}

pub enum Reply {
    /// The run is waiting for it.
    Run(Sender<Option<Secret>>),
    /// To do this with the chosen `.pacnew` file.
    Pacnew(Act),
}

pub enum Window {
    None,
    Help,
    Ask {
        question: Question,
        reply: Sender<Answer>,
        at: usize,
        until: f64,
    },
    Password {
        retry: bool,
        typed: String,
        reply: Reply,
    },
    /// sudo is looking at the password.
    Trying,
    /// Leave in the middle of a run.
    Leave {
        at: usize,
    },
    Confirm {
        act: Act,
        at: usize,
    },
    Told(String),
}

/// What a click on a place does.
#[derive(Clone, Copy, Debug)]
pub enum Hit {
    View(View),
    Phase(usize),
    Row(usize),
}

#[derive(Default)]
pub struct Log {
    pub first: usize,
    pub rows: VecDeque<String>,
}

impl Log {
    const KEEP: usize = 5000;

    fn set(&mut self, row: usize, text: String) {
        while self.first + self.rows.len() <= row {
            self.rows.push_back(String::new());
        }
        while self.rows.len() > Log::KEEP {
            self.rows.pop_front();
            self.first += 1;
        }
        if let Some(r) = row.checked_sub(self.first).and_then(|i| self.rows.get_mut(i)) {
            *r = text;
        }
    }
}

/// A run in progress.
#[derive(Default)]
pub struct Live {
    pub status: HashMap<Phase, Status>,
    pub step: String,
    pub advance: f64,
    pub packages: HashMap<(Phase, String), Progress>,
    pub started: f64,
    pub phase_started: f64,
    pub took: HashMap<Phase, f64>,
}

#[derive(Default)]
pub struct Pacnew {
    pub at: usize,
    pub first: usize,
    pub scroll: usize,
    /// The differences of the file they belong to.
    pub diff: Option<(PathBuf, Result<Vec<pacnew::Line>, String>)>,
}

#[derive(Default)]
pub struct Past {
    pub runs: Vec<Report>,
    pub at: usize,
    pub first: usize,
    pub scroll: usize,
    /// What is being looked for. None while looking at the runs.
    pub search: Option<String>,
    pub typing: bool,
    /// pacman's whole log, read once when a search starts.
    entries: Vec<Entry>,
    pub found: Vec<Entry>,
}

pub struct App {
    pub sys: Sys,
    pub cfg: Config,
    pub opts: Options,
    pub distro: String,
    /// Seconds since the program started.
    pub time: f64,
    pub view: View,
    pub stage: Stage,
    pub window: Window,
    pub checks: Vec<(Check, Option<Result<String, String>>)>,
    pub preview: Preview,
    /// When it starts by itself.
    pub countdown: Option<f64>,
    /// A key has been pressed.
    pub touched: bool,
    /// The packages are being moved through, and not the phases.
    pub on_items: bool,
    pub phase_at: usize,
    pub item_at: usize,
    pub item_first: usize,
    /// The phases are in a strip and not in a column: the arrows go from one to the next.
    pub narrow: bool,
    /// The phase shown is the one running.
    pub follow: bool,
    pub live: Live,
    pub log: Log,
    pub log_open: bool,
    /// Rows up from the end. Zero follows it.
    pub log_up: usize,
    pub report: Option<Report>,
    pub scroll: usize,
    pub pacnew: Pacnew,
    pub news_at: usize,
    pub news_scroll: usize,
    pub past: Past,
    pub message: Option<(String, bool, f64)>,
    pub phrase: &'static str,
    /// Notices from reading the configuration.
    pub notices: Vec<String>,
    pub zones: Vec<(Rect, Hit)>,
    /// A command that needs the whole terminal, such as an editor.
    pub outside: Option<Cmd>,
    pub quit: bool,
    pub code: u8,
    sudo: Sudo,
    pub stop: Arc<AtomicBool>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    pub engine: Option<JoinHandle<Option<Report>>>,
    /// The engine is at work: until it is done, the program cannot end.
    pub working: Arc<AtomicBool>,
}

/// Says that the engine is done, also when it breaks.
struct Working(Arc<AtomicBool>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

impl App {
    pub fn new(sys: Sys, cfg: Config, opts: Options, notices: Vec<String>) -> App {
        let (tx, rx) = mpsc::channel();
        let seed = chrono::Local::now().timestamp_millis() as u64;
        App {
            distro: distro(&sys),
            checks: check::wanted(&sys, &cfg).into_iter().map(|c| (c, None)).collect(),
            sys,
            cfg,
            opts,
            time: 0.0,
            view: View::Update,
            stage: Stage::Checking,
            window: Window::None,
            preview: Preview::default(),
            countdown: None,
            touched: false,
            on_items: true,
            phase_at: 0,
            item_at: 0,
            item_first: 0,
            narrow: false,
            follow: true,
            live: Live::default(),
            log: Log::default(),
            log_open: false,
            log_up: 0,
            report: None,
            scroll: 0,
            pacnew: Pacnew::default(),
            news_at: 0,
            news_scroll: 0,
            past: Past::default(),
            message: None,
            phrase: crate::phrases::pick(super::theme::noise(seed)),
            notices,
            zones: vec![],
            outside: None,
            quit: false,
            code: 0,
            sudo: Sudo::default(),
            stop: Arc::default(),
            tx,
            rx,
            engine: None,
            working: Arc::default(),
        }
    }

    /// Where the engine tells what happens.
    pub fn sender(&self) -> Sender<Event> {
        self.tx.clone()
    }

    /// Starts looking at the system.
    pub fn look(&mut self) {
        self.stage = Stage::Checking;
        self.view = View::Update;
        self.checks = check::wanted(&self.sys, &self.cfg).into_iter().map(|c| (c, None)).collect();
        let (sys, cfg, retry, tx, lang) = (self.sys.clone(), self.cfg.clone(), self.opts.retry, self.tx.clone(), i18n::lang());
        std::thread::spawn(move || {
            i18n::set_here(lang);
            let p = check::all(&sys, &cfg, retry, &tx);
            let _ = tx.send(Event::Ready(Box::new(p)));
        });
    }

    /// Starts the update.
    pub fn start(&mut self) {
        self.countdown = None;
        if self.opts.dry {
            self.say(t!("This is only a preview: nothing will be changed", "Esto es solo una vista previa: no se cambia nada"), true);
            return;
        }
        if let Some(why) = self.preview.locked.clone() {
            self.window = Window::Told(why);
            return;
        }
        self.stage = Stage::Running;
        self.view = View::Update;
        self.follow = true;
        self.phase_at = 0;
        (self.item_at, self.item_first) = (0, 0);
        self.live = Live { started: self.time, phase_started: self.time, ..Live::default() };
        self.log = Log::default();
        self.log_up = 0;
        self.stop.store(false, Ordering::Relaxed);
        let (sys, cfg, preview, services) = (self.sys.clone(), self.cfg.clone(), self.preview.clone(), !self.opts.no_services);
        let (tx, stop, lang) = (self.tx.clone(), self.stop.clone(), i18n::lang());
        self.working.store(true, Ordering::Relaxed);
        let working = Working(self.working.clone());
        self.engine = Some(std::thread::spawn(move || {
            let _working = working;
            i18n::set_here(lang);
            run::all(sys, cfg, &preview, services, tx, stop, true)
        }));
    }

    pub fn say(&mut self, text: String, bad: bool) {
        self.message = Some((text, bad, self.time + 4.0));
    }

    /// Asks the run to end after the current phase.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn stopping(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    // ── Time and events ────────────────────────────────────────────────────

    pub fn tick(&mut self, time: f64) {
        self.time = time;
        let ended = self.engine.as_ref().is_some_and(JoinHandle::is_finished);
        while let Ok(e) = self.rx.try_recv() {
            self.event(e);
        }
        if ended && self.stage == Stage::Running {
            // It said nothing before ending: the thread broke.
            self.engine = None;
            self.stage = Stage::Preview;
            self.code = 1;
            let why = std::mem::take(&mut *super::BROKEN.lock().unwrap_or_else(|e| e.into_inner()));
            self.window = Window::Told(t!(
                "updateLITE broke in the middle, and this is a bug. What pacman was doing may be halfway: look at the log before trying again. {why}",
                "updateLITE se ha roto a medias, y es un error suyo. Lo que hacía pacman puede haber quedado a medias: mira el registro antes de volver a probar. {why}"
            ));
        }
        if self.message.as_ref().is_some_and(|m| m.2 < time) {
            self.message = None;
        }
        // The engine has already taken the silence for a no.
        if matches!(&self.window, Window::Ask { until, .. } if *until < time) {
            self.window = Window::None;
        }
        if self.countdown.is_some_and(|at| at <= time) {
            self.start();
        }
    }

    pub fn event(&mut self, e: Event) {
        match e {
            Event::Checking(_) => {}
            Event::Checked(c, how) => {
                if let Some(x) = self.checks.iter_mut().find(|x| x.0 == c) {
                    x.1 = Some(how);
                }
            }
            Event::Ready(p) => self.ready(*p),
            Event::Phase(p, s) => {
                if matches!(self.window, Window::Trying) {
                    self.window = Window::None;
                }
                if s == Status::Running {
                    self.live.phase_started = self.time;
                    self.live.advance = 0.0;
                    self.live.step.clear();
                    if self.follow {
                        self.phase_at = self.preview.phases.iter().position(|x| *x == p).unwrap_or(0);
                        (self.item_at, self.item_first) = (0, 0);
                    }
                } else {
                    self.live.took.insert(p, self.time - self.live.phase_started);
                }
                self.live.status.insert(p, s);
            }
            Event::Step(s) => self.live.step = s,
            // It never goes back: pacman counts again from zero in each part.
            Event::Advance(f) => self.live.advance = self.live.advance.max(f),
            Event::Package(p, name, how) => {
                self.live.packages.insert((p, name), how);
            }
            Event::Extra(p, items) => {
                if let Some(list) = self.preview.items_mut(p) {
                    for i in items {
                        if !list.iter().any(|x| x.name == i.name) {
                            list.push(i);
                        }
                    }
                }
            }
            Event::Log(row, text) => self.log.set(row, text),
            Event::Notice(s) => self.say(s, false),
            Event::Ask(question, reply) => {
                let at = if matches!(question.default, Answer::Option(_)) { 0 } else { 1 };
                let until = self.time + self.sys.patience.as_secs_f64();
                self.window = Window::Ask { question, reply, at, until };
            }
            Event::Password(retry, reply) => {
                self.window = Window::Password { retry, typed: String::with_capacity(256), reply: Reply::Run(reply) }
            }
            Event::Refused(why) => {
                self.stage = Stage::Preview;
                self.code = 2;
                self.window = Window::Told(why);
            }
            Event::Finished(r) => {
                self.stage = Stage::Done;
                self.code = u8::from(!r.ok());
                self.scroll = 0;
                self.log_open = false;
                self.preview.pacnew = pacnew::pending(&self.sys).unwrap_or_default();
                self.pacnew = Pacnew::default();
                if matches!(self.window, Window::Leave { .. }) {
                    self.window = Window::None;
                }
                self.report = Some(*r);
            }
        }
    }

    fn ready(&mut self, p: Preview) {
        self.preview = p;
        let notices = std::mem::take(&mut self.notices);
        self.preview.notices.splice(0..0, notices);
        self.stage = Stage::Preview;
        self.phase_at = self.preview.phases.iter().position(|p| !self.preview.items(*p).is_empty()).unwrap_or(0);
        (self.item_at, self.item_first, self.on_items) = (0, 0, true);
        // Whoever has pressed a key is there to press Enter: only the first look, and untouched,
        // leads to an update by itself.
        if std::mem::take(&mut self.opts.now) && !self.opts.dry {
            self.start();
        } else if self.why_wait().is_none() && !self.touched {
            self.countdown = Some(self.time + f64::from(self.cfg.interface.countdown));
        }
    }

    /// Why the countdown does not start by itself.
    pub fn why_wait(&self) -> Option<String> {
        let p = &self.preview;
        if self.opts.dry || self.cfg.interface.countdown == 0 {
            return Some(String::new());
        }
        if p.locked.is_some() {
            return Some(t!("pacman is locked", "pacman está bloqueado"));
        }
        if p.unread_news().next().is_some() {
            return Some(t!("there is unread news", "hay noticias sin leer"));
        }
        if p.problems.iter().any(|(c, _)| *c == Check::Repos) {
            return Some(t!("the repositories could not be checked", "no se pudieron consultar los repositorios"));
        }
        None
    }

    // ── What is shown ──────────────────────────────────────────────────────

    pub fn phase(&self) -> Phase {
        self.preview.phases.get(self.phase_at).copied().unwrap_or(Phase::Checks)
    }

    /// Rows that can be chosen in the current phase.
    pub fn rows(&self) -> usize {
        match self.phase() {
            Phase::Cleanup => self.preview.orphans.len(),
            p => self.preview.items(p).len(),
        }
    }

    /// The whole run, from 0 to 1. Each phase counts by what it usually takes.
    pub fn advance(&self) -> f64 {
        let weight = |p: &Phase| match p {
            _ if self.preview.off.contains(p) => 0.0,
            Phase::Repos | Phase::Aur | Phase::Flatpak | Phase::Firmware if self.preview.chosen(*p).next().is_none() => 0.3,
            Phase::Repos => 6.0,
            Phase::Aur => 2.0 + 2.0 * self.preview.chosen(*p).count() as f64,
            Phase::Flatpak | Phase::Firmware => 2.0,
            Phase::Cleanup => 1.0,
            Phase::Checks => 0.4,
        };
        let total: f64 = self.preview.phases.iter().map(weight).sum();
        let done = |p: &Phase| match self.live.status.get(p) {
            None | Some(Status::Waiting) => 0.0,
            Some(Status::Running) => self.live.advance.clamp(0.0, 1.0),
            Some(_) => 1.0,
        };
        let sum: f64 = self.preview.phases.iter().map(|p| weight(p) * done(p)).sum();
        if total > 0.0 { sum / total } else { 0.0 }
    }

    /// Something is compiling, and the interface should leave it the processor.
    pub fn is_busy(&self) -> bool {
        self.stage == Stage::Running && self.live.status.get(&Phase::Aur) == Some(&Status::Running)
    }

    // ── Keys ───────────────────────────────────────────────────────────────

    pub fn key(&mut self, k: KeyEvent) {
        let ctrl_c = k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL);
        self.countdown = None;
        self.touched = true;
        match std::mem::replace(&mut self.window, Window::None) {
            Window::None => {}
            w => {
                self.window_key(w, k.code, ctrl_c);
                return;
            }
        }
        if self.past.typing && self.view == View::History && !ctrl_c {
            self.type_search(k.code);
            return;
        }
        match k.code {
            _ if ctrl_c => self.leave(),
            KeyCode::Char('q') => self.leave(),
            KeyCode::Char('?') | KeyCode::F(1) => self.window = Window::Help,
            _ if self.stage == Stage::Checking => {}
            KeyCode::Char(c @ '1'..='4') => self.go(View::ALL[c as usize - '1' as usize]),
            KeyCode::Tab => self.turn(1),
            KeyCode::BackTab => self.turn(3),
            code => match self.view {
                View::Update => self.update_key(code),
                View::Pacnew => self.pacnew_key(code),
                View::News => self.news_key(code),
                View::History => self.history_key(code),
            },
        }
    }

    fn turn(&mut self, by: usize) {
        let at = View::ALL.iter().position(|v| *v == self.view).unwrap_or(0);
        self.go(View::ALL[(at + by) % 4]);
    }

    pub fn go(&mut self, v: View) {
        self.countdown = None;
        // What has been seen stops being new once it is left.
        if self.view == View::News && v != View::News {
            self.preview.news.iter_mut().for_each(|n| n.fresh = false);
        }
        self.view = v;
        match v {
            View::Update => {}
            View::Pacnew => self.compare(),
            View::News => {
                news::mark_read(&self.sys, &self.preview.news);
                self.news_scroll = 0;
            }
            View::History => {
                if self.past.runs.is_empty() || self.stage == Stage::Done {
                    self.past.runs = history::runs(&self.sys);
                }
            }
        }
    }

    fn leave(&mut self) {
        if self.stage == Stage::Running {
            self.window = Window::Leave { at: 1 };
        } else {
            self.quit = true;
        }
    }

    fn update_key(&mut self, code: KeyCode) {
        if self.log_open {
            let page = 15;
            match code {
                KeyCode::Up | KeyCode::Char('k') => self.log_up += 1,
                KeyCode::Down | KeyCode::Char('j') => self.log_up = self.log_up.saturating_sub(1),
                KeyCode::PageUp => self.log_up += page,
                KeyCode::PageDown => self.log_up = self.log_up.saturating_sub(page),
                KeyCode::Home | KeyCode::Char('g') => self.log_up = self.log.rows.len(),
                KeyCode::End | KeyCode::Char('G') => self.log_up = 0,
                KeyCode::Char('l') | KeyCode::Esc => self.log_open = false,
                _ => {}
            }
            self.log_up = self.log_up.min(self.log.rows.len());
            return;
        }
        match code {
            KeyCode::Char('l') if self.stage != Stage::Preview => {
                self.log_open = true;
                self.log_up = 0;
            }
            KeyCode::Char('r') if self.stage != Stage::Running => self.look(),
            KeyCode::Enter if self.stage == Stage::Preview => self.start(),
            KeyCode::Up | KeyCode::Char('k') => self.go_by(-1),
            KeyCode::Down | KeyCode::Char('j') => self.go_by(1),
            KeyCode::PageUp => self.go_by(-10),
            KeyCode::PageDown => self.go_by(10),
            KeyCode::Home | KeyCode::Char('g') => self.go_by(-100_000),
            KeyCode::End | KeyCode::Char('G') => self.go_by(100_000),
            KeyCode::Left | KeyCode::Right if !self.narrow => self.on_items = code == KeyCode::Right,
            KeyCode::Left | KeyCode::Char('[') => self.pick_phase(self.phase_at.saturating_sub(1)),
            KeyCode::Right | KeyCode::Char(']') => self.pick_phase(self.phase_at + 1),
            KeyCode::Char('p') if self.stage == Stage::Preview => self.toggle_phase(),
            KeyCode::Char(' ') if self.stage == Stage::Preview => self.toggle(),
            KeyCode::Char('a') if self.stage == Stage::Preview => self.toggle_all(),
            _ => {}
        }
    }

    fn go_by(&mut self, by: isize) {
        let step = |at: usize, len: usize| at.saturating_add_signed(by).min(len.saturating_sub(1));
        if self.stage == Stage::Done {
            self.scroll = self.scroll.saturating_add_signed(by);
        } else if self.on_items {
            self.item_at = step(self.item_at, self.rows());
        } else {
            self.pick_phase(step(self.phase_at, self.preview.phases.len()));
        }
    }

    fn pick_phase(&mut self, at: usize) {
        self.phase_at = at.min(self.preview.phases.len().saturating_sub(1));
        (self.item_at, self.item_first) = (0, 0);
        self.follow = self.live.status.get(&self.phase()) == Some(&Status::Running);
    }

    fn toggle(&mut self) {
        if !self.on_items {
            return self.toggle_phase();
        }
        let phase = self.phase();
        let at = self.item_at;
        if phase == Phase::Cleanup {
            if let Some(o) = self.preview.orphans.get_mut(at) {
                o.selected = !o.selected;
            }
        } else if let Some(i) = self.preview.items_mut(phase).and_then(|l| l.get_mut(at)) {
            if i.hold.is_none() || i.can_force {
                i.selected = !i.selected;
            } else {
                let why = i.hold.clone().unwrap_or_default();
                self.say(t!("It stays as it is: {why}", "Se queda como está: {why}"), true);
                return;
            }
        }
        self.go_by(1);
    }

    fn toggle_phase(&mut self) {
        let phase = self.phase();
        match self.preview.off.iter().position(|p| *p == phase) {
            Some(i) => {
                self.preview.off.remove(i);
            }
            None => self.preview.off.push(phase),
        }
    }

    fn toggle_all(&mut self) {
        let phase = self.phase();
        if phase == Phase::Cleanup {
            let on = !self.preview.orphans.iter().all(|o| o.selected);
            self.preview.orphans.iter_mut().for_each(|o| o.selected = on);
        } else if let Some(l) = self.preview.items_mut(phase) {
            // Firmware that needs a restart is ticked one by one, and never along with the rest.
            let on = !l.iter().filter(|i| i.hold.is_none() && !i.restart).all(|i| i.selected);
            l.iter_mut().filter(|i| i.hold.is_none() && !(on && i.restart)).for_each(|i| i.selected = on);
        }
    }

    // ── .pacnew ────────────────────────────────────────────────────────────

    pub fn pacnew_file(&self) -> Option<&PathBuf> {
        self.preview.pacnew.get(self.pacnew.at)
    }

    /// Compares the chosen file, unless it already is.
    fn compare(&mut self) {
        self.pacnew.at = self.pacnew.at.min(self.preview.pacnew.len().saturating_sub(1));
        let Some(f) = self.pacnew_file().cloned() else {
            self.pacnew.diff = None;
            return;
        };
        if self.pacnew.diff.as_ref().is_none_or(|d| d.0 != f) {
            let d = pacnew::diff(&self.sys, &self.sudo, &f);
            self.pacnew.diff = Some((f, d));
            self.pacnew.scroll = 0;
        }
    }

    fn pacnew_key(&mut self, code: KeyCode) {
        let act = match code {
            KeyCode::Char('m') => Act::Keep,
            KeyCode::Char('n') => Act::Replace,
            KeyCode::Char('e') | KeyCode::Enter => Act::Edit,
            _ => {
                match code {
                    KeyCode::Up | KeyCode::Char('k') => self.pacnew.at = self.pacnew.at.saturating_sub(1),
                    KeyCode::Down | KeyCode::Char('j') => self.pacnew.at += 1,
                    KeyCode::PageUp => self.pacnew.scroll = self.pacnew.scroll.saturating_sub(10),
                    KeyCode::PageDown => self.pacnew.scroll += 10,
                    KeyCode::Left => self.pacnew.scroll = self.pacnew.scroll.saturating_sub(1),
                    KeyCode::Right => self.pacnew.scroll += 1,
                    KeyCode::Esc => self.go(View::Update),
                    _ => {}
                }
                self.compare();
                return;
            }
        };
        if self.pacnew_file().is_none() {
            return;
        }
        if self.opts.dry {
            self.say(t!("This is only a preview: nothing will be changed", "Esto es solo una vista previa: no se cambia nada"), true);
        } else if self.stage == Stage::Running {
            self.say(t!("Wait for the update to end", "Espera a que acabe la actualización"), true);
        } else if act == Act::Edit {
            self.pacnew_do(act);
        } else {
            self.window = Window::Confirm { act, at: 1 };
        }
    }

    fn pacnew_do(&mut self, act: Act) {
        let Some(f) = self.pacnew_file().cloned() else { return };
        if act == Act::Edit {
            let chosen = ["DIFFPROG", "SUDO_EDITOR"].iter().find_map(|v| std::env::var(v).ok());
            match pacnew::editor(&self.sys, chosen, &f) {
                Some(cmd) => self.outside = Some(cmd),
                None => self.say(t!("Install neovim or vim, or set DIFFPROG", "Instala neovim o vim, o define DIFFPROG"), true),
            }
            return;
        }
        if self.sudo.password.is_none() && !Sudo::is_free(&self.sys) {
            self.window = Window::Password { retry: false, typed: String::with_capacity(256), reply: Reply::Pacnew(act) };
            return;
        }
        let done = match act {
            Act::Replace => pacnew::replace(&self.sys, &self.sudo, &f).map(|copy| {
                let copy = self.sys.short(&copy);
                t!("Done. The old one is in {copy}", "Hecho. El anterior está en {copy}")
            }),
            _ => pacnew::keep(&self.sys, &self.sudo, &f).map(|()| t!("Done. Yours stays", "Hecho. Se queda el tuyo")),
        };
        match done {
            Ok(text) => self.say(text, false),
            Err(why) => self.say(why, true),
        }
        self.reload_pacnew();
    }

    /// Looks again at what is pending, after changing something.
    pub fn reload_pacnew(&mut self) {
        self.preview.pacnew = pacnew::pending(&self.sys).unwrap_or_default();
        // What has just been settled is not left for later in the farewell.
        if let Some(r) = &mut self.report {
            r.pacnew = self.preview.pacnew.len();
        }
        self.pacnew.diff = None;
        self.compare();
    }

    // ── News and history ───────────────────────────────────────────────────

    fn news_key(&mut self, code: KeyCode) {
        let last = self.preview.news.len().saturating_sub(1);
        let before = self.news_at;
        match code {
            KeyCode::Up | KeyCode::Char('k') => self.news_at = self.news_at.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.news_at = (self.news_at + 1).min(last),
            KeyCode::PageUp => self.news_scroll = self.news_scroll.saturating_sub(10),
            KeyCode::PageDown => self.news_scroll += 10,
            KeyCode::Char('o') | KeyCode::Enter => {
                if let Some(n) = self.preview.news.get(self.news_at) {
                    let ok = self
                        .sys
                        .cmd("xdg-open")
                        .arg(&n.link)
                        .std()
                        .stdin(std::process::Stdio::null())
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .spawn()
                        .is_ok();
                    self.say(if ok { t!("Opened in the browser", "Abierta en el navegador") } else { n.link.clone() }, !ok);
                }
            }
            KeyCode::Esc => self.go(View::Update),
            _ => {}
        }
        if self.news_at != before {
            self.news_scroll = 0;
        }
    }

    fn history_key(&mut self, code: KeyCode) {
        let total = if self.past.search.is_some() { self.past.found.len() } else { self.past.runs.len() };
        let before = self.past.at;
        match code {
            KeyCode::Char('/') => {
                self.past.entries = localdb::log_since(&self.sys, 0);
                self.past.entries.reverse();
                self.past.search = Some(String::new());
                self.past.typing = true;
                self.past.found.clear();
                (self.past.at, self.past.first) = (0, 0);
            }
            KeyCode::Up | KeyCode::Char('k') => self.past.at = self.past.at.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => self.past.at = (self.past.at + 1).min(total.saturating_sub(1)),
            KeyCode::PageUp if self.past.search.is_some() => self.past.at = self.past.at.saturating_sub(10),
            KeyCode::PageDown if self.past.search.is_some() => self.past.at = (self.past.at + 10).min(total.saturating_sub(1)),
            KeyCode::PageUp => self.past.scroll = self.past.scroll.saturating_sub(10),
            KeyCode::PageDown => self.past.scroll += 10,
            KeyCode::Esc if self.past.search.is_some() => self.end_search(),
            KeyCode::Esc => self.go(View::Update),
            _ => {}
        }
        if self.past.at != before {
            self.past.scroll = 0;
        }
    }

    fn end_search(&mut self) {
        self.past.search = None;
        self.past.typing = false;
        self.past.entries.clear();
        self.past.found.clear();
        (self.past.at, self.past.first) = (0, 0);
    }

    fn type_search(&mut self, code: KeyCode) {
        let Some(text) = &mut self.past.search else { return };
        match code {
            KeyCode::Esc => return self.end_search(),
            KeyCode::Enter | KeyCode::Down | KeyCode::Up => {
                self.past.typing = false;
                return;
            }
            KeyCode::Backspace => {
                text.pop();
            }
            KeyCode::Char(c) => text.push(c),
            _ => return,
        }
        let wanted = text.trim().to_lowercase();
        self.past.found = if wanted.is_empty() {
            vec![]
        } else {
            self.past.entries.iter().filter(|e| e.change.name.contains(&wanted)).cloned().collect()
        };
        (self.past.at, self.past.first) = (0, 0);
    }

    // ── Windows ────────────────────────────────────────────────────────────

    /// A key for the window that is open. It closes unless it is put back.
    fn window_key(&mut self, w: Window, code: KeyCode, ctrl_c: bool) {
        let turn = |at: usize, n: usize| match code {
            KeyCode::Left | KeyCode::Up | KeyCode::BackTab | KeyCode::Char('h' | 'k') => (at + n - 1) % n,
            KeyCode::Right | KeyCode::Down | KeyCode::Tab | KeyCode::Char('l' | 'j') => (at + 1) % n,
            _ => at,
        };
        match w {
            Window::None => {}
            Window::Help => {}
            Window::Told(_) => {}
            Window::Ask { question, reply, at, until } => {
                let numbered = !question.options.is_empty();
                let n = if numbered { question.options.len() } else { 2 };
                let answer = |at: usize| {
                    if numbered {
                        Answer::Option(at + 1)
                    } else if at == 0 {
                        Answer::Yes
                    } else {
                        Answer::No
                    }
                };
                match code {
                    KeyCode::Enter => {
                        let _ = reply.send(answer(at));
                    }
                    KeyCode::Esc => {
                        let _ = reply.send(question.alone());
                    }
                    _ => self.window = Window::Ask { at: turn(at, n), question, reply, until },
                }
            }
            Window::Password { retry, mut typed, reply } => match code {
                KeyCode::Enter => match reply {
                    Reply::Run(tx) => {
                        let _ = tx.send(Some(Secret::new(typed)));
                        self.window = Window::Trying;
                    }
                    Reply::Pacnew(act) => {
                        let p = Secret::new(typed);
                        if Sudo::accepts(&self.sys, &p) {
                            self.sudo.password = Some(Arc::new(p));
                            self.pacnew_do(act);
                        } else {
                            self.window = Window::Password { retry: true, typed: String::with_capacity(256), reply: Reply::Pacnew(act) };
                        }
                    }
                },
                KeyCode::Esc => {
                    if let Reply::Run(tx) = reply {
                        let _ = tx.send(None);
                    }
                }
                _ if ctrl_c => {
                    if let Reply::Run(tx) = reply {
                        let _ = tx.send(None);
                    }
                }
                KeyCode::Backspace => {
                    typed.pop();
                    self.window = Window::Password { retry, typed, reply };
                }
                KeyCode::Char(c) => {
                    typed.push(c);
                    self.window = Window::Password { retry, typed, reply };
                }
                _ => self.window = Window::Password { retry, typed, reply },
            },
            // sudo takes two seconds to say no. Whoever is already typing the next one is not giving
            // orders: a password can have a q.
            Window::Trying => self.window = Window::Trying,
            Window::Leave { at } => match code {
                KeyCode::Enter if at == 0 => {
                    self.stop();
                    self.say(t!("It will stop when this phase ends", "Parará cuando acabe esta fase"), false);
                }
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => {}
                _ => self.window = Window::Leave { at: turn(at, 2) },
            },
            Window::Confirm { act, at } => match code {
                KeyCode::Enter if at == 0 => self.pacnew_do(act),
                KeyCode::Enter | KeyCode::Esc | KeyCode::Char('q') => {}
                _ => self.window = Window::Confirm { act, at: turn(at, 2) },
            },
        }
    }

    pub fn paste(&mut self, text: &str) {
        let clean = text.chars().filter(|c| !c.is_control());
        if let Window::Password { typed, .. } = &mut self.window {
            typed.extend(clean);
        } else if self.past.typing {
            clean.for_each(|c| self.type_search(KeyCode::Char(c)));
        }
    }

    pub fn mouse(&mut self, m: MouseEvent) {
        let code = match m.kind {
            MouseEventKind::ScrollUp => KeyCode::Up,
            MouseEventKind::ScrollDown => KeyCode::Down,
            MouseEventKind::Down(MouseButton::Left) => {
                self.countdown = None;
                let hit = self.zones.iter().rev().find(|(r, _)| r.contains((m.column, m.row).into())).map(|z| z.1);
                if !matches!(self.window, Window::None) || self.stage == Stage::Checking {
                    return;
                }
                match hit {
                    Some(Hit::View(v)) => self.go(v),
                    Some(Hit::Phase(i)) => {
                        self.on_items = false;
                        self.pick_phase(i);
                    }
                    Some(Hit::Row(i)) => {
                        let again = self.on_items && self.item_at == i;
                        self.on_items = true;
                        self.item_at = i;
                        if again && self.stage == Stage::Preview {
                            self.toggle();
                            self.item_at = i;
                        }
                    }
                    None => {}
                }
                return;
            }
            _ => return,
        };
        if matches!(self.window, Window::None) && !self.past.typing {
            self.key(KeyEvent::new(code, KeyModifiers::NONE));
        }
    }
}

/// The distribution's name, without a trailing "Linux".
pub fn distro(sys: &Sys) -> String {
    let text = std::fs::read_to_string(sys.at("/etc/os-release")).unwrap_or_default();
    let name = text.lines().find_map(|l| l.strip_prefix("NAME=")).unwrap_or("Arch").trim_matches('"');
    name.trim_end_matches(" Linux").to_string()
}
