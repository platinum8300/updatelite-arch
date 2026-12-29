//! Upgrading the repository packages.

use super::localdb::{self, Action};
use super::prompts::bare_name;
use super::pty::{Ctx, Ended};
use super::sudo::Sudo;
use super::{Event, Item, Phase, Progress, Report, snapshots};
use crate::config::Config;
use crate::sys::Sys;
use crate::t;

// ── Reading what pacman prints ─────────────────────────────────────────────

/// Something pacman's output says about how far it is.
#[derive(Clone, Debug, PartialEq)]
pub enum Sign {
    Downloading {
        name: String,
        percent: u8,
    },
    DownloadTotal(u8),
    /// `(3/21) upgrading foo`
    Package {
        at: usize,
        of: usize,
        name: String,
        percent: u8,
    },
    /// `(3/21) checking package integrity`
    Checking {
        what: &'static str,
        percent: u8,
    },
    /// `:: Something...`
    Stage(String),
    /// `(3/7) Reloading system manager configuration...`
    Hook {
        at: usize,
        of: usize,
        what: String,
    },
}

const VERBS: [&str; 6] = ["installing", "upgrading", "reinstalling", "downgrading", "removing", "updating"];
const CHECKS: [&str; 6] = [
    "checking keys in keyring",
    "checking package integrity",
    "loading package files",
    "checking for file conflicts",
    "checking available disk space",
    "resolving dependencies",
];

pub fn read_sign(line: &str) -> Option<Sign> {
    if let Some(stage) = line.strip_prefix(":: ") {
        return stage.strip_suffix("...").map(|s| Sign::Stage(s.into()));
    }
    let percent = || -> Option<u8> { line.trim_end().strip_suffix('%')?.rsplit([' ', ']']).next()?.parse().ok() };
    if let Some(rest) = line.strip_prefix('(') {
        let (count, what) = rest.split_once(") ")?;
        let (at, of) = count.split_once('/')?;
        let (at, of) = (at.trim().parse().ok()?, of.parse().ok()?);
        if let Some(what) = CHECKS.iter().find(|c| what.starts_with(**c)) {
            return Some(Sign::Checking { what, percent: percent().unwrap_or(0) });
        }
        let mut words = what.split_whitespace();
        if VERBS.contains(&words.next()?)
            && let Some(percent) = percent()
        {
            return Some(Sign::Package { at, of, name: words.next()?.into(), percent });
        }
        let what = what.trim().trim_end_matches("...").to_string();
        return Some(Sign::Hook { at, of, what });
    }
    if line.starts_with(' ') {
        let percent = percent()?;
        let first = line.split_whitespace().next()?;
        if first == "Total" {
            return Some(Sign::DownloadTotal(percent));
        }
        // name-version-release-architecture
        let (full, _arch) = first.rsplit_once('-')?;
        return Some(Sign::Downloading { name: bare_name(full), percent });
    }
    None
}

/// A line of the table pacman prints before starting: `box/alpha  1.0-1  2.0-1  0.00 MiB  0.00 MiB`.
pub fn read_target(line: &str) -> Option<Item> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let (repo, name) = words.first()?.split_once('/')?;
    // The sizes take two words each, and what is new has no old version.
    let sizes = words.iter().filter(|w| matches!(**w, "B" | "KiB" | "MiB" | "GiB")).count();
    let versions = words.len().checked_sub(1 + sizes * 2)?;
    let (old, new) = match (versions, sizes) {
        (1, 1..) => ("", words[1]),
        (2, 1..) => (words[1], words[2]),
        _ => return None,
    };
    Some(Item { name: name.into(), old: old.into(), new: new.into(), source: repo.into(), selected: true, ..Item::default() })
}

// ── Failures ───────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    Conflict(String),
    Files,
    Signature,
    Damaged,
    Space,
    Network,
    Dependency,
    Locked,
    Unknown(String),
}

