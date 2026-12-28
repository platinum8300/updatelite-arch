//! Cleaning up: orphans, pacman's cache, the journal and the caches of the user.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::localdb::{self, Installed};
use super::pacman::field;
use super::pty::Ctx;
use super::sudo::Sudo;
use super::{Change, Orphan, Phase, Preview, Progress, Report, Waste};
use crate::config::Config;
use crate::i18n::size;
use crate::sys::{Sys, weigh};
use crate::t;

// ── Orphans ────────────────────────────────────────────────────────────────

/// Every package that came as a dependency, with what needs it or can make use of it.
fn dependencies(sys: &Sys) -> HashMap<String, Vec<String>> {
    let said = sys.cmd("pacman").arg("-Qdi").capture().out;
    said.split("\n\n")
        .filter_map(|p| {
            let mut by = field(p, "Required By");
            by.extend(field(p, "Optional For"));
            by.retain(|b| b != "None");
            Some((field(p, "Name").pop()?, by))
        })
        .collect()
}

/// Packages that came as a dependency of something that is gone, and the ones only they need:
/// pacman would take those along without a word.
pub fn orphans(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>) -> Vec<Orphan> {
    let keep = |n: &str| cfg.cleanup.keep_orphans.iter().any(|k| k == n);
    let mut names: Vec<String> = sys.cmd("pacman").arg("-Qtdq").capture().out.lines().map(Into::into).collect();
    names.retain(|n| !n.is_empty() && !keep(n));
    if !names.is_empty() {
        let all = dependencies(sys);
        loop {
            let after = |n: &String, by: &[String]| !names.contains(n) && !by.is_empty() && by.iter().all(|b| names.contains(b));
            let mut more: Vec<String> = all.iter().filter(|(n, by)| !keep(n) && after(n, by)).map(|(n, _)| n.clone()).collect();
            if more.is_empty() {
                break;
            }
            more.sort();
            names.extend(more);
        }
    }
    let known = |n: &str| installed.get(n).cloned().unwrap_or_default();
    names
        .into_iter()
        .map(|n| (known(&n), n))
        .map(|(p, name)| Orphan { name, version: p.version, size: p.size, description: p.description, selected: true })
        .collect()
}

/// Removes the orphans the user saw and left ticked, and nothing else. The ones that turn up
/// during the update wait for the next run, where they will be seen first.
fn remove_orphans(ctx: &mut Ctx, seen: &[Orphan], report: &mut Report) -> Result<(), String> {
    let new = orphans(&ctx.sys, &ctx.cfg, &HashMap::new()).iter().filter(|n| !seen.iter().any(|o| o.name == n.name)).count();
    if new > 0 {
        let n = crate::i18n::count(new, &t!("new orphan", "huérfano nuevo"), &t!("new orphans", "huérfanos nuevos"));
        report.notes.push(t!("{n}: next time you will be able to choose", "{n}: la próxima vez podrás elegir"));
    }
    let all = dependencies(&ctx.sys);
    let mut going: Vec<&str> = seen.iter().filter(|o| o.selected && all.contains_key(&o.name)).map(|o| o.name.as_str()).collect();
    // The update may have brought something that needs one, or the user may be keeping it.
    let mut needed = Vec::new();
    while let Some(i) = going.iter().position(|n| all[*n].iter().any(|b| !going.contains(&b.as_str()))) {
        needed.push(going.remove(i));
    }
    if !needed.is_empty() {
        let names = needed.join(", ");
        report
            .notes
            .push(t!("Not removed, because something still needs it: {names}", "Sin quitar, porque algo lo necesita todavía: {names}"));
    }
    if going.is_empty() {
        return Ok(());
    }
    ctx.step(t!("removing orphans", "quitando huérfanos"));
    let from = localdb::log_size(&ctx.sys);
    let cmd = Sudo::cmd(&ctx.sys, "pacman").args(["-Rn", "--color", "never"]).args(&going);
    let end = ctx.pty(&cmd, |_, _| {});
    for e in localdb::log_since(&ctx.sys, from).into_iter().filter(|e| e.action == localdb::Action::Removed) {
        ctx.package(Phase::Cleanup, &e.change.name, Progress::Done);
        report.removed.push(Change { name: e.change.name, old: e.change.old, new: String::new() });
    }
    if end.ok() { Ok(()) } else { Err(t!("The orphans could not be removed", "No se pudieron quitar los huérfanos")) }
}

