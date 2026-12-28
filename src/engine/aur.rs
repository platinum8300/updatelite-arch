//! Upgrading what comes from the AUR.

use std::collections::HashMap;
use std::sync::Mutex;

use super::aurbuild::{self, Trouble};
use super::aurscan::{self, Gate, Verdict};
use super::localdb::Installed;
use super::pacman::Follow;
use super::pty::Ctx;
use super::{Change, Event, Item, Phase, Progress, Report};
use crate::config::Config;
use crate::i18n;
use crate::sys::Sys;
use crate::t;

/// `name old -> new`, and whether pacman.conf holds it back.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub name: String,
    pub old: String,
    pub new: String,
    pub pinned: bool,
}

/// What the AUR has newer versions of. paru ends with 1 both when there is nothing and when it
/// fails, and only a failure prints an error.
pub fn pending(sys: &Sys) -> Result<Vec<Pending>, String> {
    let o = sys.cmd("paru").args(["-Qua", "--color", "never"]).capture();
    if !o.ok() && (o.code == -1 || o.err.to_lowercase().contains("error")) {
        return Err(o.complaint());
    }
    Ok(o.out.lines().filter_map(read_pending).collect())
}

fn read_pending(line: &str) -> Option<Pending> {
    let mut w = line.split_whitespace();
    let (name, old, arrow, new) = (w.next()?, w.next()?, w.next()?, w.next()?);
    (arrow == "->").then(|| Pending {
        name: name.into(),
        old: old.into(),
        new: new.into(),
        pinned: w.next().is_some_and(|x| x.starts_with('[')),
    })
}

/// Decides what to do with each pending package, and says why. Reviewing means downloading each
/// repository, so they go several at a time.
pub fn classify(sys: &Sys, cfg: &Config, pending: Vec<Pending>, installed: &HashMap<String, Installed>, retry: bool) -> Vec<Item> {
    let review = cfg.aur.review && sys.has(aurscan::SCANNER) && sys.has("git");
    let lang = i18n::lang();
    let queue = Mutex::new(pending.iter().enumerate());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..pending.len().min(4) {
            s.spawn(|| {
                i18n::set_here(lang);
                loop {
                    let next = queue.lock().ok().and_then(|mut q| q.next());
                    let Some((i, p)) = next else { return };
                    let base = installed.get(&p.name).map_or(p.name.as_str(), |x| x.base.as_str());
                    let item = decide(sys, cfg, p, base, review, retry);
                    if let Ok(mut d) = done.lock() {
                        d.push((i, item));
                    }
                }
            });
        }
    });
    let mut done = done.into_inner().unwrap_or_default();
    done.sort_by_key(|(i, _)| *i);
    done.into_iter().map(|(_, item)| item).collect()
}

fn decide(sys: &Sys, cfg: &Config, p: &Pending, base: &str, review: bool, retry: bool) -> Item {
    let mut item = Item { name: p.name.clone(), old: p.old.clone(), new: p.new.clone(), source: base.into(), ..Item::default() };
    if p.pinned {
        item.hold = Some(t!("held back in pacman.conf", "retenido en pacman.conf"));
        return item;
    }
    if cfg.aur.skip.contains(&p.name) {
        item.hold = Some(t!("left out in the configuration", "excluido en la configuración"));
        return item;
    }
    if let Some((why, date)) = aurbuild::failed_before(sys, &p.name, &p.new) {
        let (why, date) = (aurbuild::said(&why), i18n::date(date));
        if !retry {
            item.hold = Some(t!("{why} on {date}", "{why} el {date}"));
            item.can_force = true;
            return item;
        }
        item.note = Some(t!("trying again: {why} on {date}", "nuevo intento: {why} el {date}"));
    }
    item.selected = true;
    if review {
        reviewed(sys, cfg, &mut item);
    }
    item
}

