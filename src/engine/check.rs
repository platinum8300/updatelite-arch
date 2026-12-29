//! Looking at everything before proposing anything. Nothing here changes the system.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::Sender;

use super::localdb::{self, Installed};
use super::{Check, Event, Item, Phase, Preview, aur, cleanup, firmware, flatpak, news, pacman, pacnew, prefer};
use crate::config::Config;
use crate::i18n::{self, count, size};
use crate::sys::Sys;
use crate::t;

/// Which checks make sense in this system.
pub fn wanted(sys: &Sys, cfg: &Config) -> Vec<Check> {
    let m = &cfg.modules;
    let all = [
        (m.pacman, Check::Repos),
        (m.aur && sys.has("paru"), Check::Aur),
        (m.flatpak && sys.has("flatpak"), Check::Flatpak),
        (m.firmware && sys.has("fwupdmgr"), Check::Firmware),
        (m.cleanup && cfg.cleanup.orphans, Check::Orphans),
        (m.cleanup, Check::Cleanup),
        (true, Check::Pacnew),
        (m.news && sys.has("curl"), Check::News),
    ];
    all.into_iter().filter(|(on, _)| *on).map(|(_, c)| c).collect()
}

/// Does every check at the same time, telling how each one ends, and puts the preview together.
pub fn all(sys: &Sys, cfg: &Config, retry: bool, tx: &Sender<Event>) -> Preview {
    let checks = wanted(sys, cfg);
    let has = |c: Check| checks.contains(&c);
    let mut p = Preview {
        locked: pacman::locked(sys),
        mirrors: if has(Check::Repos) { pacman::stale_mirrors(sys, cfg) } else { None },
        ..Preview::default()
    };
    let phases = [
        (has(Check::Repos), Phase::Repos),
        (has(Check::Aur), Phase::Aur),
        (has(Check::Flatpak), Phase::Flatpak),
        (has(Check::Firmware), Phase::Firmware),
        (cfg.modules.cleanup, Phase::Cleanup),
        (true, Phase::Checks),
    ];
    p.phases = phases.into_iter().filter(|(on, _)| *on).map(|(_, x)| x).collect();
    if cfg.modules.aur && !sys.has("paru") {
        p.notices.push(t!("AUR packages are not updated: install paru", "Los paquetes del AUR no se actualizan: instala paru"));
    }
    if cfg.modules.aur && sys.has("paru") && cfg.aur.review && !sys.has(super::aurscan::SCANNER) {
        p.notices.push(t!(
            "AUR packages are not reviewed: cachyos-pi-scan is not installed",
            "Los paquetes del AUR no se revisan: cachyos-pi-scan no está instalado"
        ));
    }

    let installed = &localdb::installed(sys);
    let lang = i18n::lang();
    let results: Vec<(Check, Found)> = std::thread::scope(|s| {
        let running: Vec<_> = checks
            .iter()
            .map(|&c| {
                let tx = tx.clone();
                s.spawn(move || {
                    i18n::set_here(lang);
                    let _ = tx.send(Event::Checking(c));
                    let found = one(c, sys, cfg, installed, retry);
                    let _ = tx.send(Event::Checked(c, found.summary()));
                    (c, found)
                })
            })
            .collect();
        let broken = || Found::Nothing(t!("updateLITE failed here: this is a bug", "updateLITE ha fallado aquí: es un error suyo"));
        checks.iter().zip(running).map(|(&c, r)| r.join().unwrap_or_else(|_| (c, broken()))).collect()
    });
    for (c, f) in results {
        if let Err(why) = f.summary() {
            p.problems.push((c, why));
        }
        match f {
            Found::Items(Phase::Repos, i, more) => {
                p.repos = i;
                p.notices.extend(more);
            }
            Found::Items(phase, i, _) => {
                if let Some(to) = p.items_mut(phase) {
                    *to = i;
                }
            }
            Found::Orphans(o) => p.orphans = o,
            Found::Waste(w) => p.waste = w,
            Found::Pacnew(f) => p.pacnew = f,
            Found::News(n, _) => p.news = n,
            Found::Nothing(_) => {}
        }
    }
    // What is going to come from the repositories is not built from the AUR first.
    let own = &p.repos;
    p.aur.retain(|a| !own.iter().any(|i| i.instead.as_ref() == Some(&a.name)));
    let waiting: Vec<String> = p.firmware.iter().filter(|i| i.restart).map(|i| format!("{} {}", i.name, i.new)).collect();
    if !waiting.is_empty() {
        let list = waiting.join(", ");
        p.notices.push(t!(
            "Firmware that needs a restart, only if you tick it: {list}",
            "Firmware que pide reiniciar, solo si lo marcas: {list}"
        ));
    }
    p
}

enum Found {
    Items(Phase, Vec<Item>, Vec<String>),
    Orphans(Vec<super::Orphan>),
    Waste(super::Waste),
    Pacnew(Vec<std::path::PathBuf>),
    News(Vec<news::News>, Option<String>),
    Nothing(String),
}