/// Why the transaction failed, from its last lines.
pub fn diagnose(lines: &[String]) -> Failure {
    let tail = &lines[lines.len().saturating_sub(120)..];
    let has = |s: &str| tail.iter().any(|l| l.to_lowercase().contains(s));
    if has("unresolvable package conflicts") || has("conflicting dependencies") {
        let about = tail
            .iter()
            .rev()
            .find(|l| l.starts_with(":: ") && l.contains(" are in conflict"))
            .map(|l| l[3..].split(". Remove").next().unwrap_or("").to_string());
        return Failure::Conflict(about.unwrap_or_default());
    }
    match () {
        () if has("unable to lock database") => Failure::Locked,
        () if has("conflicting files") || has("exists in filesystem") => Failure::Files,
        () if has("pgp signature") || has("unknown trust") || has("required key missing") => Failure::Signature,
        () if has("invalid or corrupted package") || has("invalid or corrupted database") => Failure::Damaged,
        () if has("not enough free disk space") || has("no space left on device") => Failure::Space,
        () if has("failed retrieving file")
            || has("could not resolve host")
            || has("failed to synchronize all databases")
            || has("failed to retrieve some files") =>
        {
            Failure::Network
        }
        () if has("unable to satisfy dependency") || has("could not satisfy dependencies") || has("breaks dependency") => {
            Failure::Dependency
        }
        () => Failure::Unknown(tail.iter().rev().find_map(|l| l.strip_prefix("error: ")).unwrap_or("").into()),
    }
}

/// Hooks and package scripts that failed. pacman goes on and ends well even when what failed is
/// the image the computer starts from.
pub fn broken_steps(lines: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for (i, _) in lines.iter().enumerate().filter(|(_, l)| l.contains("error: command failed to execute correctly")) {
        let what = lines[..i].iter().rev().find_map(|l| match read_sign(l)? {
            Sign::Hook { what, .. } => Some(what),
            Sign::Package { name, .. } => Some(name),
            _ => None,
        });
        let what = what.unwrap_or_else(|| "pacman".into());
        if !found.contains(&what) {
            found.push(what);
        }
    }
    found
}

impl Failure {
    pub fn reason(&self) -> String {
        match self {
            Failure::Conflict(what) if what.is_empty() => {
                t!("Two packages cannot be installed together", "Dos paquetes no pueden convivir")
            }
            Failure::Conflict(what) => {
                let what = what.replace(" are in conflict", "");
                t!("Conflict between packages: {what}", "Paquetes en conflicto: {what}").replace(" and ", &t!(" and ", " y "))
            }
            Failure::Files => {
                t!("Files on disk are in the way of the new packages", "Hay ficheros en el disco que estorban a los paquetes nuevos")
            }
            Failure::Signature => t!(
                "A signature could not be verified, and renewing the keys did not help",
                "No se pudo comprobar una firma, y renovar las claves no lo arregló"
            ),
            Failure::Damaged => t!("A downloaded package is damaged", "Un paquete descargado está dañado"),
            Failure::Space => t!("Not enough free space on the disk", "No hay espacio suficiente en el disco"),
            Failure::Network => t!("Downloads failed: the network or the mirror", "Fallaron las descargas: la red o el mirror"),
            Failure::Dependency => t!("A dependency is missing from the repositories", "Falta una dependencia en los repositorios"),
            Failure::Locked => t!("Another program is using pacman", "Otro programa está usando pacman"),
            Failure::Unknown(what) if what.is_empty() => t!("pacman failed", "pacman ha fallado"),
            Failure::Unknown(what) => format!("pacman: {what}"),
        }
    }

    pub fn advice(&self) -> String {
        match self {
            Failure::Conflict(_) => t!("Run it again and choose which one stays", "Vuelve a lanzarlo y elige cuál se queda"),
            Failure::Files => t!(
                "Look at who owns each file with 'pacman -Qo FILE' before overwriting anything",
                "Mira de quién es cada fichero con 'pacman -Qo FICHERO' antes de sobrescribir nada"
            ),
            Failure::Signature => {
                t!("sudo pacman -Sy archlinux-keyring && sudo pacman -Su", "sudo pacman -Sy archlinux-keyring && sudo pacman -Su")
            }
            Failure::Damaged => t!("Try again: the damaged copy has been removed", "Vuelve a probar: la copia dañada ya se ha borrado"),
            Failure::Space => t!("Free some space and try again", "Libera espacio y vuelve a probar"),
            Failure::Network => {
                t!("Check the connection, or try again in a few minutes", "Mira la conexión, o vuelve a probar en unos minutos")
            }
            Failure::Dependency => t!(
                "The mirrors are probably halfway through an update: wait and try again",
                "Los mirrors estarán a medio actualizar: espera y vuelve a probar"
            ),
            Failure::Locked => t!("Wait for it to finish and try again", "Espera a que acabe y vuelve a probar"),
            Failure::Unknown(_) => t!("The log has the details", "Los detalles están en el registro"),
        }
    }
}

