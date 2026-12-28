//! A computer that does not exist, for the screens.

#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use chrono::{DateTime, Local};
use updatelite::config::Config;
use updatelite::engine::news::News;
use updatelite::engine::pacnew::Line;
use updatelite::engine::prompts::{Answer, Kind, Question};
use updatelite::engine::snapshots::Pair;
use updatelite::engine::{Change, Check, Event, Freed, Item, Orphan, Phase, Preview, Progress, Report, Status, Waste};
use updatelite::history;
use updatelite::sys::Sys;
use updatelite::t;
use updatelite::tui::app::{App, Options, Stage};

pub fn sys(dir: &std::path::Path) -> Sys {
    let home = dir.join("home/ada");
    let s = Sys {
        path: dir.join("bin").into(),
        user_cache: home.join(".cache"),
        cache: home.join(".cache/updatelite"),
        state: home.join(".local/state/updatelite"),
        config: home.join(".config/updatelite"),
        root: dir.into(),
        exe: dir.join("bin/updatelite"),
        env: vec![],
        patience: Duration::from_secs(600),
        home,
    };
    for d in [&s.cache, &s.state, &s.config, &dir.join("bin"), &dir.join("etc"), &dir.join("var/log")] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(dir.join("etc/os-release"), "NAME=\"CachyOS Linux\"\nID=cachyos\n").unwrap();
    std::fs::write(dir.join("var/log/pacman.log"), LOG).unwrap();
    s
}

const LOG: &str = "\
[2026-10-02T10:11:12+0200] [ALPM] installed firefox (143.0-1)
[2026-11-14T09:00:00+0100] [ALPM] upgraded firefox (143.0-1 -> 144.0-1)
[2026-12-20T19:30:01+0100] [ALPM] upgraded firefox (144.0-1 -> 145.0.1-1)
[2026-12-20T19:30:02+0100] [ALPM] removed electron37 (37.4.0-1)
";

fn item(name: &str, old: &str, new: &str, source: &str, size: u64) -> Item {
    Item {
        name: name.into(),
        old: old.into(),
        new: new.into(),
        source: source.into(),
        size: (size > 0).then_some(size),
        selected: true,
        ..Item::default()
    }
}

const MB: u64 = 1024 * 1024;

pub fn preview() -> Preview {
    Preview {
        phases: vec![Phase::Repos, Phase::Aur, Phase::Flatpak, Phase::Cleanup, Phase::Checks],
        repos: vec![
            item("linux-cachyos", "7.4.0-6", "7.4.1-1", "cachyos-v3", 148 * MB),
            item("linux-cachyos-headers", "7.4.0-6", "7.4.1-1", "cachyos-v3", 34 * MB),
            item("firefox", "145.0.1-1", "146.0-1", "cachyos-extra-v3", 77 * MB),
            item("mesa", "1:26.3.1-2", "1:26.3.2-1", "cachyos-extra-v3", 11 * MB),
            item("lib32-mesa", "1:26.3.1-2", "1:26.3.2-1", "multilib", 10 * MB),
            item("kitty", "0.45.0-1", "0.45.1-1", "extra", 9 * MB),
            item("kitty-terminfo", "0.45.0-1", "0.45.1-1", "extra", 7 * 1024),
            item("sqlite", "3.51.1-1", "3.51.2-1", "core", 2 * MB),
            item("systemd", "259.1-1", "259.2-1", "core", 8 * MB),
            item("systemd-libs", "259.1-1", "259.2-1", "core", MB),
            item("fish", "4.3.0-1", "4.3.1-1", "extra", 5 * MB),
            item("ripgrep", "15.1.0-1", "15.2.0-1", "extra", MB),
            item("python-certifi", "", "2026.12.2-1", "extra", 200 * 1024),
        ],
        aur: vec![
            item("visual-studio-code-bin", "1.118.0-1", "1.118.1-1", "visual-studio-code-bin", 0),
            item("yazi-git", "26.12.1.r10.g1a2b3c4-1", "26.12.1.r24.g9f8e7d6-1", "yazi-git", 0),
            Item {
                selected: false,
                hold: Some(t!("dangerous: downloads and runs a script", "peligroso: descarga y ejecuta un script")),
                note: Some(t!("If you know it is safe, add it to trust in config.toml", "Si sabes que es seguro, añádelo a trust en config.toml")),
                ..item("pretty-cursor-theme", "1.2-1", "1.3-1", "pretty-cursor-theme", 0)
            },
            Item {
                selected: false,
                can_force: true,
                hold: Some(t!("it did not build on 24 Dec 2026", "no compiló el 24 dic 2026")),
                ..item("mangohud-git", "0.8.2.r9-1", "0.8.2.r12-1", "mangohud-git", 0)
            },
        ],
        flatpak: vec![item("Telegram", "6.4.1", "6.4.2", "org.telegram.desktop", 0), item("Mesa", "26.3.1", "26.3.2", "org.freedesktop.Platform.GL.default", 0)],
        orphans: vec![
            Orphan { name: "electron37".into(), version: "37.4.0-1".into(), size: 268 * MB, description: "Build cross platform desktop apps with web technologies".into(), selected: true },
            Orphan { name: "python-installer".into(), version: "0.7.0-13".into(), size: MB / 2, description: "Low-level library for installing a Python package from a wheel".into(), selected: true },
        ],
        waste: Waste { cache: 1300 * MB, journal: 45 * MB, user: vec![("uv".into(), 512 * MB), ("thumbnails".into(), 80 * MB)] },
        news: vec![
            News { title: "Old news about a change of defaults".into(), link: "https://archlinux.org/news/one/".into(), date: when("2026-12-10T10:00:00+00:00"), body: "First paragraph, long enough to need more than one line in a narrow terminal, which is where these things break.\n\n· one\n· two\n\nThe end.".into(), fresh: false },
            News { title: "Something else".into(), link: "https://archlinux.org/news/two/".into(), date: when("2026-11-02T10:00:00+00:00"), body: "Short.".into(), fresh: false },
        ],
        pacnew: vec!["/etc/pacman.conf.pacnew".into(), "/etc/mkinitcpio.d/linux.preset.pacnew".into()],
        ..Preview::default()
    }
}