/// Reviews a package and writes the verdict in it.
fn reviewed(sys: &Sys, cfg: &Config, item: &mut Item) {
    let verdict = match aurbuild::fetch(sys, &item.name, &item.source) {
        Ok(dir) => {
            item.commit = aurscan::commit(sys, &dir);
            aurscan::scan(sys, aurscan::SCANNER, &dir, &item.name, &aurscan::reports(sys))
        }
        Err(why) => Verdict::Unread(why),
    };
    let trusted = cfg.aur.trust.contains(&item.name);
    let note = match verdict {
        Verdict::Clean => {
            aurscan::remember(sys, &item.name, "");
            None
        }
        Verdict::Warnings { count, what } => {
            let n = i18n::count(count, &t!("warning", "aviso"), &t!("warnings", "avisos"));
            Some(if aurscan::seen_before(sys, &item.name, &what) {
                t!("{n}, the same as last time", "{n}, los mismos que la última vez")
            } else {
                aurscan::remember(sys, &item.name, &what);
                format!("{n}: {what}")
            })
        }
        Verdict::Danger { what, .. } if trusted => Some(t!("dangerous, but you trust it: {what}", "peligroso, pero te fías: {what}")),
        Verdict::Danger { what, report } => {
            let report = sys.short(&report);
            item.selected = false;
            item.commit = None;
            item.hold = Some(t!("dangerous: {what}", "peligroso: {what}"));
            Some(t!(
                "The report is in {report}. If you know it is safe, add it to trust in config.toml",
                "El informe está en {report}. Si sabes que es seguro, añádelo a trust en config.toml"
            ))
        }
        Verdict::Unread(why) => {
            // Nothing was approved, so the gate will review whatever paru brings.
            item.commit = None;
            Some(t!("reviewed when building: {why}", "se revisará al compilar: {why}"))
        }
    };
    item.note = match (item.note.take(), note) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    };
}

/// Upgrades the chosen packages: first all at once, and then one by one those that are left.
pub fn upgrade(ctx: &mut Ctx, items: &[Item], installed: &HashMap<String, Installed>, report: &mut Report) -> Result<(), String> {
    let chosen: Vec<&Item> = items.iter().filter(|i| i.selected).collect();
    for i in items.iter().filter(|i| !i.selected) {
        if let Some(why) = &i.hold {
            report.held.push((i.name.clone(), why.clone()));
        }
    }
    if chosen.is_empty() {
        return Ok(());
    }
    let gate = Gate::open(&ctx.sys, &ctx.cfg)?;
    if let Some(g) = &gate {
        chosen.iter().for_each(|i| {
            if let Some(c) = &i.commit {
                g.approve(&i.source, c)
            }
        });
    }
    let mut failed: Vec<(String, Trouble)> = Vec::new();
    let mut held: Vec<String> = Vec::new();

    let leave: Vec<&str> = items.iter().filter(|i| !i.selected).map(|i| i.name.as_str()).collect();
    let mut cmd = ctx.sys.cmd("paru").args(["-Sua", "--noconfirm", "--skipreview", "--color", "never"]);
    if !leave.is_empty() {
        cmd = cmd.arg(format!("--ignore={}", leave.join(",")));
    }
    if let Some(g) = &gate {
        cmd = cmd.arg("--makepkg").arg(g.makepkg());
    }
    let mut watch = Watch::new(&chosen);
    let all = ctx.pty(&cmd, |c, l| watch.line(c, l));

    // What the gate stopped is held back, not failed. An AUR dependency that was not pending is
    // told under its own name.
    if let Some(g) = &gate {
        for (base, what) in g.all_held() {
            let mine: Vec<&&Item> = chosen.iter().filter(|i| i.source == base).collect();
            for i in &mine {
                hold(ctx, report, &i.name, &what);
                held.push(i.name.clone());
            }
            if mine.is_empty() {
                hold(ctx, report, &base, &what);
            }
            g.forget(&base);
        }
    }

    if !all.ok() {
        let still = pending(&ctx.sys).unwrap_or_default();
        let left: Vec<&&Item> = chosen.iter().filter(|i| still.iter().any(|p| p.name == i.name) && !held.contains(&i.name)).collect();
        for (n, i) in left.iter().enumerate() {
            if ctx.stopping() {
                break;
            }
            let (at, of, name) = (n + 1, left.len(), &i.name);
            ctx.step(t!("{name} on its own, {at} of {of}", "{name} por separado, {at} de {of}"));
            ctx.emit(Event::Advance(n as f64 / of as f64));
            let pkg = installed.get(name).cloned().unwrap_or_else(|| Installed {
                name: name.clone(),
                base: i.source.clone(),
                ..Installed::default()
            });
            match aurbuild::upgrade_one(ctx, gate.as_ref(), &pkg, i.commit.is_some()) {
                Ok(()) => {}
                Err(Trouble::Danger(what)) => {
                    hold(ctx, report, name, &what);
                    held.push(name.clone());
                }
                Err(why) => {
                    if why != Trouble::Network {
                        aurbuild::remember_failure(&ctx.sys, name, &i.new, &why);
                    }
                    failed.push((name.clone(), why));
                }
            }
        }
    }

    // What counts is what is still pending, not what each command said.
    let still = pending(&ctx.sys).map_err(|e| t!("The result could not be checked: {e}", "No se pudo comprobar el resultado: {e}"))?;
    let mut bad = 0;
    for i in &chosen {
        if held.contains(&i.name) {
            continue;
        }
        if still.iter().any(|p| p.name == i.name) {
            bad += 1;
            let why = failed.iter().find(|(n, _)| *n == i.name).map_or_else(|| t!("not finished", "sin terminar"), |(_, w)| w.text());
            ctx.package(Phase::Aur, &i.name, Progress::Failed(why.clone()));
            report.held.push((i.name.clone(), why));
        } else {
            aurbuild::forget_failure(&ctx.sys, &i.name);
            ctx.package(Phase::Aur, &i.name, Progress::Done);
            report.aur.push(Change { name: i.name.clone(), old: i.old.clone(), new: i.new.clone() });
        }
    }
    if bad == 0 {
        return Ok(());
    }
    let n = i18n::count(bad, &t!("package", "paquete"), &t!("packages", "paquetes"));
    Err(t!("{n} not updated", "{n} sin actualizar"))
}