// ── Decisions ──────────────────────────────────────────────────────────────

/// Whether a conflict is only a package changing its name: the new one declares that it replaces
/// *and* provides the installed one. pacman does it by itself when the old name is gone from every
/// repository, and asks while another one still has it.
pub fn is_rename(sys: &Sys, cfg: &Config, incoming: &str, victim: &str) -> bool {
    if !cfg.pacman.accept_renames || victim.is_empty() || cfg.pacman.critical.iter().any(|c| c == victim) {
        return false;
    }
    let info = sys.cmd("pacman").args(["-Si", incoming]).capture();
    info.ok() && ["Replaces", "Provides"].iter().all(|f| field(&info.out, f).iter().any(|p| p == victim))
}

/// The names in one field of `pacman -Si`, without version limits.
pub fn field(info: &str, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut inside = false;
    for l in info.lines() {
        // Long lists go on in the next lines, indented.
        let value = if l.starts_with(' ') {
            l
        } else {
            let (k, v) = l.split_once(':').unwrap_or((l, ""));
            inside = k.trim() == name;
            v
        };
        if inside {
            found.extend(value.split_whitespace().map(|w| w.split(['<', '>', '=']).next().unwrap_or("").to_string()));
        }
    }
    found
}

/// One field of `pacman -Si` as it is.
pub fn value(info: &str, name: &str) -> String {
    let line = info.lines().filter_map(|l| l.split_once(" : ")).find(|(k, _)| k.trim() == name);
    line.map(|(_, v)| v.trim().to_string()).unwrap_or_default()
}

/// Installed packages that pin a version of a dependency other than the installed one, so
/// upgrading them would fail. Only the pairs the user configured are looked at.
pub fn mismatched(sys: &Sys, cfg: &Config) -> Vec<String> {
    let version = |p: &str| {
        let o = sys.cmd("pacman").args(["-Q", p]).capture();
        o.ok().then(|| o.out.split_whitespace().nth(1).unwrap_or("").rsplit_once('-').map_or(String::new(), |(v, _)| v.into()))
    };
    let holds = cfg.pacman.dep_mismatch_holds.iter().filter_map(|h| h.split_once(':'));
    holds
        .filter(|(pkg, dep)| {
            let (Some(_), Some(have)) = (version(pkg), version(dep)) else { return false };
            let info = sys.cmd("pacman").args(["-Si", pkg]).capture().out;
            let wanted = info
                .split_whitespace()
                .find_map(|w| w.strip_prefix(dep)?.strip_prefix('='))
                .map(|v| v.split('-').next().unwrap_or("").to_string());
            wanted.is_some_and(|w| w != have)
        })
        .map(|(pkg, _)| pkg.to_string())
        .collect()
}

/// Days since the mirrors were ranked, when it is time to do it again.
pub fn stale_mirrors(sys: &Sys, cfg: &Config) -> Option<u64> {
    if !cfg.pacman.rank_mirrors || !sys.has("cachyos-rate-mirrors") {
        return None;
    }
    let changed = sys.at("/etc/pacman.d/mirrorlist").metadata().ok()?.modified().ok()?;
    let days = changed.elapsed().ok()?.as_secs() / 86400;
    (days > u64::from(cfg.pacman.mirrors_max_days)).then_some(days)
}

/// Who holds pacman's database, if anyone does.
pub fn locked(sys: &Sys) -> Option<String> {
    let lock = sys.at("/var/lib/pacman/db.lck");
    if !lock.exists() {
        return None;
    }
    let names = ["pacman", "paru", "yay", "pamac-daemon", "pamac-manager", "packagekitd", "cachyos-pi", "octopi", "pacseek"];
    let running = std::fs::read_dir(sys.at("/proc"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path().join("comm")).ok())
        .find(|c| names.contains(&c.trim()));
    Some(match running {
        Some(who) => {
            let who = who.trim();
            t!(
                "{who} is using pacman's database. Try again when it ends.",
                "{who} está usando la base de datos de pacman. Vuelve a probar cuando acabe."
            )
        }
        None => {
            let lock = lock.display();
            t!(
                "An earlier update was cut short and left pacman locked. If nothing is installing, unlock it with: sudo rm {lock}",
                "Una actualización anterior se cortó y dejó pacman bloqueado. Si no se está instalando nada, desbloquéalo con: sudo rm {lock}"
            )
        }
    })
}