fn when(s: &str) -> DateTime<chrono::FixedOffset> {
    DateTime::parse_from_rfc3339(s).unwrap()
}

fn change(i: &Item) -> Change {
    Change { name: i.name.clone(), old: i.old.clone(), new: i.new.clone() }
}

pub fn report(p: &Preview) -> Report {
    let start = when("2026-12-28T20:14:00+01:00").with_timezone(&Local);
    Report {
        start,
        end: start + chrono::Duration::seconds(214),
        phases: p.phases.iter().map(|x| (*x, Status::Done)).collect(),
        repos: p.repos.iter().map(change).collect(),
        aur: p.aur[..2].iter().map(change).collect(),
        flatpak: p.flatpak.iter().map(change).collect(),
        removed: vec![Change { name: "electron37".into(), old: "37.4.0-1".into(), new: String::new() }],
        held: vec![(
            "pretty-cursor-theme".into(),
            t!(
                "the review found code that downloads and runs a script",
                "la revisión ha encontrado código que descarga y ejecuta un script"
            ),
        )],
        freed: Freed { cache: 1300 * MB, journal: 20 * MB, user: 592 * MB },
        reboot: vec!["linux-cachyos 7.4.0-6 → 7.4.1-1".into()],
        snapshots: Some(Pair { before: Some(961), after: Some(962) }),
        pacnew: 2,
        log: PathBuf::from("/home/ada/.local/state/updatelite/logs/2026-12-28_201400.log"),
        ..Report::new()
    }
}

pub fn broken(p: &Preview) -> Report {
    Report {
        phases: vec![
            (
                Phase::Repos,
                Status::Failed(t!(
                    "two packages own the same file: /usr/lib/libfoo.so",
                    "dos paquetes tienen el mismo fichero: /usr/lib/libfoo.so"
                )),
            ),
            (Phase::Aur, Status::Skipped(t!("because pacman failed", "porque pacman ha fallado"))),
            (Phase::Flatpak, Status::Done),
            (Phase::Cleanup, Status::Skipped(t!("because pacman failed", "porque pacman ha fallado"))),
            (Phase::Checks, Status::Done),
        ],
        repos: vec![],
        aur: vec![],
        removed: vec![],
        held: vec![],
        reboot: vec![],
        services: vec!["bluetooth.service".into()],
        snapshots: None,
        freed: Freed::default(),
        ..report(p)
    }
}

pub struct Table {
    pub app: App,
    pub dir: tempfile::TempDir,
}

