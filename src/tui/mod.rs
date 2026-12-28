//! The interface: prepares the terminal, draws, and leaves everything as it was, even if the
//! program breaks.

pub mod app;
pub mod neon;
pub mod pieces;
pub mod theme;
pub mod views;

use std::cell::RefCell;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use crossterm::event::{self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind};
use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen, SetTitle};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

use crate::config::Config;
use crate::engine::{Preview, Report};
use crate::sys::Sys;
use crate::t;
use app::{App, Options};

/// 60 frames per second.
const FRAME: Duration = Duration::from_micros(16_667);
/// 20 while something compiles, which needs the processor more.
const FRAME_BUSY: Duration = Duration::from_millis(50);
/// Without animation there is only something new to draw when something happens.
const FRAME_STILL: Duration = Duration::from_millis(100);

/// What the thread that broke had to say.
static BROKEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Collects what ratatui writes, to send each frame in one go.
#[derive(Clone, Default)]
struct Frame(Rc<RefCell<Vec<u8>>>);

impl Write for Frame {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn enter() -> Result<()> {
    terminal::enable_raw_mode().context("terminal")?;
    crossterm::execute!(std::io::stdout(), EnterAlternateScreen, EnableBracketedPaste, EnableMouseCapture, SetTitle("updateLITE"))?;
    Ok(())
}

fn restore() {
    let _ =
        crossterm::execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste, LeaveAlternateScreen, crossterm::cursor::Show);
    let _ = terminal::disable_raw_mode();
}

/// How it ended: the exit code, and the report if there was a run.
pub struct Ended {
    pub code: u8,
    pub report: Option<Report>,
    /// What there was to do, when that is all that was asked.
    pub preview: Option<Preview>,
}

pub fn run(sys: Sys, cfg: Config, opts: Options, notices: Vec<String>) -> Result<Ended> {
    // The terminal being closed is not a reason to leave pacman halfway: its signals only ask for
    // an orderly end.
    let closed = Arc::new(AtomicBool::new(false));
    for s in [signal_hook::consts::SIGHUP, signal_hook::consts::SIGTERM] {
        signal_hook::flag::register(s, closed.clone())?;
    }
    let before = std::panic::take_hook();
    let screen = std::thread::current().id();
    std::panic::set_hook(Box::new(move |i| {
        if std::thread::current().id() == screen {
            restore();
            before(i);
        } else {
            // The screen goes on, so it is the one that tells.
            *BROKEN.lock().unwrap_or_else(|e| e.into_inner()) = i.to_string();
        }
    }));
    let mut app = App::new(sys, cfg, opts, notices);
    watch(closed.clone(), app.stop.clone(), app.working.clone());
    app.look();
    // Not even a broken screen is a reason to end before pacman does.
    let shown = enter().and_then(|()| {
        let turn = AssertUnwindSafe(|| turn(&mut app, &closed));
        catch_unwind(turn)
            .unwrap_or_else(|_| Err(anyhow!(t!("the interface broke: this is a bug", "la interfaz se ha roto: es un error suyo"))))
    });
    restore();
    // Whatever happened to the screen, a run that has begun ends its current phase.
    let engine = app.engine.take();
    app.stop();
    let (code, report) = (app.code, app.report.take());
    let preview = (app.opts.dry && app.stage != app::Stage::Checking).then(|| std::mem::take(&mut app.preview));
    drop(app);
    let report = engine.and_then(|h| h.join().ok().flatten()).or(report);
    if !closed.load(Ordering::Relaxed) {
        shown?;
    }
    Ok(Ended { code: code.max(report.as_ref().map_or(0, |r| u8::from(!r.ok()))), report, preview })
}