impl Found {
    fn summary(&self) -> Result<String, String> {
        Ok(match self {
            Found::Items(_, i, _) if i.is_empty() => t!("up to date", "al día"),
            Found::Items(_, i, _) => i.len().to_string(),
            Found::Orphans(o) => {
                if o.is_empty() {
                    t!("none", "ninguno")
                } else {
                    o.len().to_string()
                }
            }
            Found::Waste(w) => size(w.cache + w.user.iter().map(|(_, n)| n).sum::<u64>()),
            Found::Pacnew(f) => {
                if f.is_empty() {
                    t!("none", "ninguno")
                } else {
                    f.len().to_string()
                }
            }
            Found::News(_, Some(why)) => return Err(why.clone()),
            Found::News(n, None) => match n.iter().filter(|n| n.fresh).count() {
                0 => t!("nothing new", "nada nuevo"),
                n => count(n, &t!("new", "nueva"), &t!("new", "nuevas")),
            },
            Found::Nothing(why) => return Err(why.clone()),
        })
    }
}

fn one(c: Check, sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>, retry: bool) -> Found {
    let items = |phase, r: Result<Vec<Item>, String>| r.map_or_else(Found::Nothing, |i| Found::Items(phase, i, vec![]));
    match c {
        Check::Repos => repos(sys, cfg, installed).map_or_else(Found::Nothing, |(i, more)| Found::Items(Phase::Repos, i, more)),
        Check::Aur => items(Phase::Aur, aur::pending(sys).map(|p| aur::classify(sys, cfg, p, installed, retry))),
        Check::Flatpak => items(Phase::Flatpak, flatpak::pending(sys)),
        Check::Firmware => items(Phase::Firmware, firmware::pending(sys)),
        Check::Orphans => Found::Orphans(cleanup::orphans(sys, cfg, installed)),
        Check::Cleanup => Found::Waste(cleanup::waste(sys, cfg, installed)),
        Check::Pacnew => pacnew::pending(sys).map_or_else(Found::Nothing, Found::Pacnew),
        Check::News => {
            let (n, problem) = news::latest(sys);
            Found::News(n, problem)
        }
    }
}

/// What the repositories have, asked to a copy of pacman's databases so the real ones stay as they
/// are: databases newer than the system are the first half of a partial upgrade.
fn repos(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>) -> Result<(Vec<Item>, Vec<String>), String> {
    let mut notices = Vec::new();
    let copy = sys.cache.join("checkdb");
    let fresh = sys.has("checkupdates");
    let o = if fresh {
        let _ = std::fs::create_dir_all(&sys.cache);
        sys.cmd("checkupdates").arg("--nocolor").env("CHECKUPDATES_DB", &copy).capture()
    } else {
        notices.push(t!("Without pacman-contrib this list may be old", "Sin pacman-contrib esta lista puede ser antigua"));
        sys.cmd("pacman").arg("-Qu").capture()
    };
    // checkupdates ends with 2 when there is nothing, and pacman -Qu with 1.
    if o.code != 0 && !(fresh && o.code == 2) && !(!fresh && o.code == 1) {
        let why = o.complaint();
        return Err(why.trim_start_matches("==> ").trim_start_matches("ERROR: ").to_string());
    }
    let mut items: Vec<Item> = o.out.lines().filter(|l| !l.ends_with(']')).filter_map(read_update).collect();
    let db = fresh.then_some(copy.as_path());
    if !items.is_empty() {
        whole(sys, cfg, installed, &mut items, db);
    }
    let own = prefer::pending(sys, cfg, installed, &items, db);
    if !own.is_empty() {
        let list = own.iter().map(|i| match &i.instead {
            Some(old) if *old != i.name => format!("{old} → {}", i.name),
            _ => format!("{} {}", i.name, i.new),
        });
        let list = list.collect::<Vec<_>>().join(", ");
        notices.push(t!("From the repositories instead of the AUR: {list}", "De los repositorios en lugar del AUR: {list}"));
    }
    items.extend(own);
    Ok((items, notices))
}

/// Completes the list with what pacman would really do.
fn whole(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>, items: &mut Vec<Item>, db: Option<&Path>) {
    // The whole transaction as pacman would do it: repository and size of each package, and also
    // the new ones it brings.
    let mut print = sys.cmd("pacman").args(["-Sup", "--noconfirm", "--color", "never", "--print-format", "%n\t%v\t%r\t%s"]);
    if let Some(db) = db {
        print = print.arg("--dbpath").arg(db);
    }
    let plan = print.capture();
    for l in plan.out.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let [name, version, repo, bytes] = f[..] else { continue };
        let bytes = bytes.parse().ok();
        match items.iter_mut().find(|i| i.name == name) {
            Some(i) => (i.source, i.size) = (repo.into(), bytes),
            None => {
                let old = installed.get(name).map(|p| p.version.clone()).unwrap_or_default();
                items.push(Item {
                    name: name.into(),
                    old,
                    new: version.into(),
                    source: repo.into(),
                    size: bytes,
                    selected: true,
                    ..Item::default()
                });
            }
        }
    }
    for name in pacman::mismatched(sys, cfg) {
        if let Some(i) = items.iter_mut().find(|i| i.name == name) {
            i.selected = false;
            i.hold = Some(t!("needs another version of a dependency", "necesita otra versión de una dependencia"));
        }
    }
}

/// `name 1.0-1 -> 2.0-1`
fn read_update(line: &str) -> Option<Item> {
    let w: Vec<&str> = line.split_whitespace().collect();
    match w[..] {
        [name, old, "->", new] => Some(Item { name: name.into(), old: old.into(), new: new.into(), selected: true, ..Item::default() }),
        _ => None,
    }
}
