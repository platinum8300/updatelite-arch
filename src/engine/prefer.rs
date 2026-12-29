//! Packages that came from the AUR although the repositories have them too.
//!
//! pacman never goes from an AUR build to its own package: the version may be older, and the name
//! is often another, as in `rustdesk-bin` and `rustdesk`. With `prefer_repos` the preview offers
//! the change. Each one goes in a transaction of its own, so that one that fails does not take the
//! whole upgrade with it.

use std::collections::HashMap;
use std::path::Path;

use super::localdb::{self, Installed};
use super::pacman::{Follow, account, diagnose, field, value};
use super::pty::Ctx;
use super::sudo::Sudo;
use super::{Item, Phase, Progress, Report, snapshots};
use crate::config::Config;
use crate::i18n::bytes;
use crate::sys::Sys;
use crate::t;

/// Repositories of packages built from the AUR. For this purpose they are the AUR.
const FROM_AUR: [&str; 1] = ["chaotic-aur"];

/// What the repositories have for what came from the AUR. `known` is what is going to be upgraded
/// anyway, and `db` the copy of the databases to look at.
pub fn pending(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>, known: &[Item], db: Option<&Path>) -> Vec<Item> {
    if !cfg.pacman.prefer_repos {
        return vec![];
    }
    let ask = |args: &[&str]| {
        let cmd = sys.cmd("pacman").args(args);
        if let Some(d) = db { cmd.arg("--dbpath").arg(d) } else { cmd }.capture().out
    };
    let list = ask(&["-Sl"]);
    // As pacman does, the first repository that has a package is the one that counts.
    let (mut own, mut aur) = (HashMap::new(), HashMap::new());
    for l in list.lines() {
        if let [repo, name, version, ..] = l.split_whitespace().collect::<Vec<_>>()[..] {
            let to = if FROM_AUR.contains(&repo) { &mut aur } else { &mut own };
            to.entry(name).or_insert((repo, version));
        }
    }
    let pinned = sys.cmd("pacman-conf").arg("IgnorePkg").capture().out;
    let stays = |n: &str| cfg.aur.keep.iter().chain(&cfg.aur.skip).any(|k| k == n) || pinned.lines().any(|l| l.trim() == n);

    let mut found = Vec::new();
    for p in installed.values().filter(|p| !stays(&p.name) && !known.iter().any(|i| i.name == p.name)) {
        let name = match own.get(p.name.as_str()) {
            Some((_, version)) if *version == p.version => continue,
            // Newer than its own repository. It may only be a mirror that is late, so where it
            // came from has to be certain.
            Some(_) => {
                let built = !p.signed
                    || aur
                        .get(p.name.as_str())
                        .is_some_and(|(repo, _)| value(&ask(&["-Si", &format!("{repo}/{}", p.name)]), "Packager") == p.packager);
                if !built {
                    continue;
                }
                p.name.clone()
            }
            None => {
                let base = p.name.strip_suffix("-bin").or(p.name.strip_suffix("-git")).unwrap_or(&p.name);
                let same = |c: &String| {
                    *c != p.name
                        && !installed.contains_key(c)
                        && own.get(c.as_str()).is_some_and(|(repo, _)| {
                            // The name is not enough: one of the two has to say that they are the same.
                            (c == base && p.provides.iter().any(|x| x == base))
                                || field(&ask(&["-Si", &format!("{repo}/{c}")]), "Provides").iter().any(|x| x == base)
                        })
                };
                match [base.to_string(), format!("{base}-bin")].into_iter().find(same) {
                    Some(c) => c,
                    None => continue,
                }
            }
        };
        let (repo, version) = own[name.as_str()];
        let from = &p.name;
        found.push(Item {
            old: p.version.clone(),
            new: version.into(),
            source: repo.into(),
            size: bytes(&value(&ask(&["-Si", &format!("{repo}/{name}")]), "Download Size")),
            selected: true,
            note: Some(if name == p.name {
                t!("Goes back from the AUR to the version of the repositories", "Vuelve del AUR a la versión de los repositorios")
            } else {
                t!("Takes the place of {from}, which came from the AUR", "Ocupa el lugar de {from}, que vino del AUR")
            }),
            instead: Some(p.name.clone()),
            name,
            ..Item::default()
        });
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Changes the ticked ones. What fails stays as it was, and is told.
pub fn run(ctx: &mut Ctx, items: &[Item], installed: &HashMap<String, Installed>, report: &mut Report) {
    let chosen: Vec<_> = items.iter().filter(|i| i.selected).filter_map(|i| Some((i, i.instead.as_ref()?))).collect();
    let part = 1.0 / (chosen.len() + 1) as f64;
    for (n, (i, old)) in chosen.into_iter().enumerate() {
        if ctx.stopping() {
            return;
        }
        let new = &i.name;
        ctx.say(&t!("From the repositories instead of the AUR: {new}", "De los repositorios en lugar del AUR: {new}"));
        ctx.package(Phase::Repos, new, Progress::Working(0));
        let mut cmd = Sudo::cmd(&ctx.sys, "pacman").args(["-S", "--color", "never"]);
        if installed.get(old).is_some_and(|p| p.dependency) {
            cmd = cmd.arg("--asdeps");
        }
        let cmd = cmd.arg(format!("{}/{new}", i.source));
        let from = localdb::log_size(&ctx.sys);
        let mut f = Follow::new(Phase::Repos);
        f.part = (part * (n + 1) as f64, part);
        ctx.change = Some((new.clone(), old.clone()));
        let end = ctx.pty(&cmd, |ctx, line| f.line(ctx, line));
        ctx.change = None;
        snapshots::read(&end.lines, &mut report.snapshots);
        account(ctx, from, report);
        if !end.ok() {
            let why = diagnose(&end.lines).reason();
            ctx.package(Phase::Repos, new, Progress::Failed(why.clone()));
            report.held.push((
                old.clone(),
                t!(
                    "it could not be changed for the one in the repositories. {why}",
                    "no se ha podido cambiar por el de los repositorios. {why}"
                ),
            ));
        }
    }
}