// ── pacman's cache ─────────────────────────────────────────────────────────

fn package_cache(sys: &Sys) -> PathBuf {
    let said = sys.cmd("pacman-conf").arg("CacheDir").capture().out;
    match said.lines().next().filter(|l| !l.is_empty()) {
        Some(dir) => sys.at(dir),
        None => sys.at("/var/cache/pacman/pkg"),
    }
}

/// The two passes: old versions of what is installed, and everything of what is not.
fn cache_passes(cfg: &Config) -> [Vec<String>; 2] {
    [vec![format!("-k{}", cfg.cleanup.cache_versions)], vec!["-u".into(), "-k0".into()]]
}

/// Bytes that cleaning the cache would free.
fn cache_waste(sys: &Sys, cfg: &Config) -> u64 {
    let list = |args: &Vec<String>| sys.cmd("paccache").args(["-dvv", "--nocolor"]).args(args).capture().out;
    let files: HashSet<String> = cache_passes(cfg)
        .iter()
        .flat_map(|a| list(a).lines().map(str::trim).filter(|l| l.starts_with('/')).map(Into::into).collect::<Vec<String>>())
        .collect();
    files.iter().map(|f| weigh(Path::new(f))).sum()
}

fn clean_cache(ctx: &mut Ctx, report: &mut Report) {
    if !ctx.sys.has("paccache") {
        report.notes.push(t!(
            "pacman's cache was not cleaned: install pacman-contrib",
            "La caché de pacman no se ha limpiado: instala pacman-contrib"
        ));
        return;
    }
    ctx.step(t!("cleaning pacman's cache", "limpiando la caché de pacman"));
    let dir = package_cache(&ctx.sys);
    let before = weigh(&dir);
    for pass in cache_passes(&ctx.cfg) {
        let cmd = Sudo::cmd(&ctx.sys, "paccache").args(["-r", "--nocolor"]).args(pass);
        ctx.pty(&cmd, |_, _| {});
    }
    // Downloads cut short. pacman is not running now, so nobody is writing them.
    ctx.root("find", &[&dir.to_string_lossy(), "-maxdepth", "2", "-name", "*.part", "-type", "f", "-delete"]);
    report.freed.cache = before.saturating_sub(weigh(&dir));
}

// ── The journal ────────────────────────────────────────────────────────────

fn journal_size(sys: &Sys) -> u64 {
    // "Archived and active journals take up 45.4M in the file system."
    let said = sys.cmd("journalctl").arg("--disk-usage").capture().out;
    said.split_whitespace().find_map(read_size).unwrap_or(0)
}

/// `45.4M`
fn read_size(s: &str) -> Option<u64> {
    let (number, unit) = s.split_at(s.len().checked_sub(1)?);
    let times = match unit {
        "B" => 1.0,
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((number.parse::<f64>().ok()? * times) as u64)
}

fn clean_journal(ctx: &mut Ctx, report: &mut Report) {
    ctx.step(t!("cleaning the journal", "limpiando el registro del sistema"));
    let before = journal_size(&ctx.sys);
    let days = format!("--vacuum-time={}d", ctx.cfg.cleanup.journal_days);
    let o = ctx.root("journalctl", &[&days]);
    if !o.ok() {
        ctx.say(&o.complaint());
    }
    report.freed.journal = before.saturating_sub(journal_size(&ctx.sys));
}

// ── The caches of the user ─────────────────────────────────────────────────

fn too_old(p: &Path, days: u32, read: bool) -> bool {
    let limit = Duration::from_secs(u64::from(days) * 86400);
    let Ok(m) = p.symlink_metadata() else { return false };
    let when = if read { m.accessed() } else { m.modified() };
    when.ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > limit)
}