// ── The upgrade ────────────────────────────────────────────────────────────

/// Upgrades the repository packages. `leave` are the ones not to touch, and `more` how many other
/// transactions the phase has after this one. Err says why it failed.
pub fn upgrade(ctx: &mut Ctx, leave: &[String], more: usize, report: &mut Report) -> Result<(), String> {
    let from = localdb::log_size(&ctx.sys);
    let ranked = rank_mirrors(ctx);
    let mut end = transaction(ctx, leave, more, ranked);
    snapshots::read(&end.lines, &mut report.snapshots);
    let mut why = (!end.ok()).then(|| diagnose(&end.lines));
    // Two failures have a known way out, tried once.
    let again = match why {
        Some(Failure::Signature) => renew_keys(ctx),
        Some(Failure::Damaged) => true,
        _ => false,
    };
    if again {
        ctx.say(&t!("Trying again", "Vuelvo a probar"));
        end = transaction(ctx, leave, more, false);
        snapshots::read(&end.lines, &mut report.snapshots);
        why = (!end.ok()).then(|| diagnose(&end.lines));
    }
    account(ctx, from, report);
    match why {
        None => Ok(()),
        Some(f) => {
            let (reason, advice) = (f.reason(), f.advice());
            ctx.say(&format!("{reason}. {advice}"));
            report.notes.push(advice);
            Err(reason)
        }
    }
}

/// Adds to the report what pacman has done since a point of its log, which is the only account that
/// also counts what was done before a failure.
pub fn account(ctx: &Ctx, from: u64, report: &mut Report) {
    for e in localdb::log_since(&ctx.sys, from) {
        match e.action {
            Action::Removed => report.removed.push(e.change),
            Action::Reinstalled => {}
            _ => {
                ctx.package(Phase::Repos, &e.change.name, Progress::Done);
                report.repos.push(e.change);
            }
        }
    }
}

/// Ranks the mirrors when the list is old. True when they changed, and the databases have to be
/// downloaded whatever their date.
fn rank_mirrors(ctx: &mut Ctx) -> bool {
    let Some(days) = stale_mirrors(&ctx.sys, &ctx.cfg) else { return false };
    ctx.step(t!("ranking the mirrors, {days} days old", "ordenando los mirrors, de hace {days} días"));
    let cmd = Sudo::cmd(&ctx.sys, "cachyos-rate-mirrors");
    let ok = ctx.pty(&cmd, |_, _| {}).ok();
    if !ok {
        let text =
            t!("The mirrors could not be ranked: the current list stays", "No se pudieron ordenar los mirrors: se queda la lista actual");
        ctx.say(&text);
        ctx.notes.push(text);
    }
    ok
}

fn transaction(ctx: &mut Ctx, leave: &[String], more: usize, refresh: bool) -> Ended {
    let mut cmd = Sudo::cmd(&ctx.sys, "pacman").arg(if refresh { "-Syyu" } else { "-Syu" }).args(["--color", "never"]);
    if !leave.is_empty() {
        cmd = cmd.arg(format!("--ignore={}", leave.join(",")));
    }
    let mut f = Follow::new(Phase::Repos);
    f.part = (0.0, 1.0 / (more + 1) as f64);
    ctx.pty(&cmd, |ctx, line| f.line(ctx, line))
}

/// Turns pacman's lines into progress. Also used for what paru installs.
pub struct Follow {
    phase: Phase,
    targets: Vec<Item>,
    /// The packages are in place, and what is left are the hooks.
    after: bool,
    told: bool,
    /// The part of the phase this transaction is: where it begins and how long it is.
    pub part: (f64, f64),
}

impl Follow {
    pub fn new(phase: Phase) -> Follow {
        Follow { phase, targets: vec![], after: false, told: false, part: (0.0, 1.0) }
    }

    fn advance(&self, ctx: &Ctx, f: f64) {
        ctx.emit(Event::Advance(self.part.0 + self.part.1 * f));
    }

