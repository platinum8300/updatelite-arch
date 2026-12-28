//! Reviewing what the AUR serves before any of it runs.
//!
//! `cachyos-pi-scan` is the checker of the CachyOS Package Installer. It only reads text. Its exit
//! status is the verdict: 0 clean, 1 warnings, 2 dangerous, 3 unreadable. An updater that runs by
//! itself cannot stop and ask, so a dangerous package is held back and warnings are shown. A clean
//! result is a help for reading, not a guarantee.
//!
//! The review looks at updateLITE's own copy of the repository, and paru then fetches it again to
//! build it. Whatever reaches the AUR in between, and any AUR dependency paru brings in, would be
//! built without review. So paru gets a makepkg that checks first: the *gate*.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::config::Config;
use crate::sys::{Sys, write_whole};
use crate::t;

pub const SCANNER: &str = "cachyos-pi-scan";

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
    Clean,
    Warnings {
        count: usize,
        what: String,
    },
    Danger {
        what: String,
        report: PathBuf,
    },
    /// It could not be reviewed, and why.
    Unread(String),
}

#[derive(Deserialize)]
struct Scan {
    #[serde(default)]
    findings: Vec<Finding>,
}

#[derive(Deserialize)]
struct Finding {
    #[serde(default)]
    severity: String,
    #[serde(default)]
    title: String,
}