/// Copies of AUR repositories nothing has touched in a while, and those of packages that are no
/// longer installed.
///
/// The age is that of the folder and of what is right inside. The access time would not do: btrfs
/// is mounted without it on CachyOS, so a copy used yesterday looked a month old.
fn stale_builds(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>) -> Vec<PathBuf> {
    let bases: HashSet<&str> = installed.values().map(|p| p.base.as_str()).collect();
    let days = cfg.cleanup.user_cache_days;
    let roots = [sys.user_cache.join("paru/clone"), sys.cache.join("aur-build")];
    let folders = roots.iter().flat_map(|r| fs::read_dir(r).into_iter().flatten().flatten()).map(|e| e.path()).filter(|p| p.is_dir());
    folders
        .filter(|p| {
            let gone = p.join("PKGBUILD").exists() && p.file_name().is_some_and(|n| !bases.contains(&*n.to_string_lossy()));
            let quiet =
                || too_old(p, days, false) && fs::read_dir(p).into_iter().flatten().flatten().all(|e| too_old(&e.path(), days, false));
            gone || quiet()
        })
        .collect()
}

/// A thumbnail is written once and then only read, so here the access time is the sign of use. If
/// it goes while still in use, it is simply made again.
fn stale_thumbnails(sys: &Sys, cfg: &Config) -> Vec<PathBuf> {
    fn walk(dir: &Path, days: u32, into: &mut Vec<PathBuf>) {
        for p in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            match p.symlink_metadata() {
                Ok(m) if m.is_dir() => walk(&p, days, into),
                Ok(m) if m.is_file() && too_old(&p, days, true) => into.push(p),
                _ => {}
            }
        }
    }
    let mut found = Vec::new();
    walk(&sys.user_cache.join("thumbnails"), cfg.cleanup.user_cache_days, &mut found);
    found
}

fn user_waste(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>) -> Vec<(String, u64)> {
    let c = &cfg.cleanup;
    let total = |paths: Vec<PathBuf>| paths.iter().map(|p| weigh(p)).sum::<u64>();
    let mut all = Vec::new();
    if c.pip && sys.has("pip") {
        all.push(("pip".into(), big_enough(cfg, weigh(&sys.user_cache.join("pip")))));
    }
    if c.aur_builds {
        all.push((t!("AUR builds", "compilaciones del AUR"), total(stale_builds(sys, cfg, installed))));
    }
    if c.thumbnails {
        all.push((t!("thumbnails", "miniaturas"), total(stale_thumbnails(sys, cfg))));
    }
    all.retain(|(_, n)| *n > 0);
    all
}

fn big_enough(cfg: &Config, bytes: u64) -> u64 {
    if bytes > cfg.cleanup.user_cache_min_mb * 1024 * 1024 { bytes } else { 0 }
}

fn clean_user(ctx: &mut Ctx, report: &mut Report) {
    ctx.step(t!("cleaning your caches", "limpiando tus cachés"));
    let (sys, c) = (ctx.sys.clone(), ctx.cfg.cleanup.clone());
    let mut freed = |ctx: &mut Ctx, name: &str, n: u64| {
        if n > 0 {
            let n_text = size(n);
            ctx.say(&format!("{name}: {n_text}"));
            report.freed.user += n;
        }
    };
    for (on, tool, args) in [(c.pip, "pip", &["cache", "purge"][..]), (c.uv, "uv", &["cache", "prune", "--quiet"][..])] {
        let dir = sys.user_cache.join(tool);
        let before = weigh(&dir);
        if on && sys.has(tool) && big_enough(&ctx.cfg, before) > 0 {
            sys.cmd(tool).args(args).capture();
            freed(ctx, tool, before.saturating_sub(weigh(&dir)));
        }
    }
    if c.aur_builds {
        let gone: u64 = stale_builds(&sys, &ctx.cfg, &localdb::installed(&sys))
            .iter()
            .map(|d| (weigh(d), fs::remove_dir_all(d)))
            .filter(|(_, r)| r.is_ok())
            .map(|(n, _)| n)
            .sum();
        freed(ctx, &t!("AUR builds", "compilaciones del AUR"), gone);
    }
    if c.thumbnails {
        let gone: u64 = stale_thumbnails(&sys, &ctx.cfg)
            .iter()
            .map(|f| (weigh(f), fs::remove_file(f)))
            .filter(|(_, r)| r.is_ok())
            .map(|(n, _)| n)
            .sum();
        freed(ctx, &t!("thumbnails", "miniaturas"), gone);
    }
}

// ── All of it ──────────────────────────────────────────────────────────────

