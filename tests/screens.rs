//! Draws every screen, with sample data, in both languages and at many sizes.

#[path = "common/sample.rs"]
mod sample;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Color;
use sample::{Table, ask, checking, ended, preview, proposed, providers, question, table, working};
use updatelite::engine::news::News;
use updatelite::engine::pacnew::Line;
use updatelite::engine::prompts::Answer;
use updatelite::engine::{Check, Event, Phase, Preview, Status};
use updatelite::i18n::{Lang, set_here};
use updatelite::tui::app::{App, Options, Stage, View, Window};
use updatelite::tui::{theme, views, without_color};

fn draw(app: &mut App, w: u16, h: u16) -> (Buffer, String) {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| views::draw(app, f.buffer_mut())).unwrap();
    let b = t.backend().buffer().clone();
    let text = (0..h).map(|y| (0..w).map(|x| b[(x, y)].symbol()).collect::<String>() + "\n").collect();
    (b, text)
}

fn key(app: &mut App, code: KeyCode) {
    app.key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn press(app: &mut App, keys: &str) {
    for c in keys.chars() {
        key(
            app,
            match c {
                '\n' => KeyCode::Enter,
                '\u{1b}' => KeyCode::Esc,
                '↓' => KeyCode::Down,
                '↑' => KeyCode::Up,
                '←' => KeyCode::Left,
                '→' => KeyCode::Right,
                c => KeyCode::Char(c),
            },
        );
    }
}

/// One palette, no black, no square corners, no emojis.
fn keeps_purplefly(b: &Buffer) {
    for c in b.content() {
        assert!(matches!(c.fg, Color::Reset | Color::Rgb(..)) && matches!(c.bg, Color::Reset | Color::Rgb(..)), "{c:?}");
        assert_ne!(c.bg, Color::Rgb(0, 0, 0));
        assert!(!c.symbol().chars().any(|s| "┌┐└┘✓✗✔✘".contains(s) || u32::from(s) >= 0x1F000), "{c:?}");
    }
}

const SIZES: [(u16, u16); 8] = [(60, 16), (80, 24), (96, 28), (110, 30), (120, 40), (160, 45), (211, 58), (300, 90)];

#[test]
fn every_screen_at_every_size() {
    let threads: Vec<_> = [(Lang::En, 0), (Lang::En, 1500), (Lang::Es, 0), (Lang::Es, 60_000)]
        .into_iter()
        .map(|(lang, clock)| {
            std::thread::spawn(move || {
                set_here(lang);
                theme::set_clock(clock);
                for (w, h) in SIZES {
                    let (b, text) = draw(&mut checking().app, w, h);
                    keeps_purplefly(&b);
                    assert!(text.contains("Flatpak"), "{w}x{h}\n{text}");
                    for (name, mut t) in
                        [("proposed", proposed()), ("working", working()), ("ended", ended(false)), ("broken", ended(true))]
                    {
                        for v in View::ALL {
                            t.app.go(v);
                            let (b, text) = draw(&mut t.app, w, h);
                            keeps_purplefly(&b);
                            assert!(text.contains("updateLITE█"), "{w}x{h} {name} {v:?}\n{text}");
                            assert!(text.contains(&v.name()), "{w}x{h} {name} {v:?}\n{text}");
                        }
                        t.app.go(View::Update);
                        for i in 0..5 {
                            t.app.phase_at = i;
                            t.app.follow = false;
                            keeps_purplefly(&draw(&mut t.app, w, h).0);
                        }
                        key(&mut t.app, KeyCode::Char('l'));
                        keeps_purplefly(&draw(&mut t.app, w, h).0);
                        key(&mut t.app, KeyCode::Char('?'));
                        keeps_purplefly(&draw(&mut t.app, w, h).0);
                    }
                    for q in [question(), providers()] {
                        let mut t = working();
                        let _rx = ask(&mut t.app, q);
                        keeps_purplefly(&draw(&mut t.app, w, h).0);
                    }
                }
            })
        })
        .collect();
    threads.into_iter().for_each(|t| t.join().unwrap());
}

#[test]
fn a_tiny_terminal_says_so() {
    set_here(Lang::En);
    assert!(draw(&mut proposed().app, 59, 16).1.contains("at least 60×16"));
    draw(&mut proposed().app, 5, 2);
    draw(&mut checking().app, 1, 1);
}

#[test]
fn what_matters_is_seen_at_80_by_24() {
    set_here(Lang::Es);
    let (_, text) = draw(&mut proposed().app, 80, 24);
    for what in ["linux-cachyos", "7.4.1-1", "148 MiB", "Empieza en 5", "actualizar", "AUR", "Limpieza"] {
        assert!(text.contains(what), "{what}\n{text}");
    }
    let (_, text) = draw(&mut working().app, 80, 24);
    for what in ["Instalando firefox", "1 min 11 s", "%", "2 de 13", "Registro"] {
        assert!(text.contains(what), "{what}\n{text}");
    }
    let (_, text) = draw(&mut ended(true).app, 80, 24);
    for what in ["Ha terminado con fallos: Repositorios", "libfoo.so", "bluetooth.service", "salir"] {
        assert!(text.contains(what), "{what}\n{text}");
    }
}

#[test]
fn what_the_computer_starts_with_is_not_replaced_lightly() {
    set_here(Lang::Es);
    let mut t = proposed();
    t.app.go(View::Pacnew);
    let mine = |l: &[&str]| l.iter().map(|s| Line::Mine((*s).into())).collect::<Vec<_>>();
    let repos = mine(&["[cachyos-v3]", "[cachyos-core-v3]", "[cachyos-extra-v3]", "[cachyos]", "[multilib]", "[chaotic-aur]"]);
    let hooks = mine(&["HOOKS=(base systemd kms block keyboard sd-vconsole plymouth sd-encrypt filesystems)"]);
    for (file, diff, says) in [(0, repos, "chaotic-aur"), (1, hooks, "sd-encrypt")] {
        let name: std::path::PathBuf = ["/etc/pacman.conf.pacnew", "/etc/mkinitcpio.conf.pacnew"][file].into();
        t.app.preview.pacnew[file] = name.clone();
        t.app.pacnew.at = file;
        t.app.pacnew.diff = Some((name, Ok(diff)));
        press(&mut t.app, "n");
        for (w, h) in [(60, 16), (80, 24), (133, 39)] {
            let (b, text) = draw(&mut t.app, w, h);
            keeps_purplefly(&b);
            assert!(text.contains(says) && text.contains("Dejarlo para luego"), "{w}x{h}\n{text}");
        }
        key(&mut t.app, KeyCode::Esc);
    }
}

#[test]
fn pink_text_never_fades_and_the_same_reason_is_told_once() {
    set_here(Lang::En);
    for clock in (0..5000).step_by(100) {
        theme::set_clock(clock);
        let Color::Rgb(r, g, b) = theme::loud_pink() else { panic!() };
        assert!(r == 0xff && g >= 0x2e && b >= 0x8b, "at {clock} it is {r} {g} {b}");
    }
    theme::set_clock(0);
    let (_, text) = draw(&mut ended(true).app, 140, 40);
    assert!(text.contains("AUR, Cleanup: not done, because pacman failed"), "{text}");
    let mut t = ended(false);
    let r = t.app.report.as_mut().unwrap();
    (r.repos, r.aur, r.flatpak) = (vec![], vec![], vec![]);
    let (_, text) = draw(&mut t.app, 140, 40);
    assert!(text.contains("Nothing to update, and 1 package held back"), "{text}");
}

#[test]
fn a_settled_pacnew_is_no_longer_pending_anywhere() {
    set_here(Lang::En);
    let mut t = ended(false);
    assert_eq!(t.app.report.as_ref().unwrap().pacnew, 2);
    t.app.go(View::Pacnew);
    assert!(draw(&mut t.app, 120, 32).1.contains("keep mine"));
    // There is none in this system.
    t.app.reload_pacnew();
    assert_eq!(t.app.report.as_ref().unwrap().pacnew, 0);
    assert!(!draw(&mut t.app, 120, 32).1.contains("keep mine"), "there is nothing to keep");
}

#[test]
fn without_colour_only_shapes_remain() {
    theme::set_clock(5000);
    let lit = draw(&mut checking().app, 100, 30).1;
    theme::set_color(false);
    let dark = draw(&mut checking().app, 100, 30).1;
    let letters = |s: &str| s.chars().filter(|c| c.is_ascii_hexdigit()).count();
    assert!(letters(&lit) > letters(&dark) + 20, "the rain would be as bright as the text");
    theme::set_color(true);
    theme::set_clock(0);
    let mut b = draw(&mut proposed().app, 100, 30).0;
    without_color(&mut b);
    assert!(b.content().iter().all(|c| c.fg == Color::Reset && c.bg == Color::Reset));
    assert!(b.content().iter().any(|c| c.modifier.contains(ratatui::style::Modifier::REVERSED)));
}

// ── The countdown ──────────────────────────────────────────────────────────

fn propose(mut t: Table, change: impl Fn(&mut Preview)) -> Table {
    let mut p = preview();
    change(&mut p);
    t.app.event(Event::Ready(Box::new(p)));
    t
}

#[test]
fn it_starts_by_itself_and_any_key_stops_it() {
    let mut t = proposed();
    assert_eq!(t.app.countdown, Some(5.0));
    t.app.tick(4.9);
    assert_eq!(t.app.stage, Stage::Preview);
    key(&mut t.app, KeyCode::Down);
    assert_eq!((t.app.countdown, t.app.item_at), (None, 1), "the key also does its job");
    t.app.tick(60.0);
    assert_eq!(t.app.stage, Stage::Preview);
}

/// The first try on a real computer started an update this way.
#[test]
fn checking_again_does_not_bring_the_countdown_back() {
    let mut t = proposed();
    key(&mut t.app, KeyCode::Down);
    t.app.stage = Stage::Checking;
    let mut t = propose(t, |_| {});
    assert_eq!((t.app.stage, t.app.countdown), (Stage::Preview, None));
    t.app.tick(60.0);
    assert_eq!(t.app.stage, Stage::Preview);
}

#[test]
fn long_lines_of_a_pacnew_are_seen_whole() {
    set_here(Lang::En);
    let mut t = proposed();
    t.app.go(View::Pacnew);
    let file = t.app.preview.pacnew[0].clone();
    let hooks = |end: &str| format!("HOOKS=({} {end})", "autodetect microcode ".repeat(8));
    t.app.pacnew.diff = Some((file, Ok(vec![Line::Mine(hooks("sd-encrypt")), Line::New(hooks("resume"))])));
    let (_, text) = draw(&mut t.app, 120, 40);
    assert!(text.contains("sd-encrypt") && text.contains("resume"), "{text}");
}

#[test]
fn it_waits_when_there_is_something_to_read() {
    set_here(Lang::En);
    let fresh = |p: &mut Preview| p.news[0].fresh = true;
    let mut t = propose(checking(), fresh);
    assert_eq!(t.app.countdown, None);
    assert!(draw(&mut t.app, 120, 40).1.contains("Unread news: Old news"));
    // Read, it is not news any more.
    press(&mut t.app, "31");
    assert!(t.app.preview.news.iter().all(|n: &News| !n.fresh));

    let offline = |p: &mut Preview| p.problems.push((Check::Repos, "no network".into()));
    let mut t = propose(checking(), offline);
    assert_eq!(t.app.countdown, None);
    assert!(draw(&mut t.app, 120, 40).1.contains("Not checked, repositories: no network"));

    let locked = |p: &mut Preview| p.locked = Some("pacman is busy".into());
    let mut t = propose(checking(), locked);
    assert_eq!(t.app.countdown, None);
    press(&mut t.app, "\n");
    assert_eq!(t.app.stage, Stage::Preview, "it does not start over a lock");
}

#[test]
fn a_dry_run_never_starts() {
    let mut t = propose(table(Options { dry: true, now: true, ..Options::default() }), |_| {});
    t.app.tick(100.0);
    press(&mut t.app, "\n");
    assert_eq!((t.app.stage, t.app.engine.is_none()), (Stage::Preview, true));
}

// ── Choosing ───────────────────────────────────────────────────────────────

#[test]
fn packages_and_phases_can_be_left_out() {
    set_here(Lang::En);
    let mut t = proposed();
    press(&mut t.app, " ");
    assert!(!t.app.preview.repos[0].selected && t.app.preview.is_partial());
    assert!(draw(&mut t.app, 120, 40).1.contains("does not support updating only some"));
    press(&mut t.app, "a");
    assert!(!t.app.preview.is_partial());
    press(&mut t.app, "a");
    assert_eq!(t.app.preview.chosen(Phase::Repos).count(), 0);

    // The one that was held back can be asked for, one by one and never with all the others.
    press(&mut t.app, "]");
    assert_eq!(t.app.phase(), Phase::Aur);
    press(&mut t.app, "aa");
    assert!(!t.app.preview.aur[2].selected && !t.app.preview.aur[3].selected);
    press(&mut t.app, "↓↓↓ ");
    assert!(t.app.preview.aur[3].selected);
    // A dangerous one, never from here.
    press(&mut t.app, "↑ ");
    assert!(!t.app.preview.aur[2].selected);
    assert!(draw(&mut t.app, 200, 40).1.contains("add it to trust"));

    press(&mut t.app, "← ");
    assert_eq!(t.app.preview.off, [Phase::Aur]);
    press(&mut t.app, "p");
    assert!(t.app.preview.off.is_empty());

    // In a narrow terminal the arrows go from phase to phase.
    draw(&mut t.app, 80, 24);
    press(&mut t.app, "→p");
    assert_eq!((t.app.on_items, t.app.preview.off.clone()), (true, vec![Phase::Flatpak]));
    assert!(draw(&mut t.app, 80, 24).1.contains("○ Flatpak"));
}

// ── During a run ───────────────────────────────────────────────────────────

#[test]
fn a_question_is_answered_once() {
    let mut t = working();
    let rx = ask(&mut t.app, question());
    press(&mut t.app, "↑\n");
    assert_eq!(rx.try_recv(), Ok(Answer::Yes));
    // The safe answer is the one already chosen, and what Esc says.
    for keys in ["\n", "\u{1b}"] {
        let rx = ask(&mut t.app, question());
        press(&mut t.app, keys);
        assert_eq!(rx.try_recv(), Ok(Answer::No));
    }
    let rx = ask(&mut t.app, providers());
    press(&mut t.app, "↓\n");
    assert_eq!(rx.try_recv(), Ok(Answer::Option(2)));
    assert!(matches!(t.app.window, Window::None));
}

#[test]
fn an_old_question_goes_away() {
    let mut t = working();
    let _rx = ask(&mut t.app, question());
    t.app.tick(71.0 + 601.0);
    assert!(matches!(t.app.window, Window::None));
}

#[test]
fn leaving_halfway_only_asks_to_stop() {
    set_here(Lang::En);
    let mut t = working();
    press(&mut t.app, "q\n");
    assert!(!t.app.quit && !t.app.stopping(), "going on is what is chosen");
    press(&mut t.app, "q↑\n");
    assert!(!t.app.quit && t.app.stopping());
    assert!(draw(&mut t.app, 120, 40).1.contains("stop"));
}

#[test]
fn the_password_is_never_on_screen() {
    let mut t = working();
    let (tx, rx) = std::sync::mpsc::channel();
    t.app.event(Event::Password(false, tx));
    press(&mut t.app, "sesame");
    let text = draw(&mut t.app, 120, 40).1;
    assert!(!text.contains("sesame") && text.contains("••••••"));
    press(&mut t.app, "\n");
    assert!(rx.try_recv().unwrap().is_some());

    // While sudo thinks, what is typed is not an order.
    let place = t.app.view;
    press(&mut t.app, "q4l\n");
    assert!(matches!(t.app.window, Window::Trying) && t.app.view == place && !t.app.log_open && !t.app.stopping());
    assert!(draw(&mut t.app, 60, 16).1.contains("checking it with sudo"));
    t.app.event(Event::Phase(Phase::Repos, Status::Running));
    assert!(matches!(t.app.window, Window::None));
}

#[test]
fn the_log_keeps_its_place_and_its_size() {
    let mut t = working();
    (0..6000).for_each(|i| t.app.event(Event::Log(i, format!("line {i}"))));
    assert_eq!((t.app.log.rows.len(), t.app.log.first), (5000, 1000));
    t.app.event(Event::Log(5999, "rewritten".into()));
    press(&mut t.app, "l");
    assert!(draw(&mut t.app, 120, 40).1.contains("rewritten"));
    press(&mut t.app, "g");
    assert!(draw(&mut t.app, 120, 40).1.contains("line 1000"));
}

#[test]
fn it_only_shows_the_phase_it_is_in_while_it_is_followed() {
    let mut t = working();
    press(&mut t.app, "]");
    t.app.event(Event::Phase(Phase::Repos, Status::Done));
    t.app.event(Event::Phase(Phase::Flatpak, Status::Running));
    assert_eq!(t.app.phase(), Phase::Aur, "the user was looking at it");
}

// ── History ────────────────────────────────────────────────────────────────

#[test]
fn finds_a_package_in_the_whole_log() {
    set_here(Lang::En);
    let mut t = proposed();
    press(&mut t.app, "4/firef");
    assert_eq!(t.app.past.found.len(), 3);
    let text = draw(&mut t.app, 120, 40).1;
    assert!(text.contains("145.0.1-1") && text.contains("installed"), "{text}");
    press(&mut t.app, "\n↓\u{1b}");
    assert!(t.app.past.search.is_none());
    assert_eq!(t.app.past.runs.len(), 2);
}