fn hold(ctx: &Ctx, report: &mut Report, name: &str, what: &str) {
    let why = Trouble::Danger(what.into()).text();
    ctx.package(Phase::Aur, name, Progress::Held(why.clone()));
    report.held.push((name.into(), why));
}

/// Follows a paru that updates everything at once.
struct Watch {
    follow: Follow,
    /// Base and names of each package.
    bases: Vec<(String, String)>,
    built: usize,
}

impl Watch {
    fn new(chosen: &[&Item]) -> Watch {
        Watch { follow: Follow::new(Phase::Aur), bases: chosen.iter().map(|i| (i.source.clone(), i.name.clone())).collect(), built: 0 }
    }

    /// `==> Making package: foo 1.2-1 (date)` and `==> Finished making: foo 1.2-1 (date)`
    fn line(&mut self, ctx: &Ctx, line: &str) {
        let of = |l: &str, what: &str| l.strip_prefix(what).and_then(|r| r.split_whitespace().next()).map(str::to_string);
        if let Some(base) = of(line, "==> Making package: ") {
            for (_, name) in self.bases.iter().filter(|(b, _)| *b == base) {
                ctx.package(Phase::Aur, name, Progress::Building);
            }
            ctx.step(t!("building {base}", "compilando {base}"));
        } else if of(line, "==> Finished making: ").is_some() {
            self.built += 1;
            ctx.emit(Event::Advance(0.9 * self.built as f64 / self.bases.len().max(1) as f64));
        } else {
            self.follow.line(ctx, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_paru_lists() {
        let p = read_pending("ul-thing 1.0-1 -> 2.0-1").unwrap();
        assert_eq!((p.name.as_str(), p.old.as_str(), p.new.as_str(), p.pinned), ("ul-thing", "1.0-1", "2.0-1", false));
        assert!(read_pending("ul-thing 1.0-1 -> 2.0-1 [ignored]").unwrap().pinned);
        assert_eq!(read_pending(":: Looking for AUR upgrades"), None);
    }
}
