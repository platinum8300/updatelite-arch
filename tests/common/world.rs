//! A fake Arch system: a folder with its database, its log and its own commands. Only what is in
//! its `bin` can be run, so nothing here can reach the real pacman.

#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use updatelite::config::Config;
use updatelite::engine::prompts::{Answer, Question};
use updatelite::engine::sudo::Secret;
use updatelite::engine::{Event, Phase, Preview, Report, Status, check, run};
use updatelite::i18n::{Lang, set_here};
use updatelite::sys::Sys;

/// Harmless commands the fake ones are made of.
const TOOLS: &[&str] = &[
    "sh", "cat", "cp", "cut", "diff", "env", "find", "git", "grep", "ln", "ls", "basename", "mkdir", "mv", "printf", "rm", "sed", "sleep",
    "sort", "stty", "touch", "true", "wc", "kill", "id", "seq",
];

pub struct World {
    pub dir: tempfile::TempDir,
    pub sys: Sys,
    pub cfg: Config,
    /// The password the user would type.
    pub typed: Vec<&'static str>,
    /// What the user would answer. Nobody is there when it is None.
    pub answer: Option<fn(&Question) -> Answer>,
    /// Stop as soon as this phase starts.
    pub stop_at: Option<Phase>,
}

impl World {
    pub fn new() -> World {
        set_here(Lang::En);
        let dir = tempfile::tempdir().unwrap();
        let w = dir.path().canonicalize().unwrap();
        let bin = w.join("bin");
        fs::create_dir_all(&bin).unwrap();
        for f in fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/common/bin")).unwrap().flatten() {
            fs::copy(f.path(), bin.join(f.file_name())).unwrap();
        }
        for t in TOOLS {
            let real = ["/usr/bin", "/bin"].iter().map(|d| Path::new(d).join(t)).find(|p| p.exists()).unwrap_or_else(|| panic!("{t}"));
            std::os::unix::fs::symlink(real, bin.join(t)).unwrap();
        }
        for d in [
            "etc/pacman.d",
            "var/log",
            "var/lib/pacman/local",
            "var/cache/pacman/pkg",
            "proc/sys/kernel",
            "usr/lib/modules/7.0-1-test",
            "breaks",
            "info",
            "paru",
            "aurgit",
            "home",
        ] {
            fs::create_dir_all(w.join(d)).unwrap();
        }
        fs::write(w.join("proc/sys/kernel/osrelease"), "7.0-1-test\n").unwrap();
        fs::write(w.join("usr/lib/modules/7.0-1-test/pkgbase"), "linux\n").unwrap();
        fs::write(w.join("repo"), "").unwrap();
        fs::write(w.join("more"), "").unwrap();
        fs::write(w.join("var/log/pacman.log"), "").unwrap();
        let home = w.join("home");
        let env = [
            ("W", w.to_str().unwrap()),
            ("HOME", home.to_str().unwrap()),
            ("GIT_CONFIG_GLOBAL", "/dev/null"),
            ("GIT_CONFIG_COUNT", "1"),
            ("GIT_CONFIG_KEY_0", &format!("url.file://{}/aurgit/.insteadOf", w.display())),
            ("GIT_CONFIG_VALUE_0", "https://aur.archlinux.org/"),
        ];
        let sys = Sys {
            path: bin.into(),
            user_cache: home.join(".cache"),
            cache: home.join(".cache/updatelite"),
            state: home.join(".local/state/updatelite"),
            config: home.join(".config/updatelite"),
            env: env.iter().map(|(k, v)| (k.into(), v.into())).collect(),
            root: w,
            exe: env!("CARGO_BIN_EXE_updatelite").into(),
            patience: Duration::from_millis(700),
            home,
        };
        World { dir, sys, cfg: Config::default(), typed: vec![], answer: None, stop_at: None }
    }

    pub fn at(&self, path: &str) -> PathBuf {
        self.sys.root.join(path)
    }

    pub fn write(&self, path: &str, text: &str) -> &World {
        let p = self.at(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
        self
    }

    pub fn without(&self, command: &str) -> &World {
        fs::remove_file(self.at("bin").join(command)).unwrap();
        self
    }

    /// An installed package, with the version the repositories have when it is another one.
    pub fn package(&self, name: &str, old: &str, new: Option<&str>) -> &World {
        self.install(name, old, name);
        if let Some(v) = new {
            let mut repo = fs::read_to_string(self.at("repo")).unwrap();
            repo += &format!("{name} {v} extra 1048576\n");
            self.write("repo", &repo);
        }
        self
    }

    pub fn install(&self, name: &str, version: &str, base: &str) {
        self.write(
            &format!("var/lib/pacman/local/{name}-{version}/desc"),
            &format!("%NAME%\n{name}\n\n%VERSION%\n{version}\n\n%BASE%\n{base}\n\n%DESC%\nA test\n\n%SIZE%\n2048\n"),
        );
    }

    pub fn version(&self, name: &str) -> Option<String> {
        updatelite::engine::localdb::installed(&self.sys).get(name).map(|p| p.version.clone())
    }

    /// An AUR base at 1.0-1 that has a 2.0-1, with its git repository. `code` goes in the PKGBUILD.
    pub fn aur(&self, base: &str, names: &[&str], code: &str) -> &World {
        let mut list = fs::read_to_string(self.at("aur")).unwrap_or_default();
        for n in names {
            self.install(n, "1.0-1", base);
            list += &format!("{n} 2.0-1 {base}\n");
        }
        self.write("aur", &list);
        self.push(base, names, "2.0-1", code)
    }

    /// A new commit in an AUR repository.
    pub fn push(&self, base: &str, names: &[&str], version: &str, code: &str) -> &World {
        let info: String = [format!("pkgbase = {base}"), format!("\tpkgver = {version}")]
            .into_iter()
            .chain(names.iter().map(|n| format!("pkgname = {n}")))
            .map(|l| l + "\n")
            .collect();
        let at = format!("aurgit/{base}.git");
        self.write(&format!("{at}/.SRCINFO"), &info);
        self.write(&format!("{at}/PKGBUILD"), &format!("# {code}\ncat .SRCINFO\n"));
        let git = |args: &[&str]| {
            let o = Command::new("git").arg("-C").arg(self.at(&at)).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").output().unwrap();
            assert!(o.status.success(), "{args:?} {}", String::from_utf8_lossy(&o.stderr));
        };
        if !self.at(&at).join(".git").exists() {
            git(&["init", "-q", "-b", "master"]);
        }
        git(&["add", "-A"]);
        git(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", version]);
        self
    }

    pub fn calls(&self) -> String {
        fs::read_to_string(self.at("calls")).unwrap_or_default()
    }

    pub fn look(&self) -> Preview {
        self.look_again(false)
    }

    pub fn look_again(&self, retry: bool) -> Preview {
        check::all(&self.sys, &self.cfg, retry, &mpsc::channel().0)
    }

    pub fn run(&self) -> Report {
        let p = self.look();
        self.go(&p).0.expect("it did start")
    }

    /// Runs what the preview says, answering as this user would.
    pub fn go(&self, p: &Preview) -> (Option<Report>, Told) {
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let attended = self.answer.is_some() || !self.typed.is_empty();
        let mut told = Told::default();
        let report = std::thread::scope(|s| {
            let (sys, cfg, flag) = (self.sys.clone(), self.cfg.clone(), stop.clone());
            let engine = s.spawn(move || {
                set_here(Lang::En);
                run::all(sys, cfg, p, true, tx, flag, attended)
            });
            let mut typed = self.typed.iter();
            for e in rx {
                match e {
                    Event::Ask(q, reply) => {
                        if let Some(a) = self.answer {
                            let _ = reply.send(a(&q));
                        } else {
                            // Somebody is there and says nothing.
                            told.waiting.push(reply);
                        }
                        told.asked.push(q);
                    }
                    Event::Password(retry, reply) => {
                        told.passwords.push(retry);
                        let _ = reply.send(typed.next().map(|p| Secret::new((*p).into())));
                    }
                    Event::Phase(p, Status::Running) if self.stop_at == Some(p) => stop.store(true, Ordering::Relaxed),
                    Event::Refused(why) => told.refused = Some(why),
                    Event::Log(_, l) => told.log.push(l),
                    other => told.events.push(other),
                }
            }
            engine.join().unwrap()
        });
        (report, told)
    }
}

/// What the engine said along the way.
#[derive(Default)]
pub struct Told {
    pub asked: Vec<Question>,
    pub waiting: Vec<mpsc::Sender<Answer>>,
    pub passwords: Vec<bool>,
    pub refused: Option<String>,
    pub log: Vec<String>,
    pub events: Vec<Event>,
}

pub fn status(r: &Report, p: Phase) -> &Status {
    &r.phases.iter().find(|x| x.0 == p).unwrap_or_else(|| panic!("{p:?} is not in {:?}", r.phases)).1
}

pub fn names(c: &[updatelite::engine::Change]) -> Vec<&str> {
    c.iter().map(|c| c.name.as_str()).collect()
}