    pub fn line(&mut self, ctx: &Ctx, line: &str) {
        if self.phase == Phase::Repos
            && !self.told
            && let Some(t) = read_target(line)
        {
            // A line can come in two pieces, and the second one is the good one.
            match self.targets.iter_mut().find(|x| x.name == t.name) {
                Some(x) => *x = t,
                None => self.targets.push(t),
            }
        }
        let Some(sign) = read_sign(line) else { return };
        let repos = self.phase == Phase::Repos;
        match sign {
            Sign::Stage(s) => {
                if !self.told && !self.targets.is_empty() {
                    self.told = true;
                    ctx.emit(Event::Extra(self.phase, std::mem::take(&mut self.targets)));
                }
                if let Some(text) = stage(&s) {
                    ctx.step(text);
                }
                self.after = s == "Running post-transaction hooks";
            }
            Sign::Downloading { name, percent } if repos => {
                ctx.package(self.phase, &name, if percent == 100 { Progress::Downloaded } else { Progress::Downloading(percent) })
            }
            Sign::DownloadTotal(p) if repos => self.advance(ctx, f64::from(p) / 100.0 * 0.5),
            Sign::Checking { what, .. } if repos => ctx.step(check(what)),
            Sign::Package { at, of, name, percent } => {
                if repos {
                    self.advance(ctx, 0.5 + 0.45 * ((at.max(1) - 1) as f64 + f64::from(percent) / 100.0) / of.max(1) as f64);
                }
                let removing = line.contains(") removing ");
                ctx.step(if removing { t!("removing {name}", "quitando {name}") } else { t!("installing {name}", "instalando {name}") });
                if !removing {
                    ctx.package(self.phase, &name, if percent == 100 { Progress::Done } else { Progress::Working(percent) });
                }
            }
            Sign::Hook { at, of, what } => {
                // The ones that go before, such as the snapshot, say nothing of how far it is.
                if repos && self.after {
                    self.advance(ctx, 0.95 + 0.05 * at as f64 / of.max(1) as f64);
                }
                ctx.step(format!("{at}/{of} · {what}"));
            }
            _ => {}
        }
    }
}

fn stage(s: &str) -> Option<String> {
    Some(match s {
        "Synchronizing package databases" => t!("asking the repositories", "consultando los repositorios"),
        "Starting full system upgrade" => t!("working out what to do", "calculando los cambios"),
        "Retrieving packages" => t!("downloading", "descargando"),
        "Processing package changes" => t!("installing", "instalando"),
        "Running pre-transaction hooks" => t!("preparing the installation", "preparando la instalación"),
        "Running post-transaction hooks" => t!("finishing touches", "últimos retoques"),
        _ => return None,
    })
}

fn check(what: &str) -> String {
    match what {
        "checking keys in keyring" => t!("checking the keys", "comprobando las claves"),
        "checking package integrity" => t!("checking the packages", "comprobando los paquetes"),
        "checking for file conflicts" => t!("checking the files", "comprobando los ficheros"),
        "checking available disk space" => t!("checking the disk space", "comprobando el espacio"),
        _ => t!("loading the packages", "cargando los paquetes"),
    }
}