/// Ends the program when its terminal is gone, or when it is told to, even if the screen is stuck.
/// The current phase always ends first.
fn watch(closed: Arc<AtomicBool>, stop: Arc<AtomicBool>, working: Arc<AtomicBool>) {
    const PAUSE: Duration = Duration::from_millis(100);
    std::thread::spawn(move || {
        while !closed.load(Ordering::Relaxed) {
            std::thread::sleep(PAUSE);
        }
        stop.store(true, Ordering::Relaxed);
        while working.load(Ordering::Relaxed) {
            std::thread::sleep(PAUSE);
        }
        // The screen normally leaves by itself, long before this.
        std::thread::sleep(PAUSE * 20);
        std::process::exit(1);
    });
}

/// Takes what is typed until `end`. False when the terminal is gone.
///
/// crossterm is only asked when there is something to read, because it never comes back from a
/// terminal that has been closed: it reads nothing, for ever, with a processor for itself.
fn listen(app: &mut App, end: Instant) -> Result<bool> {
    let stdin = rustix::stdio::stdin();
    loop {
        let left = end.saturating_duration_since(Instant::now());
        let mut fds = [PollFd::new(&stdin, PollFlags::IN)];
        match poll(&mut fds, Some(&Timespec::try_from(left)?)) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(e) => return Err(e.into()),
        }
        let now = fds[0].revents();
        if now.intersects(PollFlags::HUP | PollFlags::ERR | PollFlags::NVAL) {
            return Ok(false);
        }
        let mut read = 0;
        while now.contains(PollFlags::IN) && event::poll(Duration::ZERO)? {
            read += 1;
            match event::read()? {
                Event::Key(k) if k.kind != KeyEventKind::Release => app.key(k),
                Event::Mouse(m) => app.mouse(m),
                Event::Paste(s) => app.paste(&s),
                _ => {}
            }
        }
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(true);
        }
        // Half of something: the rest is on its way.
        if read == 0 && now.contains(PollFlags::IN) {
            std::thread::sleep(left);
        }
    }
}

fn turn(app: &mut App, closed: &AtomicBool) -> Result<()> {
    let frame = Frame::default();
    let mut term = Terminal::new(CrosstermBackend::new(frame.clone()))?;
    let start = Instant::now();
    let animated = app.cfg.interface.animation;
    let color = app.cfg.interface.color;
    theme::set_color(color);
    loop {
        let began = Instant::now();
        let ms = (start.elapsed().as_millis() as u64).max(1);
        theme::set_clock(if animated { ms } else { 0 });
        app.tick(ms as f64 / 1000.0);
        term.draw(|f| {
            views::draw(app, f.buffer_mut());
            if !color {
                without_color(f.buffer_mut());
            }
        })?;
        let mut bytes = std::mem::take(&mut *frame.0.borrow_mut());
        if !bytes.is_empty() {
            // Synchronised: the terminal never shows half a frame.
            bytes.splice(0..0, *b"\x1b[?2026h");
            bytes.extend_from_slice(b"\x1b[?2026l");
            let mut out = std::io::stdout().lock();
            out.write_all(&bytes)?;
            out.flush()?;
        }
        if app.quit || closed.load(Ordering::Relaxed) {
            return Ok(());
        }
        if let Some(cmd) = app.outside.take() {
            restore();
            let ended = cmd.std().status();
            enter()?;
            // Everything has to be drawn again. Not with clear(), which asks the terminal where the
            // cursor is and waits for an answer that some never give.
            let whole = term.size()?.into();
            term.resize(whole)?;
            if let Err(e) = ended {
                app.say(e.to_string(), true);
            }
            app.reload_pacnew();
            continue;
        }
        let pace = if !animated {
            FRAME_STILL
        } else if app.is_busy() {
            FRAME_BUSY
        } else {
            FRAME
        };
        if !listen(app, began + pace)? {
            closed.store(true, Ordering::Relaxed);
            return Ok(());
        }
    }
}

/// Keeps shapes and emphasis and drops every colour. The chosen row is inverted.
pub fn without_color(buf: &mut Buffer) {
    for c in &mut buf.content {
        if c.bg == theme::SURFACE_HI2 {
            c.modifier |= Modifier::REVERSED;
        }
        (c.fg, c.bg) = (Color::Reset, Color::Reset);
    }
}