pub fn table(opts: Options) -> Table {
    let dir = tempfile::tempdir().unwrap();
    let s = sys(dir.path());
    let p = preview();
    history::add(&s, &broken(&p)).unwrap();
    history::add(&s, &report(&p)).unwrap();
    let mut app = App::new(s, Config::default(), opts, vec![]);
    app.checks =
        [Check::Repos, Check::Aur, Check::Flatpak, Check::Orphans, Check::Cleanup, Check::Pacnew, Check::News].map(|c| (c, None)).into();
    Table { app, dir }
}

pub fn checking() -> Table {
    let mut t = table(Options::default());
    t.app.event(Event::Checked(Check::Repos, Ok("13".into())));
    t.app.event(Event::Checked(Check::Flatpak, Ok("2".into())));
    t.app.event(Event::Checked(Check::News, Err("no network".into())));
    t
}

pub fn proposed() -> Table {
    let mut t = checking();
    let p = preview();
    t.app.event(Event::Ready(Box::new(p)));
    t
}

/// In the middle of the packages of the repositories.
pub fn working() -> Table {
    let mut t = proposed();
    t.app.countdown = None;
    t.app.stage = Stage::Running;
    t.app.event(Event::Phase(Phase::Repos, Status::Running));
    t.app.event(Event::Step(t!("Installing firefox", "Instalando firefox")));
    t.app.event(Event::Advance(0.46));
    for (n, how) in [
        ("linux-cachyos", Progress::Done),
        ("linux-cachyos-headers", Progress::Done),
        ("firefox", Progress::Working(62)),
        ("mesa", Progress::Downloaded),
        ("sqlite", Progress::Downloading(30)),
    ] {
        t.app.event(Event::Package(Phase::Repos, n.into(), how));
    }
    for (i, l) in [
        "▸ sudo pacman -Syu",
        ":: Synchronizing package databases...",
        " core is up to date",
        ":: Starting full system upgrade...",
        "resolving dependencies...",
        "Packages (13)",
        "(1/13) upgrading linux-cachyos",
        "(2/13) upgrading linux-cachyos-headers",
        "warning: /etc/pacman.conf installed as /etc/pacman.conf.pacnew",
        "(3/13) upgrading firefox",
    ]
    .iter()
    .enumerate()
    {
        t.app.event(Event::Log(i, (*l).into()));
    }
    t.app.time = 71.0;
    t
}

pub fn ended(bad: bool) -> Table {
    let mut t = working();
    let p = t.app.preview.clone();
    let r = if bad { broken(&p) } else { report(&p) };
    for (phase, s) in &r.phases {
        t.app.event(Event::Phase(*phase, s.clone()));
    }
    t.app.event(Event::Finished(Box::new(r)));
    let same = |s: &str| Line::Same(s.into());
    let diff = vec![
        Line::Skip,
        same("#CleanMethod = KeepInstalled"),
        Line::Mine("ParallelDownloads = 10".into()),
        Line::New("ParallelDownloads = 5".into()),
        Line::New("DownloadUser = alpm".into()),
        same("LocalFileSigLevel = Optional"),
        Line::Skip,
    ];
    t.app.pacnew.diff = Some((p.pacnew[0].clone(), Ok(diff)));
    t.app.preview.pacnew = p.pacnew;
    t
}

pub fn question() -> Question {
    Question {
        kind: Kind::Conflict { incoming: "pipewire-jack".into(), victim: "jack2".into() },
        text: ":: pipewire-jack-1:1.6.1-1 and jack2-1.9.22-2 are in conflict (jack). Remove jack2? [y/N]".into(),
        context: vec![
            ":: Starting full system upgrade...".into(),
            "resolving dependencies...".into(),
            "looking for conflicting packages...".into(),
        ],
        options: vec![],
        default: Answer::No,
    }
}

pub fn providers() -> Question {
    Question {
        kind: Kind::Provider,
        text: "Enter a number (default=1):".into(),
        context: vec![":: There are 3 providers available for java-runtime:".into()],
        options: vec!["jre-openjdk".into(), "jre21-openjdk".into(), "jre17-openjdk".into()],
        default: Answer::Option(1),
    }
}

/// Opens a question, and gives back where the answer will arrive.
pub fn ask(app: &mut App, q: Question) -> mpsc::Receiver<Answer> {
    let (tx, rx) = mpsc::channel();
    app.event(Event::Ask(q, tx));
    rx
}