/// Reviews the copy in `dir`. The full report stays in `reports` when there is something to see.
pub fn scan(sys: &Sys, scanner: &str, dir: &Path, name: &str, reports: &Path) -> Verdict {
    let o = sys.cmd(scanner).arg("--json").arg(dir).capture();
    if !matches!(o.code, 0..=2) {
        return Verdict::Unread(t!("the reviewer could not read it", "el revisor no ha podido leerlo"));
    }
    if o.code == 0 {
        return Verdict::Clean;
    }
    let found = serde_json::from_str::<Scan>(&o.out).map(|s| s.findings).unwrap_or_default();
    let wanted = if o.code == 2 { "danger" } else { "warning" };
    let titles: Vec<&str> = found.iter().filter(|f| f.severity == wanted).map(|f| f.title.as_str()).collect();
    let mut distinct = titles.clone();
    let mut seen = std::collections::HashSet::new();
    distinct.retain(|t| seen.insert(*t));
    let what = distinct.join("; ");
    let report = reports.join(format!("{name}-{}.json", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let _ = write_whole(&report, &o.out);
    if o.code == 1 {
        return Verdict::Warnings { count: titles.len(), what };
    }
    let what = if what.is_empty() { t!("a dangerous pattern", "un patrón peligroso") } else { what };
    Verdict::Danger { what, report }
}

pub fn reports(sys: &Sys) -> PathBuf {
    sys.logs().join("scan")
}

// ── Warnings already seen ──────────────────────────────────────────────────
//
// A package that has a good reason for something worth a warning raises it in every version, and
// the same list each time teaches the eye to skip it. It is spelled out the first time only.

fn seen_file(sys: &Sys) -> PathBuf {
    sys.cache.join("scan-warnings")
}

pub fn seen_before(sys: &Sys, pkg: &str, what: &str) -> bool {
    let text = fs::read_to_string(seen_file(sys)).unwrap_or_default();
    text.lines().any(|l| l.split_once('\t') == Some((pkg, what)))
}

/// Remembers the warnings of a package. An empty text forgets them.
pub fn remember(sys: &Sys, pkg: &str, what: &str) {
    let file = seen_file(sys);
    let text = fs::read_to_string(&file).unwrap_or_default();
    let mut new: String = text.lines().filter(|l| l.split('\t').next() != Some(pkg)).map(|l| format!("{l}\n")).collect();
    if !what.is_empty() {
        new += &format!("{pkg}\t{what}\n");
    }
    if new != text {
        let _ = write_whole(&file, &new);
    }
}

// ── The gate ───────────────────────────────────────────────────────────────

/// What the gate has to know, in a file because paru starts it in another process.
#[derive(Serialize, Deserialize)]
struct Rules {
    scanner: PathBuf,
    makepkg: PathBuf,
    trust: Vec<String>,
    reports: PathBuf,
}

/// A folder with the makepkg that paru is given and three lists, with one file per package base:
/// `approved`, what the review let through; `passed`, what the gate reviewed by itself; and `held`,
/// what it stopped, with the reason. It goes away with the run.
pub struct Gate {
    dir: PathBuf,
}

impl Gate {
    /// None when there is no review, and then nothing is gated. A gate that was wanted and cannot
    /// be put up is an error: building without it is not what the user asked for.
    pub fn open(sys: &Sys, cfg: &Config) -> Result<Option<Gate>, String> {
        let (true, Some(scanner), Some(makepkg)) = (cfg.aur.review, sys.which(SCANNER), sys.which("makepkg")) else { return Ok(None) };
        let rules = Rules { scanner, makepkg, trust: cfg.aur.trust.clone(), reports: reports(sys) };
        let dir = sys.cache.join(format!("gate-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let make = || -> std::io::Result<()> {
            for list in ["approved", "passed", "held"] {
                fs::create_dir_all(dir.join(list))?;
            }
            fs::write(dir.join("rules.json"), serde_json::to_string(&rules)?)?;
            let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', r"'\''"));
            let script = format!(
                "#!/bin/sh\n# updateLITE: review what paru is about to build, then run makepkg\nexec {} __gate {} \"$@\"\n",
                quote(&sys.exe),
                quote(&dir)
            );
            fs::write(dir.join("makepkg"), script)?;
            fs::set_permissions(dir.join("makepkg"), fs::Permissions::from_mode(0o755))
        };
        match make() {
            Ok(()) => Ok(Some(Gate { dir })),
            Err(e) => Err(t!("The review could not be prepared: {e}", "No se pudo preparar la revisión: {e}")),
        }
    }

    pub fn makepkg(&self) -> PathBuf {
        self.dir.join("makepkg")
    }

    /// The review let this commit through.
    pub fn approve(&self, base: &str, commit: &str) {
        let _ = fs::write(self.dir.join("approved").join(base), commit);
    }

    pub fn check(&self, sys: &Sys, checkout: &Path) -> Result<(), String> {
        check(sys, &self.dir, checkout)
    }

    /// Why the gate stopped a package base, if it did.
    pub fn held(&self, base: &str) -> Option<String> {
        fs::read_to_string(self.dir.join("held").join(base)).ok()
    }

    pub fn forget(&self, base: &str) {
        let _ = fs::remove_file(self.dir.join("held").join(base));
    }

    /// Everything stopped and not yet forgotten.
    pub fn all_held(&self) -> Vec<(String, String)> {
        let files = fs::read_dir(self.dir.join("held")).into_iter().flatten().flatten();
        let mut all: Vec<_> = files.filter_map(|f| Some((f.file_name().into_string().ok()?, fs::read_to_string(f.path()).ok()?))).collect();
        all.sort();
        all
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The commit of a checkout, only when its files are exactly those of the commit.
fn clean_commit(sys: &Sys, checkout: &Path) -> Option<String> {
    let git = |args: &[&str]| sys.cmd("git").arg("-C").arg(checkout).args(args).capture();
    let head = git(&["rev-parse", "HEAD"]);
    (head.ok() && git(&["diff", "--quiet", "HEAD"]).ok()).then(|| head.out.trim().to_string())
}

pub fn commit(sys: &Sys, checkout: &Path) -> Option<String> {
    clean_commit(sys, checkout)
}

/// Decides whether a checkout can be built: when it is exactly a commit already let through, or
/// when it passes the review now. One that cannot be read is built, as in the review itself.
fn check(sys: &Sys, gate: &Path, checkout: &Path) -> Result<(), String> {
    let rules: Rules = fs::read_to_string(gate.join("rules.json"))
        .map_err(|e| e.to_string())
        .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()))?;
    let base = checkout.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let head = clean_commit(sys, checkout);
    if let Some(h) = &head
        && ["approved", "passed"].iter().any(|l| fs::read_to_string(gate.join(l).join(&base)).is_ok_and(|c| c.trim() == h))
    {
        return Ok(());
    }
    if let Verdict::Danger { what, .. } = scan(sys, &rules.scanner.to_string_lossy(), checkout, &base, &rules.reports)
        && !trusted(&rules.trust, &base, checkout)
    {
        let _ = fs::write(gate.join("held").join(&base), &what);
        return Err(what);
    }
    if let Some(h) = head {
        let _ = fs::write(gate.join("passed").join(&base), h);
    }
    Ok(())
}

/// Trust is given by package name, and a checkout deserves it when its base or anything it builds
/// has it.
fn trusted(trust: &[String], base: &str, checkout: &Path) -> bool {
    let info = fs::read_to_string(checkout.join(".SRCINFO")).unwrap_or_default();
    trust.iter().any(|t| t == base || info.lines().any(|l| l.trim().strip_prefix("pkgname = ") == Some(t)))
}

/// `updatelite __gate FOLDER ARGS...`: what paru runs instead of makepkg. Only comes back when it
/// does not let the build go on.
pub fn serve(sys: &Sys, gate: &Path, args: &[std::ffi::OsString]) -> i32 {
    let Ok(here) = std::env::current_dir() else { return 1 };
    if let Err(what) = check(sys, gate, &here) {
        let base = here.file_name().unwrap_or_default().to_string_lossy();
        eprintln!("==> ERROR: updateLITE held back {base}: {what}");
        return 1;
    }
    let makepkg = fs::read_to_string(gate.join("rules.json")).ok().and_then(|t| serde_json::from_str::<Rules>(&t).ok()).map(|r| r.makepkg);
    let Some(makepkg) = makepkg else { return 1 };
    let e = std::process::Command::new(&makepkg).args(args).exec();
    eprintln!("{}: {e}", makepkg.display());
    1
}