/// What there is to clean, without touching anything.
pub fn waste(sys: &Sys, cfg: &Config, installed: &HashMap<String, Installed>) -> Waste {
    let c = &cfg.cleanup;
    Waste {
        cache: if c.cache && sys.has("paccache") { cache_waste(sys, cfg) } else { 0 },
        journal: if c.journal { journal_size(sys) } else { 0 },
        user: if c.user_caches { user_waste(sys, cfg, installed) } else { vec![] },
    }
}

/// `upgraded` is false when pacman failed: then the packages just downloaded for the upgrade are
/// not to be thrown away, and what is an orphan can still change.
pub fn run(ctx: &mut Ctx, preview: &Preview, upgraded: bool, report: &mut Report) -> Result<(), String> {
    let c = ctx.cfg.cleanup.clone();
    let mut result = Ok(());
    if !upgraded {
        report.notes.push(t!("The orphans and pacman's cache were left alone", "Los huérfanos y la caché de pacman no se han tocado"));
    } else {
        if c.orphans {
            result = remove_orphans(ctx, &preview.orphans, report);
        }
        if c.cache {
            clean_cache(ctx, report);
        }
    }
    if c.journal {
        clean_journal(ctx, report);
    }
    if c.user_caches {
        clean_user(ctx, report);
    }
    if ctx.cfg.modules.flatpak && ctx.sys.has("flatpak") {
        ctx.step(t!("removing unused Flatpak runtimes", "quitando entornos de Flatpak sin uso"));
        ctx.sys.cmd("flatpak").args(["uninstall", "--unused", "-y", "--noninteractive"]).capture();
    }
    result
}

/// Removes logs older than a month.
pub fn old_logs(sys: &Sys) {
    for dir in [sys.logs(), sys.logs().join("scan")] {
        for p in fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()) {
            if p.is_file() && too_old(&p, 30, false) {
                let _ = fs::remove_file(p);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::SystemTime;

    fn age(p: &Path, days: u64) {
        let when = SystemTime::now() - Duration::from_secs(days * 86400);
        fs::File::open(p).unwrap().set_times(fs::FileTimes::new().set_modified(when).set_accessed(when)).unwrap();
    }

    #[test]
    fn reads_the_size_of_the_journal() {
        assert_eq!((read_size("45.4M"), read_size("0B"), read_size("1.5K")), (Some(47_605_350), Some(0), Some(1536)));
        assert_eq!((read_size("system."), read_size("")), (None, None));
    }

    #[test]
    fn only_forgotten_builds_go() {
        let d = tempfile::tempdir().unwrap();
        let sys = Sys { user_cache: d.path().into(), cache: d.path().join("updatelite"), ..Sys::real() };
        let clone = d.path().join("paru/clone");
        let add = |name: &str, folder: u64, file: u64| {
            let p = clone.join(name);
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("PKGBUILD"), "x").unwrap();
            age(&p.join("PKGBUILD"), file);
            age(&p, folder);
        };
        add("used", 1, 40);
        add("rebuilt", 40, 1);
        add("forgotten", 40, 40);
        add("uninstalled", 1, 1);
        fs::create_dir_all(clone.join("not-a-package")).unwrap();
        let installed = ["used", "rebuilt", "forgotten"]
            .map(|n| (n.to_string(), Installed { name: n.into(), base: n.into(), ..Installed::default() }))
            .into();
        let mut stale: Vec<_> = stale_builds(&sys, &Config::default(), &installed)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        stale.sort();
        assert_eq!(stale, ["forgotten", "uninstalled"]);
    }

    #[test]
    fn thumbnails_go_by_when_they_were_last_seen() {
        let d = tempfile::tempdir().unwrap();
        let sys = Sys { user_cache: d.path().into(), ..Sys::real() };
        fs::create_dir_all(d.path().join("thumbnails/large")).unwrap();
        for (name, days) in [("old.png", 31), ("new.png", 2)] {
            fs::write(d.path().join("thumbnails/large").join(name), "x").unwrap();
            age(&d.path().join("thumbnails/large").join(name), days);
        }
        let stale = stale_thumbnails(&sys, &Config::default());
        assert_eq!(stale, [d.path().join("thumbnails/large/old.png")]);
    }
}