/// Brings the signing keys up to date. True when it is worth trying again.
fn renew_keys(ctx: &mut Ctx) -> bool {
    ctx.step(t!("renewing the signing keys", "renovando las claves de firma"));
    ctx.say(&t!("A signature was refused: renewing the keys", "Una firma no vale: renuevo las claves"));
    // chaotic-keyring only exists where that repository is configured.
    let extra = ctx.sys.cmd("pacman").args(["-Si", "chaotic-keyring"]).capture().ok();
    let mut cmd = Sudo::cmd(&ctx.sys, "pacman").args(["-S", "--color", "never", "archlinux-keyring"]);
    for ring in ["cachyos-keyring"].iter().filter(|r| ctx.sys.cmd("pacman").args(["-Q", r]).capture().ok()) {
        cmd = cmd.arg(ring);
    }
    if extra {
        cmd = cmd.arg("chaotic-keyring");
    }
    ctx.pty(&cmd, |_, _| {}).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(Into::into).collect()
    }

    #[test]
    fn reads_the_progress() {
        let bar = "[----C o  o  o ]";
        assert_eq!(
            read_sign(&format!("(2/5) upgrading alpha         {bar}  40%")),
            Some(Sign::Package { at: 2, of: 5, name: "alpha".into(), percent: 40 })
        );
        assert_eq!(
            read_sign(&format!("( 2/15) installing bully      {bar} 100%")),
            Some(Sign::Package { at: 2, of: 15, name: "bully".into(), percent: 100 })
        );
        assert_eq!(
            read_sign(&format!("(1/5) checking package integrity   {bar}  20%")),
            Some(Sign::Checking { what: "checking package integrity", percent: 20 })
        );
        assert_eq!(
            read_sign(&format!(" linux-cachyos-7.4.0-6-x86_64  145.2 MiB  12.3 MiB/s 00:03 {bar}  45%")),
            Some(Sign::Downloading { name: "linux-cachyos".into(), percent: 45 })
        );
        assert_eq!(read_sign(&format!(" Total (3/21)  1.2 GiB  12.3 MiB/s 00:03 {bar}  45%")), Some(Sign::DownloadTotal(45)));
        assert_eq!(read_sign(":: Retrieving packages..."), Some(Sign::Stage("Retrieving packages".into())));
        assert_eq!(
            read_sign("(1/7) Reloading system manager configuration..."),
            Some(Sign::Hook { at: 1, of: 7, what: "Reloading system manager configuration".into() })
        );
        for l in ["", " new-name-2.0-1-any", "error: x", "(gcc) 100%", ":: Proceed with installation? [Y/n]"] {
            assert_eq!(read_sign(l), None, "{l}");
        }
    }

    #[test]
    fn reads_the_table_of_packages() {
        let i = read_target("box/alpha     1.0-1        2.0-1          0.00 MiB       0.00 MiB").unwrap();
        assert_eq!((i.name.as_str(), i.old.as_str(), i.new.as_str(), i.source.as_str()), ("alpha", "1.0-1", "2.0-1", "box"));
        let i = read_target("box/bully                  1.0-1         -0.01 MiB       0.00 MiB").unwrap();
        assert!(i.is_new() && i.new == "1.0-1");
        // A package already in the cache has no download size.
        assert_eq!(read_target("box/beta  1.0-1  2.0-1  0.00 MiB").unwrap().new, "2.0-1");
        for l in [
            "Package (7)   Old Version  New Version  Net Change  Download Size",
            "victim        1.0-1                       0.00 MiB",
            "",
            "/usr/bin/x y",
        ] {
            assert_eq!(read_target(l), None, "{l}");
        }
    }

    #[test]
    fn explains_each_failure() {
        let d = |s: &str| diagnose(&lines(s));
        let conflict = ":: bully-1.0-1 and victim-1.0-1 are in conflict. Remove victim? [y/N] n\nerror: unresolvable package conflicts detected\nerror: failed to prepare transaction (conflicting dependencies)\n:: bully-1.0-1 and victim-1.0-1 are in conflict\n";
        assert_eq!(d(conflict), Failure::Conflict("bully-1.0-1 and victim-1.0-1 are in conflict".into()));
        assert!(d(conflict).reason().contains("bully-1.0-1"));
        assert_eq!(d("error: failed to commit transaction (conflicting files)\nfoo: /usr/x exists in filesystem"), Failure::Files);
        assert_eq!(
            d(
                "error: foo: signature from \"X\" is unknown trust\nerror: failed to commit transaction (invalid or corrupted package (PGP signature))"
            ),
            Failure::Signature
        );
        assert_eq!(d("error: failed to commit transaction (invalid or corrupted package)"), Failure::Damaged);
        assert_eq!(d("error: Partition / too full: 1 blocks needed\nerror: not enough free disk space"), Failure::Space);
        assert_eq!(
            d("error: failed retrieving file 'core.db' from x : Could not resolve host: x\nerror: failed to synchronize all databases"),
            Failure::Network
        );
        assert_eq!(
            d("error: failed to prepare transaction (could not satisfy dependencies)\n:: unable to satisfy dependency 'a' required by b"),
            Failure::Dependency
        );
        assert_eq!(d("error: failed to init transaction (unable to lock database)"), Failure::Locked);
        assert_eq!(d("hi\nerror: something odd"), Failure::Unknown("something odd".into()));
        assert_eq!(d(""), Failure::Unknown(String::new()));
    }

    #[test]
    fn reads_long_fields() {
        let info = "Repository      : extra\nProvides        : a  b=1.2\n                  old-name\nReplaces        : None\nConflicts With  : c>=2\n";
        assert_eq!(field(info, "Provides"), ["a", "b", "old-name"]);
        assert_eq!((field(info, "Conflicts With"), field(info, "Nope").len()), (vec!["c".to_string()], 0));
    }
}
